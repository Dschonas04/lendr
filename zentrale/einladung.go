package main

// Agenten aus der Zentrale herunterladen und ohne Code beitreten lassen.
//
// Jeder Download trägt eine eigene Einladung: Kennung, 256-Bit-Geheimnis, die Adressen und den
// Fingerabdruck der Zentrale (ML-DSA-65). Bei Windows und Linux hängt sie hinten an der
// Programmdatei (Spreadr liest sich beim Start selbst), bei macOS liegt sie als
// Spreadr-Einladung.spreadr neben Spreadr.app im Zip (die App selbst bleibt unverändert signiert).
//
// Beitritt (POST /api/beitreten auf dem Agenten-Port), alles Post-Quantum:
//   - Spreadr schickt X25519- und ML-KEM-768-Schlüssel und weist mit HMAC(Geheimnis) nach,
//     dass es die Einladung hat. Das Geheimnis selbst geht nie über die Leitung.
//   - Die Zentrale antwortet mit eigenem X25519-Schlüssel, ML-KEM-Kapsel, ihrem öffentlichen
//     ML-DSA-Schlüssel und einer Signatur über den ganzen Austausch.
//   - Der gemeinsame Schlüssel hängt von Geheimnis, X25519 und ML-KEM ab: selbst wer den
//     Download mitgeschnitten hat, braucht zusätzlich beide Schlüsselaustausche.
// Eine Einladung gilt 7 Tage und für einen Rechner.

import (
	"archive/zip"
	"crypto/ecdh"
	"crypto/hmac"
	"crypto/mlkem"
	"crypto/rand"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"
	"sync"
	"time"
)

const (
	einladungDauer = 7 * 24 * time.Hour
	einladungMagie = "LENDR-EINLADUNG1" // 16 Byte, ganz am Ende der Datei
	releaseBasis   = "https://github.com/Dschonas04/spreadr/releases/download/v"
)

// agentenSummen setzt der Release-Bau: "datei=sha256,datei=sha256". Leer = Entwicklerbau,
// dann ohne Prüfung und ohne Nachladen.
var agentenSummen = ""

// Einladung steht in zentrale.json (Rechte 0600), das Geheimnis verlässt die Zentrale nur
// im Download.
type Einladung struct {
	ID         string    `json:"id"`
	Geheimnis  string    `json:"geheimnis"`
	System     string    `json:"system"`
	Von        string    `json:"von"`
	Erstellt   time.Time `json:"erstellt"`
	Bis        time.Time `json:"bis"`
	Benutzt    time.Time `json:"benutzt"`
	Rechner    string    `json:"rechner,omitempty"`
	Adresse    string    `json:"adresse,omitempty"`
	Widerrufen bool      `json:"widerrufen,omitempty"`
}

// einladungAnsicht: ohne Geheimnis, für die Oberfläche.
type einladungAnsicht struct {
	ID       string    `json:"id"`
	System   string    `json:"system"`
	Von      string    `json:"von"`
	Erstellt time.Time `json:"erstellt"`
	Bis      time.Time `json:"bis"`
	Benutzt  time.Time `json:"benutzt"`
	Rechner  string    `json:"rechner,omitempty"`
	Status   string    `json:"status"`
}

func (e Einladung) status() string {
	switch {
	case e.Widerrufen:
		return "widerrufen"
	case !e.Benutzt.IsZero():
		return "benutzt"
	case time.Now().After(e.Bis):
		return "abgelaufen"
	}
	return "offen"
}

// einladungDaten ist das, was im Download steckt.
type einladungDaten struct {
	V             int      `json:"v"`
	Zentrale      string   `json:"zentrale"`
	Fingerabdruck string   `json:"fingerabdruck"`
	Adressen      []string `json:"adressen"`
	Einladung     string   `json:"einladung"`
	Geheimnis     string   `json:"geheimnis"`
	Bis           int64    `json:"bis"`
}

type agentDatei struct {
	System string `json:"system"`
	Titel  string `json:"titel"`
	Datei  string `json:"datei"`
	Art    string `json:"-"` // anhang oder zip
	Endung string `json:"-"`
}

