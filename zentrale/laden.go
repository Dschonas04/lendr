package main

// Lädt GGUF-Dateien (etwa von Hugging Face) in den Modellordner, eine nach der anderen.

import (
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"os"
	"os/user"
	"path"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"time"
)

// Laden ist der Stand des laufenden oder letzten Downloads.
type Laden struct {
	Datei   string    `json:"datei"`
	Gesamt  int64     `json:"gesamt"`
	Fertig  int64     `json:"fertig"`
	Laeuft  bool      `json:"laeuft"`
	Fehler  string    `json:"fehler,omitempty"`
	Tempo   int64     `json:"tempo"` // Bytes je Sekunde
	Teile   int       `json:"teile"`
	Teil    int       `json:"teil"`
	Beginn  time.Time `json:"-"`
	abbruch chan struct{}
}

type Lader struct {
	mu     sync.Mutex
	stand  Laden
	ordner string
}

var dateiName = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9._-]*\.gguf$`)

// Große Modelle liegen in Teilen: name-00001-of-00003.gguf. llama.cpp lädt die erste,
// die übrigen müssen daneben liegen.
var teilName = regexp.MustCompile(`^(.*)-(\d{5})-of-(\d{5})\.gguf$`)

// teile nennt alle Dateinamen eines (vielleicht geteilten) Modells.
func teile(name string) []string {
	m := teilName.FindStringSubmatch(name)
	if m == nil {
		return []string{name}
	}
	n, _ := strconv.Atoi(m[3])
	var l []string
	for i := 1; i <= n && i <= 99; i++ {
		l = append(l, fmt.Sprintf("%s-%05d-of-%s.gguf", m[1], i, m[3]))
	}
	return l
}

// zielAus prüft die Adresse und nennt die Zieldatei.
func zielAus(adresse string) (*url.URL, string, error) {
	u, err := url.Parse(strings.TrimSpace(adresse))
	if err != nil || u.Scheme != "https" || u.Host == "" {
		return nil, "", errors.New("bitte eine https-Adresse einer .gguf-Datei angeben")
	}
	// Hugging-Face-Seite statt Datei: blob → resolve.
	if u.Host == "huggingface.co" && strings.Contains(u.Path, "/blob/") {
		u.Path = strings.Replace(u.Path, "/blob/", "/resolve/", 1)
	}
	name := path.Base(u.Path)
	if !dateiName.MatchString(name) {
		return nil, "", errors.New("die Adresse muss auf eine .gguf-Datei zeigen")
	}
	return u, name, nil
}

func (l *Lader) starten(adresse string) error {
	u, name, err := zielAus(adresse)
	if err != nil {
		return err
	}
	namen := teile(name)
	for _, n := range namen {
		if _, err := os.Stat(filepath.Join(l.ordner, n)); err == nil {
			return fmt.Errorf("%s liegt schon im Modellordner", n)
		}
	}
	l.mu.Lock()
	defer l.mu.Unlock()
	if l.stand.Laeuft {
		return errors.New("es läuft schon ein Download")
	}
	l.stand = Laden{Datei: namen[0], Laeuft: true, Beginn: time.Now(), abbruch: make(chan struct{}), Teile: len(namen)}
	go l.holen(u, namen, l.stand.abbruch)
	return nil
}

func (l *Lader) abbrechen() {
	l.mu.Lock()
	defer l.mu.Unlock()
	if l.stand.Laeuft && l.stand.abbruch != nil {
		close(l.stand.abbruch)
		l.stand.abbruch = nil
	}
}

func (l *Lader) lesen() Laden {
	l.mu.Lock()
	defer l.mu.Unlock()
	return l.stand
}

func (l *Lader) holen(u *url.URL, namen []string, abbruch chan struct{}) {
	var err error
	var fertig []string
	for i, n := range namen {
		l.mu.Lock()
		l.stand.Teil = i + 1
		l.stand.Gesamt, l.stand.Fertig, l.stand.Tempo = 0, 0, 0
		l.mu.Unlock()
		x := *u
		x.Path = path.Join(path.Dir(u.Path), n)
		ziel := filepath.Join(l.ordner, n)
		if err = l.herunterladen(x.String(), ziel, abbruch); err != nil {
			break
		}
		fertig = append(fertig, ziel)
	}
	if err != nil {
		// Halbe Modelle nützen nichts.
		for _, f := range fertig {
			_ = os.Remove(f)
		}
	}
	l.mu.Lock()
	defer l.mu.Unlock()
	l.stand.Laeuft = false
	if err != nil {
		l.stand.Fehler = err.Error()
	}
}

func (l *Lader) herunterladen(adresse, ziel string, abbruch chan struct{}) error {
	teil := ziel + ".teil"
	req, err := http.NewRequest(http.MethodGet, adresse, nil)
	if err != nil {
		return err
	}
	req.Header.Set("User-Agent", "Spreadr-Zentrale")
	a, err := downloadClient.Do(req)
	if err != nil {
		return err
	}
	defer a.Body.Close()
	if a.StatusCode != http.StatusOK {
		return fmt.Errorf("Server antwortet %s", a.Status)
	}
	gesamt, _ := strconv.ParseInt(a.Header.Get("Content-Length"), 10, 64)
	if gesamt > 0 && uint64(gesamt)+(2<<30) > freierPlatz(l.ordner) {
		return fmt.Errorf("zu wenig Platz: %.1f GB nötig", float64(gesamt)/1e9)
	}
	l.mu.Lock()
	l.stand.Gesamt = gesamt
	l.mu.Unlock()
	f, err := os.OpenFile(teil, os.O_CREATE|os.O_TRUNC|os.O_WRONLY, 0o644)
	if err != nil {
		return err
	}
	defer os.Remove(teil)
	puffer := make([]byte, 1<<20)
	var fertig int64
	letzte, letzteZeit := int64(0), time.Now()
	for {
		select {
		case <-abbruch:
			f.Close()
			return errors.New("abgebrochen")
		default:
		}
		n, lesefehler := a.Body.Read(puffer)
		if n > 0 {
			if _, err := f.Write(puffer[:n]); err != nil {
				f.Close()
				return err
			}
			fertig += int64(n)
			if d := time.Since(letzteZeit); d >= time.Second {
				l.mu.Lock()
				l.stand.Fertig = fertig
				l.stand.Tempo = int64(float64(fertig-letzte) / d.Seconds())
				l.mu.Unlock()
				letzte, letzteZeit = fertig, time.Now()
			}
		}
		if lesefehler == io.EOF {
			break
		}
		if lesefehler != nil {
			f.Close()
			return lesefehler
		}
	}
	if err := f.Close(); err != nil {
		return err
	}
	if gesamt > 0 && fertig != gesamt {
		return errors.New("Download unvollständig")
	}
	// Dateien gehören dem Dienstbenutzer des llama-servers, wenn es ihn gibt.
	if u, err := user.Lookup("llama"); err == nil {
		uid, _ := strconv.Atoi(u.Uid)
		gid, _ := strconv.Atoi(u.Gid)
		_ = os.Chown(teil, uid, gid)
	}
	l.mu.Lock()
	l.stand.Fertig = fertig
	l.mu.Unlock()
	return os.Rename(teil, ziel)
}

// Downloads gehen nur ins Internet: geprüft wird die Adresse, mit der wirklich verbunden
// wird (beim Wählen), damit weder Weiterleitungen noch DNS-Tricks ins lokale Netz führen.
func oeffentlich(ip net.IP) bool {
	cgnat := &net.IPNet{IP: net.IPv4(100, 64, 0, 0), Mask: net.CIDRMask(10, 32)}
	return !(ip.IsPrivate() || ip.IsLoopback() || ip.IsLinkLocalUnicast() || ip.IsLinkLocalMulticast() ||
		ip.IsMulticast() || ip.IsUnspecified() || cgnat.Contains(ip))
}

var downloadClient = &http.Client{
	Transport: &http.Transport{
		Proxy: nil,
		DialContext: (&net.Dialer{
			Timeout: 15 * time.Second,
			Control: func(_, adresse string, _ syscall.RawConn) error {
				host, _, err := net.SplitHostPort(adresse)
				if err != nil {
					return err
				}
				if ip := net.ParseIP(host); ip == nil || !oeffentlich(ip) {
					return errors.New("Ziel im lokalen Netz, abgelehnt")
				}
				return nil
			},
		}).DialContext,
		TLSHandshakeTimeout:   15 * time.Second,
		ResponseHeaderTimeout: 60 * time.Second,
	},
	CheckRedirect: func(req *http.Request, vorher []*http.Request) error {
		if len(vorher) >= 10 {
			return errors.New("zu viele Weiterleitungen")
		}
		if req.URL.Scheme != "https" {
			return errors.New("Weiterleitung ohne https")
		}
		return nil
	},
}

func freierPlatz(ordner string) uint64 {
	var s syscall.Statfs_t
	if syscall.Statfs(ordner, &s) != nil {
		return 0
	}
	return s.Bavail * uint64(s.Bsize)
}
