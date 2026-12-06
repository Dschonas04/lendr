package main

// Verbindung zu den Spreadr-Rechnern: signierte Anfragen an die Fernverwaltung
// (Port = RPC-Port + 1) und regelmäßiges Abfragen des Zustands.

import (
	"bytes"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"strconv"
	"strings"
	"sync"
	"time"
)

// SpreadrGeraet ist eine Grafikkarte, wie Spreadr sie meldet.
type SpreadrGeraet struct {
	Name         string `json:"name"`
	Beschreibung string `json:"beschreibung"`
	GesamtMiB    uint64 `json:"gesamt_mib"`
	FreiMiB      uint64 `json:"frei_mib"`
}

// SpreadrZustand ist die Antwort von GET /api/zustand.
type SpreadrZustand struct {
	Spreadr       string          `json:"lendr"`
	Rechner       string          `json:"rechner"`
	System        string          `json:"system"`
	Phase         string          `json:"phase"`
	Fehler        string          `json:"fehler"`
	Schritt       string          `json:"schritt"`
	Build         string          `json:"build"`
	RPCProtokoll  string          `json:"rpc_protokoll"`
	RPCPort       int             `json:"rpc_port"`
	Geraete       []SpreadrGeraet `json:"geraete"`
	Verbunden     []string        `json:"verbunden"`
	Verbindungen  uint64          `json:"verbindungen"`
	Abgewiesen    uint64          `json:"abgewiesen"`
	Einstellungen struct {
		Build      string `json:"build"`
		Variante   string `json:"variante"`
		Geraete    string `json:"geraete"`
		WachHalten bool   `json:"wach_halten"`
	} `json:"einstellungen"`
	Auslastung *Auslastung `json:"auslastung,omitempty"`
}

// Auslastung meldet Spreadr ab 1.6: Arbeitsspeicher, Prozessor, Grafikkarten.
type Auslastung struct {
	RAMBelegtMiB uint64  `json:"ram_belegt_mib"`
	RAMGesamtMiB uint64  `json:"ram_gesamt_mib"`
	CPU          float64 `json:"cpu"`
	Grafik       []struct {
		Name      string `json:"name"`
		BelegtMiB uint64 `json:"belegt_mib"`
		GesamtMiB uint64 `json:"gesamt_mib"`
		Last      *int   `json:"last"`
	} `json:"grafik"`
}

// GesamtMiB summiert den Grafikspeicher aller Geräte.
func (z *SpreadrZustand) GesamtMiB() (gesamt, frei uint64) {
	for _, g := range z.Geraete {
		gesamt += g.GesamtMiB
		frei += g.FreiMiB
	}
	return
}

// signatur muss genau so rechnen wie verwaltung::signatur in Spreadr.
func signatur(schluessel, methode, pfad string, zeit int64, inhalt []byte) string {
	summe := sha256.Sum256(inhalt)
	m := hmac.New(sha256.New, []byte(schluessel))
	fmt.Fprintf(m, "%s\n%s\n%d\n%s", methode, pfad, zeit, hex.EncodeToString(summe[:]))
	return hex.EncodeToString(m.Sum(nil))
}

var spreadrClient = &http.Client{Timeout: 4 * time.Second}

// anfrage schickt eine signierte Anfrage und liest den Zustand aus der Antwort.
func anfrage(g Geraet, methode, pfad string, inhalt any) (*SpreadrZustand, error) {
	var roh []byte
	if inhalt != nil {
		var err error
		if roh, err = json.Marshal(inhalt); err != nil {
			return nil, err
		}
	}
	adresse := "http://" + net.JoinHostPort(g.Adresse, strconv.Itoa(g.Port)) + pfad
	req, err := http.NewRequest(methode, adresse, bytes.NewReader(roh))
	if err != nil {
		return nil, err
	}
	zeit := time.Now().Unix()
	sig := signatur(g.Schluessel, methode, pfad, zeit, roh)
	req.Header.Set("X-Spreadr-Zeit", strconv.FormatInt(zeit, 10))
	req.Header.Set("X-Spreadr-Signatur", sig)
	// Agenten bis 1.5 (Lendr) lesen die alten Namen.
	req.Header.Set("X-Lendr-Zeit", strconv.FormatInt(zeit, 10))
	req.Header.Set("X-Lendr-Signatur", sig)
	if roh != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	a, err := spreadrClient.Do(req)
	if err != nil {
		var ne net.Error
		if errors.As(err, &ne) && ne.Timeout() {
			return nil, errors.New("keine Antwort")
		}
		if strings.Contains(err.Error(), "refused") {
			return nil, errors.New("Spreadr läuft nicht oder Fernverwaltung aus")
		}
		return nil, errors.New("nicht erreichbar")
	}
	defer a.Body.Close()
	text, _ := io.ReadAll(io.LimitReader(a.Body, 1<<20))
	switch a.StatusCode {
	case http.StatusOK:
	case http.StatusForbidden:
		return nil, errors.New("Spreadr lehnt ab: Fernverwaltung aus oder dieser Server fehlt bei „Erlaubte Server“")
	case http.StatusUnauthorized:
		return nil, errors.New("Schlüssel passt nicht (oder Uhrzeit weicht über eine Minute ab)")
	default:
		// Den Inhalt nicht zurückgeben: die Adresse kommt aus einer Eingabe.
		return nil, fmt.Errorf("unerwartete Antwort %d", a.StatusCode)
	}
	var z SpreadrZustand
	if err := json.Unmarshal(text, &z); err != nil {
		return nil, errors.New("Antwort unlesbar")
	}
	return &z, nil
}

// Lage ist der zuletzt abgefragte Zustand eines Geräts.
type Lage struct {
	Zustand *SpreadrZustand `json:"zustand,omitempty"`
	Fehler  string          `json:"fehler,omitempty"`
	Zuletzt time.Time       `json:"zuletzt"`
}

// Lagen hält den Zustand aller Geräte, nach ID.
type Lagen struct {
	mu sync.RWMutex
	m  map[string]Lage
}

func (l *Lagen) setzen(id string, z *SpreadrZustand, err error) {
	l.mu.Lock()
	defer l.mu.Unlock()
	if l.m == nil {
		l.m = map[string]Lage{}
	}
	x := Lage{Zustand: z, Zuletzt: time.Now()}
	if err != nil {
		x.Fehler = err.Error()
	}
	l.m[id] = x
}

func (l *Lagen) holen(id string) Lage {
	l.mu.RLock()
	defer l.mu.RUnlock()
	return l.m[id]
}

func (l *Lagen) vergessen(id string) {
	l.mu.Lock()
	defer l.mu.Unlock()
	delete(l.m, id)
}

// abfragen fragt alle Geräte gleichzeitig ab.
func (z *Zentrale) abfragen() {
	var wg sync.WaitGroup
	for _, g := range z.daten.geraete() {
		wg.Add(1)
		go func(g Geraet) {
			defer wg.Done()
			st, err := anfrage(g, http.MethodGet, "/api/zustand", nil)
			z.lagen.setzen(g.ID, st, err)
		}(g)
	}
	wg.Wait()
}