var agentenListe = []agentDatei{
	{"windows", "Windows (Installer)", "Spreadr-Setup.exe", "anhang", ".exe"},
	{"windows-portabel", "Windows (ohne Installation)", "Spreadr.exe", "anhang", ".exe"},
	{"macos", "macOS", "Spreadr-macOS.zip", "zip", ".zip"},
	{"linux", "Linux (x86_64)", "spreadr-linux-x86_64", "anhang", ""},
}

type agentenStand struct {
	mu    sync.Mutex
	stand map[string]string // datei -> "bereit", "lädt", Fehlertext
}

func summenLesen() map[string]string {
	m := map[string]string{}
	for _, t := range strings.Split(agentenSummen, ",") {
		if d, s, ok := strings.Cut(strings.TrimSpace(t), "="); ok {
			m[d] = s
		}
	}
	return m
}

func dateiSumme(pfad string) (string, error) {
	f, err := os.Open(pfad)
	if err != nil {
		return "", err
	}
	defer f.Close()
	h := sha256.New()
	if _, err := io.Copy(h, f); err != nil {
		return "", err
	}
	return hex.EncodeToString(h.Sum(nil)), nil
}

// agentenPruefen prüft die Dateien im Ordner gegen die eingebauten Summen und lädt fehlende
// aus dem Release derselben Version nach.
func (z *Zentrale) agentenPruefen() {
	summen := summenLesen()
	for _, a := range agentenListe {
		pfad := filepath.Join(z.cfg.AgentenOrdner, a.Datei)
		soll := summen[a.Datei]
		ist, err := dateiSumme(pfad)
		switch {
		case err == nil && (soll == "" || ist == soll):
			z.agenten.setzen(a.Datei, "bereit")
			continue
		case err == nil:
			log.Printf("agenten: %s passt nicht zur Prüfsumme, lade neu", a.Datei)
		case soll == "":
			z.agenten.setzen(a.Datei, "fehlt (Entwicklerbau ohne Prüfsummen)")
			continue
		}
		z.agenten.setzen(a.Datei, "lädt")
		if err := agentLaden(a.Datei, pfad, soll); err != nil {
			log.Printf("agenten: %s: %v", a.Datei, err)
			z.agenten.setzen(a.Datei, "fehlt: "+err.Error())
			continue
		}
		z.agenten.setzen(a.Datei, "bereit")
	}
}

func agentLaden(datei, pfad, soll string) error {
	if err := os.MkdirAll(filepath.Dir(pfad), 0o755); err != nil {
		return err
	}
	c := &http.Client{Timeout: 10 * time.Minute}
	a, err := c.Get(releaseBasis + version + "/" + datei)
	if err != nil {
		return errors.New("Release nicht erreichbar")
	}
	defer a.Body.Close()
	if a.StatusCode != http.StatusOK {
		return fmt.Errorf("Release antwortet %d", a.StatusCode)
	}
	tmp := pfad + ".neu"
	f, err := os.OpenFile(tmp, os.O_CREATE|os.O_WRONLY|os.O_TRUNC, 0o644)
	if err != nil {
		return err
	}
	h := sha256.New()
	_, err = io.Copy(io.MultiWriter(f, h), io.LimitReader(a.Body, 500<<20))
	f.Close()
	if err != nil {
		os.Remove(tmp)
		return err
	}
	if hex.EncodeToString(h.Sum(nil)) != soll {
		os.Remove(tmp)
		return errors.New("Prüfsumme falsch, verworfen")
	}
	return os.Rename(tmp, pfad)
}

func (s *agentenStand) setzen(datei, text string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.stand == nil {
		s.stand = map[string]string{}
	}
	s.stand[datei] = text
}

func (s *agentenStand) lesen(datei string) string {
	s.mu.Lock()
	defer s.mu.Unlock()
	if v, ok := s.stand[datei]; ok {
		return v
	}
	return "wird geprüft"
}

// einladungsAdressen: wie Agenten die Zentrale erreichen, bevorzugte zuerst.
func (z *Zentrale) einladungsAdressen(r *http.Request) []string {
	_, port, _ := net.SplitHostPort(z.cfg.Agenten)
	var l []string
	dazu := func(ip net.IP) {
		if ip == nil || ip.To4() == nil || !ip.IsPrivate() {
			return
		}
		a := net.JoinHostPort(ip.String(), port)
		if !slices.Contains(l, a) && len(l) < 6 {
			l = append(l, a)
		}
	}
	for _, ip := range eigeneAdressen()[:min(1, len(eigeneAdressen()))] {
		dazu(ip)
	}
	host := r.Host
	if h, _, err := net.SplitHostPort(host); err == nil {
		host = h
	}
	dazu(net.ParseIP(host))
	for _, ip := range eigeneAdressen() {
		dazu(ip)
	}
	return l
}

func einladungAnhang(d einladungDaten) []byte {
	roh, _ := json.Marshal(d)
	b := make([]byte, 0, len(roh)+20)
	b = append(b, roh...)
	b = binary.BigEndian.AppendUint32(b, uint32(len(roh)))
	return append(b, einladungMagie...)
}

// herunterladen: GET /herunterladen/{system}. Erstellt eine Einladung und liefert die Datei.
func (z *Zentrale) herunterladen(w http.ResponseWriter, r *http.Request) {
	i := slices.IndexFunc(agentenListe, func(a agentDatei) bool { return a.System == r.PathValue("system") })
	if i < 0 {
		http.NotFound(w, r)
		return
	}
	a := agentenListe[i]
	if z.cfg.Agenten == "" {
		fehler(w, http.StatusConflict, "Agenten-Port ist aus (ZENTRALE_AGENTEN)")
		return
	}
	if z.agenten.lesen(a.Datei) != "bereit" {
		fehler(w, http.StatusServiceUnavailable, a.Titel+": "+z.agenten.lesen(a.Datei))
		return
	}
	pfad := filepath.Join(z.cfg.AgentenOrdner, a.Datei)
	f, err := os.Open(pfad)
	if err != nil {
		fehler(w, http.StatusServiceUnavailable, "Datei fehlt")
		return
	}
	defer f.Close()
	info, _ := f.Stat()

	geheim := make([]byte, 32)
	_, _ = rand.Read(geheim)
	nutzer, _ := z.sso.Wer(r)
	e := Einladung{ID: neueID() + neueID(), Geheimnis: hex.EncodeToString(geheim), System: a.System,
		Von: nutzer.Name, Erstellt: time.Now(), Bis: time.Now().Add(einladungDauer)}
	if err := z.daten.aendern(func(d *datenInhalt) error {
		// Alte, erledigte Einladungen nach 30 Tagen vergessen.
		d.Einladungen = slices.DeleteFunc(d.Einladungen, func(x Einladung) bool {
			return x.status() != "offen" && time.Since(x.Bis) > 30*24*time.Hour
		})
		if len(d.Einladungen) >= 500 {
			return errors.New("zu viele Einladungen")
		}
		d.Einladungen = append(d.Einladungen, e)
		return nil
	}); err != nil {
		fehler(w, http.StatusInternalServerError, err.Error())
		return
	}
	daten := einladungDaten{V: 1, Zentrale: kopfName(), Fingerabdruck: z.identitaet.Fingerabdruck(),
		Adressen: z.einladungsAdressen(r), Einladung: e.ID, Geheimnis: e.Geheimnis, Bis: e.Bis.Unix()}
	z.melden(fmt.Sprintf("Einladung %s für %s erstellt (%s)", e.ID[:6], a.Titel, nutzer.Name))

	name := strings.TrimSuffix(a.Datei, a.Endung) + "-" + dateiTeil(kopfName()) + a.Endung
	w.Header().Set("Content-Disposition", `attachment; filename="`+name+`"`)
	w.Header().Set("Cache-Control", "no-store")
	if a.Art == "zip" {
		w.Header().Set("Content-Type", "application/zip")
		if err := zipMitEinladung(w, f, info.Size(), daten); err != nil {
			log.Printf("herunterladen: %v", err)
		}
		return
	}
	anhang := einladungAnhang(daten)
	w.Header().Set("Content-Type", "application/octet-stream")
	w.Header().Set("Content-Length", strconv.FormatInt(info.Size()+int64(len(anhang)), 10))
	if _, err := io.Copy(w, f); err == nil {
		_, _ = w.Write(anhang)
	}
}

func dateiTeil(s string) string {
	s = strings.TrimPrefix(s, "Spreadr-Zentrale ")
	var b strings.Builder
	for _, c := range s {
		if c < 128 && (c == '-' || c == '.' || (c >= '0' && c <= '9') || (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')) {
			b.WriteRune(c)
		}
	}
	if b.Len() == 0 {
		return "zentrale"
	}
	return b.String()
}

// zipMitEinladung kopiert das Zip (Spreadr.app) unverändert und legt die Einladung daneben.
func zipMitEinladung(w io.Writer, f *os.File, groesse int64, d einladungDaten) error {
	zr, err := zip.NewReader(f, groesse)
	if err != nil {
		return err
	}
	zw := zip.NewWriter(w)
	for _, e := range zr.File {
		if err := zw.Copy(e); err != nil {
			return err
		}
	}
	roh, _ := json.MarshalIndent(d, "", "  ")
	k := &zip.FileHeader{Name: "Spreadr-Einladung.spreadr", Method: zip.Deflate, Modified: time.Now()}
	k.SetMode(0o600)
	ew, err := zw.CreateHeader(k)
	if err != nil {
		return err
	}
	if _, err := ew.Write(roh); err != nil {
		return err
	}
	return zw.Close()
}

func (z *Zentrale) einladungWiderrufen(w http.ResponseWriter, r *http.Request) error {
	id := r.PathValue("id")
	return z.daten.aendern(func(d *datenInhalt) error {
		for i := range d.Einladungen {
			if d.Einladungen[i].ID == id {
				d.Einladungen[i].Widerrufen = true
				return nil
			}
		}
		return errors.New("Einladung unbekannt")
	})
}

func (z *Zentrale) agentenLage(d datenInhalt) map[string]any {
	var dateien []map[string]string
	for _, a := range agentenListe {
		dateien = append(dateien, map[string]string{"system": a.System, "titel": a.Titel, "stand": z.agenten.lesen(a.Datei)})
	}
	var einladungen []einladungAnsicht
	for _, e := range d.Einladungen {
		einladungen = append(einladungen, einladungAnsicht{ID: e.ID, System: e.System, Von: e.Von, Erstellt: e.Erstellt,
			Bis: e.Bis, Benutzt: e.Benutzt, Rechner: e.Rechner, Status: e.status()})
	}
	slices.Reverse(einladungen)
	return map[string]any{
		"fingerabdruck": z.identitaet.Fingerabdruck(),
		"tls":           z.zerts.lesen(),
		"dateien":       dateien,
		"einladungen":   einladungen,
	}
}

// ---- Beitritt ----

type beitrittWunsch struct {
	Einladung string `json:"einladung"`
	Rechner   string `json:"rechner"`
	Port      int    `json:"port"`
	Version   string `json:"version"`
	X25519    string `json:"x25519"`
	MLKEM     string `json:"mlkem"`
	// Adresse, mit der Spreadr verbunden ist: steckt im Nachweis und in der Mitschrift, damit
	// niemand die Anfrage über eine andere Adresse weiterreicht.
	Ziel     string `json:"ziel"`
	Nachweis string `json:"nachweis"`
}

// Felder mit \0 getrennt, damit sich nichts verschieben lässt.
func felder(teile ...string) []byte {
	return []byte(strings.Join(teile, "\x00"))
}

func hmacSumme(schluessel, nachricht []byte) []byte {
	m := hmac.New(sha256.New, schluessel)
	m.Write(nachricht)
	return m.Sum(nil)
}

func (b beitrittWunsch) nachweisText() []byte {
	return felder("lendr-beitritt-a", b.Einladung, b.Rechner, strconv.Itoa(b.Port), b.Version, b.X25519, b.MLKEM, b.Ziel)
}

// beitrittAbleiten: Mitschrift und Schlüssel, genau wie in Spreadr (beitritt.rs).
func beitrittAbleiten(geheim, ssX, ssK []byte, b beitrittWunsch, zX, ct string) (mitschrift []byte, schluessel string) {
	t := sha256.Sum256(felder("lendr-beitritt-t", b.Einladung, b.Rechner, strconv.Itoa(b.Port), b.Version, b.X25519, b.MLKEM, b.Ziel, zX, ct))
	h := sha256.New()
	h.Write([]byte("lendr-schluessel-beitritt\x00"))
	h.Write(geheim)
	h.Write(ssX)
	h.Write(ssK)
	h.Write(t[:])
	return t[:], hex.EncodeToString(h.Sum(nil))
}

var errSchonBenutzt = errors.New("schon benutzt")

// eigeneZiel: ist die Adresse, mit der Spreadr verbunden zu sein meint, die lokale Adresse
// dieser Verbindung (samt Port)? Hinter einer Portweiterleitung (Container ohne Host-Netz)
// zählt zusätzlich ZENTRALE_IP.
func eigeneZiel(ziel string, lokal net.Addr) bool {
	h, port, err := net.SplitHostPort(ziel)
	ip := net.ParseIP(h)
	if err != nil || ip == nil {
		return false
	}
	if t, ok := lokal.(*net.TCPAddr); ok && t.IP.Equal(ip) && strconv.Itoa(t.Port) == port {
		return true
	}
	fest := net.ParseIP(os.Getenv("ZENTRALE_IP"))
	return fest != nil && fest.Equal(ip) && !ip.IsLoopback()
}

type beitrittsBremse struct {
	mu sync.Mutex
	m  map[string][]time.Time
}

// zuViel: höchstens 10 Versuche je Absendergruppe in 10 Minuten.
func (b *beitrittsBremse) zuViel(gruppe string) bool {
	b.mu.Lock()
	defer b.mu.Unlock()
	if b.m == nil {
		b.m = map[string][]time.Time{}
	}
	l := slices.DeleteFunc(b.m[gruppe], func(t time.Time) bool { return time.Since(t) > 10*time.Minute })
	if len(b.m) > 1000 {
		clear(b.m)
	}
	b.m[gruppe] = append(l, time.Now())
	return len(l) >= 10
}

func (z *Zentrale) beitreten(w http.ResponseWriter, r *http.Request) {
	von := gegenstelle(r)
	if z.bremse.zuViel(absenderGruppe(von)) {
		fehler(w, http.StatusTooManyRequests, "zu viele Versuche, bitte warten")
		return
	}
	var b beitrittWunsch
	roh, err := io.ReadAll(io.LimitReader(r.Body, 8192))
	if err != nil || json.Unmarshal(roh, &b) != nil {
		fehler(w, http.StatusBadRequest, "Anfrage unlesbar")
		return
	}
	b.Rechner = strings.TrimSpace(b.Rechner)
	xRoh, e1 := hex.DecodeString(b.X25519)
	ekRoh, e2 := hex.DecodeString(b.MLKEM)
	nachweis, e3 := hex.DecodeString(b.Nachweis)
	if e1 != nil || e2 != nil || e3 != nil || !rechnerMuster.MatchString(b.Rechner) || b.Port < 1024 || b.Port > 65535 || len(b.Version) > 20 {
		fehler(w, http.StatusBadRequest, "Anfrage ungültig")
		return
	}
	lokal, _ := r.Context().Value(http.LocalAddrContextKey).(net.Addr)
	if !eigeneZiel(b.Ziel, lokal) {
		fehler(w, http.StatusBadRequest, "Spreadr ist mit "+b.Ziel+" verbunden, das ist keine Adresse dieser Zentrale (ZENTRALE_IP setzen)")
		return
	}
	d := z.daten.lesen()
	i := slices.IndexFunc(d.Einladungen, func(e Einladung) bool { return e.ID == b.Einladung })
	if i < 0 {
		fehler(w, http.StatusNotFound, "Einladung unbekannt")
		return
	}
	e := d.Einladungen[i]
	geheim, _ := hex.DecodeString(e.Geheimnis)
	if !hmac.Equal(nachweis, hmacSumme(geheim, b.nachweisText())) {
		fehler(w, http.StatusForbidden, "Nachweis falsch")
		return
	}
	// Einmal benutzt: nur derselbe Rechner darf in der ersten halben Stunde wiederholen
	// (falls die Antwort unterwegs verloren ging).
	wiederholung := !e.Benutzt.IsZero() && e.Adresse == von && time.Since(e.Benutzt) < 30*time.Minute && !e.Widerrufen
	if e.status() != "offen" && !wiederholung {
		fehler(w, http.StatusGone, "Einladung "+e.status()+", bitte in der Zentrale neu herunterladen")
		return
	}
	agentX, err := ecdh.X25519().NewPublicKey(xRoh)
	if err != nil {
		fehler(w, http.StatusBadRequest, "X25519-Schlüssel ungültig")
		return
	}
	ek, err := mlkem.NewEncapsulationKey768(ekRoh)
	if err != nil {
		fehler(w, http.StatusBadRequest, "ML-KEM-Schlüssel ungültig")
		return
	}
	eigen, _ := ecdh.X25519().GenerateKey(rand.Reader)
	ssX, err := eigen.ECDH(agentX)
	if err != nil {
		fehler(w, http.StatusBadRequest, "X25519-Schlüssel ungültig")
		return
	}
	ssK, ct := ek.Encapsulate()
	zX, ctHex := hex.EncodeToString(eigen.PublicKey().Bytes()), hex.EncodeToString(ct)
	mitschrift, schluessel := beitrittAbleiten(geheim, ssX, ssK, b, zX, ctHex)
	signatur, err := z.identitaet.signieren(append([]byte("lendr-beitritt-z\x00"), mitschrift...))
	if err != nil {
		fehler(w, http.StatusInternalServerError, "Signatur fehlgeschlagen")
		return
	}
	err = z.daten.aendern(func(d *datenInhalt) error {
		for k := range d.Einladungen {
			if d.Einladungen[k].ID == e.ID {
				// Gleichzeitig von zwei Rechnern: nur der erste gewinnt.
				if x := d.Einladungen[k]; !x.Benutzt.IsZero() && x.Adresse != von {
					return errSchonBenutzt
				}
				d.Einladungen[k].Benutzt = time.Now()
				d.Einladungen[k].Rechner = b.Rechner
				d.Einladungen[k].Adresse = von
			}
		}
		for k := range d.Geraete {
			if d.Geraete[k].Adresse == von && d.Geraete[k].Port == b.Port {
				d.Geraete[k].Schluessel = schluessel
				d.Geraete[k].Name = b.Rechner
				return nil
			}
		}
		d.Geraete = append(d.Geraete, Geraet{ID: neueID(), Name: b.Rechner, Adresse: von, Port: b.Port,
			Schluessel: schluessel, ImVerbund: true})
		return nil
	})
	if errors.Is(err, errSchonBenutzt) {
		fehler(w, http.StatusGone, "Einladung benutzt, bitte in der Zentrale neu herunterladen")
		return
	}
	if err != nil {
		fehler(w, http.StatusInternalServerError, "nicht gespeichert")
		return
	}
	z.melden(fmt.Sprintf("Beigetreten per Einladung: %s (%s, Spreadr %s)", b.Rechner, von, b.Version))
	json200(w, map[string]string{
		"kopf":         kopfName(),
		"x25519":       zX,
		"mlkem_ct":     ctHex,
		"identitaet":   hex.EncodeToString(z.identitaet.pub),
		"signatur":     hex.EncodeToString(signatur),
		"bestaetigung": hex.EncodeToString(hmacSumme(geheim, append([]byte("lendr-beitritt-z\x00"), mitschrift...))),
	})
}
