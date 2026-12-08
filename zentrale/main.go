// Spreadr-Zentrale: Weboberfläche auf dem llama.cpp-Server. Findet Spreadr-Rechner im Netz,
// schaltet ihre Freigabe, stellt sie ein und baut daraus den Verbund für llama-server.
package main

import (
	"embed"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"log"
	"net"
	"net/http"
	"os"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"sync"
	"time"
)

//go:embed web
var webDateien embed.FS

var version = "dev"

var (
	buildMuster   = regexp.MustCompile(`^(b[0-9]{1,7})?$`)
	geraeteMuster = regexp.MustCompile(`^[A-Za-z0-9_, ]{0,200}$`)
)

type Konfig struct {
	Adresse      string
	Daten        string
	LlamaURL     string
	ModellOrdner string
	VerbundIni   string
	Dienst       string
	RPCKopf      string
	Build        string
	// Erlaubte Hostnamen im Host-Kopf, dazu immer jede IP-Adresse (gegen DNS-Rebinding).
	Hosts []string
	// Adresse für Spreadr-Agenten (Kopplung), leer = aus.
	Agenten string
	// Ordner mit den Spreadr-Dateien zum Herunterladen.
	AgentenOrdner string
	// HTTPS: an, aus oder leer (automatisch: aus nur auf Loopback, dann sitzt ein Proxy davor).
	TLS string
}

func umgebung(name, vorgabe string) string {
	if v := os.Getenv(name); v != "" {
		return v
	}
	return vorgabe
}

type Zentrale struct {
	cfg        Konfig
	daten      *Daten
	lagen      Lagen
	suche      Suche
	lader      *Lader
	sso        *SSO
	anwendenMu sync.Mutex
	server     struct{ Build, RPCProtokoll string }
	serverMu   sync.RWMutex
	serverLage *ServerLage
	meldMu     sync.Mutex
	meldungen  []string
	anfragen   Anfragen
	identitaet *Identitaet
	zerts      *zertifikate
	agenten    agentenStand
	bremse     beitrittsBremse
}

func (z *Zentrale) melden(text string) {
	log.Print(text)
	z.meldMu.Lock()
	defer z.meldMu.Unlock()
	z.meldungen = append(z.meldungen, time.Now().Format("02.01. 15:04:05")+"  "+text)
	if len(z.meldungen) > 200 {
		z.meldungen = z.meldungen[len(z.meldungen)-200:]
	}
}

func main() {
	if len(os.Args) > 1 && os.Args[1] == "--version" {
		fmt.Println("Spreadr-Zentrale", version)
		return
	}
	cfg := Konfig{
		Adresse:      umgebung("ZENTRALE_ADRESSE", "127.0.0.1:28430"),
		Daten:        umgebung("ZENTRALE_DATEN", "/var/lib/spreadr-zentrale"),
		LlamaURL:     strings.TrimRight(umgebung("LLAMA_URL", "http://127.0.0.1:31434"), "/"),
		ModellOrdner: umgebung("LLAMA_MODELLE", "/srv/llama/models"),
		VerbundIni:   umgebung("VERBUND_INI", "/srv/llama/verbund.ini"),
		Dienst:       "llama-server",
		RPCKopf:      umgebung("LLAMA_RPC_KOPF", ""),
		Build:        umgebung("LLAMA_BUILD", ""),
		Hosts:        strings.Split(umgebung("ZENTRALE_HOSTS", ""), ","),
		Agenten:      umgebung("ZENTRALE_AGENTEN", "0.0.0.0:50054"),
		TLS:          os.Getenv("ZENTRALE_TLS"),
	}
	cfg.AgentenOrdner = umgebung("ZENTRALE_AGENTEN_ORDNER", cfg.Daten+"/agenten")
	// Leer gesetzt: kein Neustart durch die Zentrale (übernimmt eine Pfadeinheit).
	if v, ok := os.LookupEnv("LLAMA_DIENST"); ok {
		cfg.Dienst = v
	}
	daten, err := datenLaden(cfg.Daten)
	if err != nil {
		log.Fatal(err)
	}
	z := &Zentrale{cfg: cfg, daten: daten, lader: &Lader{ordner: cfg.ModellOrdner}}
	z.server.Build = cfg.Build
	z.server.RPCProtokoll = rpcProtokollLesen(cfg.RPCKopf)
	z.sso = NeuesSSO("Spreadr-Zentrale", cfg.Daten+"/sso.json", "ZENTRALE_SSO_AUS")
	z.sso.Frei = []string{"/statisch/"}
	if z.identitaet, err = identitaetLaden(cfg.Daten); err != nil {
		log.Fatal(err)
	}
	log.Printf("Identität ML-DSA-65, Fingerabdruck %s", z.identitaet.Fingerabdruck())
	erstesKonto(z.sso, cfg.Daten)
	go z.agentenPruefen()

	go z.suche.laufen()
	go func() {
		for {
			z.abfragen()
			z.serverAbfragen()
			time.Sleep(4 * time.Second)
		}
	}()
	go z.automatisch()
	if cfg.Agenten != "" {
		_, p, _ := net.SplitHostPort(cfg.Agenten)
		port, _ := strconv.Atoi(p)
		go z.mdnsAntworten(port)
		go func() {
			a := &http.Server{Addr: cfg.Agenten, Handler: z.agentenWege(), ReadHeaderTimeout: 5 * time.Second,
				ReadTimeout: 10 * time.Second, WriteTimeout: 10 * time.Second}
			log.Printf("Agenten-Port %s", cfg.Agenten)
			if err := a.ListenAndServe(); err != nil {
				log.Printf("Agenten-Port: %v", err)
			}
		}()
	}

	srv := &http.Server{Addr: cfg.Adresse, Handler: z.wege(), ReadHeaderTimeout: 10 * time.Second}
	if tlsNoetig(cfg.TLS, cfg.Adresse) {
		k, zerts, err := tlsEinrichten(cfg.Daten, cfg.Hosts)
		if err != nil {
			log.Fatalf("tls: %v", err)
		}
		z.zerts = zerts
		srv.TLSConfig = k
		log.Printf("Spreadr-Zentrale %s auf https://%s (TLS 1.3, X25519MLKEM768, Zertifikat SHA-256 %s)", version, cfg.Adresse, zerts.lesen().Fingerabdruck)
		log.Fatal(srv.ListenAndServeTLS("", ""))
	}
	log.Printf("Spreadr-Zentrale %s auf %s (ohne TLS, Proxy davor)", version, cfg.Adresse)
	log.Fatal(srv.ListenAndServe())
}

func (z *Zentrale) wege() http.Handler {
	m := http.NewServeMux()
	statisch, _ := fs.Sub(webDateien, "web")
	m.Handle("GET /statisch/", http.StripPrefix("/statisch/", http.FileServer(http.FS(statisch))))
	m.HandleFunc("GET /{$}", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		w.Header().Set("Cache-Control", "no-store")
		roh, _ := webDateien.ReadFile("web/index.html")
		_, _ = w.Write(roh)
	})
	z.sso.Wege(m, nil)

	m.HandleFunc("GET /api/lage", z.lage)
	m.HandleFunc("POST /api/geraete", z.aenderung(z.koppeln))
	m.HandleFunc("DELETE /api/geraete/{id}", z.aenderung(z.entkoppeln))
	m.HandleFunc("POST /api/geraete/{id}/freigabe", z.aenderung(z.freigabe))
	m.HandleFunc("POST /api/geraete/{id}/einstellungen", z.aenderung(z.geraetEinstellen))
	m.HandleFunc("POST /api/geraete/{id}/verbund", z.aenderung(z.imVerbund))
	m.HandleFunc("POST /api/modelle", z.aenderung(z.modellDazu))
	m.HandleFunc("DELETE /api/modelle/{name}", z.aenderung(z.modellWeg))
	m.HandleFunc("POST /api/modelle/{name}/kontext", z.aenderung(z.modellKontext))
	m.HandleFunc("POST /api/server/modelle/{name}/entladen", z.aenderung(func(w http.ResponseWriter, r *http.Request) error {
		return z.modellSteuern(r.PathValue("name"), false)
	}))
	m.HandleFunc("POST /api/server/modelle/{name}/starten", z.aenderung(func(w http.ResponseWriter, r *http.Request) error {
		return z.modellSteuern(r.PathValue("name"), true)
	}))
	m.HandleFunc("POST /api/verbund/anwenden", z.aenderung(func(w http.ResponseWriter, r *http.Request) error {
		return z.anwenden("Von Hand", true)
	}))
	m.HandleFunc("POST /api/verbund/automatisch", z.aenderung(z.automatikSetzen))
	m.HandleFunc("POST /api/anfragen/{id}", z.aenderung(z.anfrageBeantworten))
	m.HandleFunc("GET /herunterladen/{system}", func(w http.ResponseWriter, r *http.Request) {
		// Wie bei Änderungen: ohne Anmeldung keine Einladungen.
		if !z.sso.Geschuetzt() && !z.sso.notaus {
			fehler(w, http.StatusForbidden, "Bitte zuerst ein Konto anlegen oder SSO einrichten")
			return
		}
		z.herunterladen(w, r)
	})
	m.HandleFunc("DELETE /api/einladungen/{id}", z.aenderung(z.einladungWiderrufen))
	m.HandleFunc("POST /api/laden", z.aenderung(z.ladenStarten))
	m.HandleFunc("DELETE /api/laden", z.aenderung(func(w http.ResponseWriter, r *http.Request) error {
		z.lader.abbrechen()
		return nil
	}))
	return z.hostPruefen(sicherheit(z.sso.Schutz(m)))
}

// hostPruefen lässt nur IP-Adressen und eingetragene Namen im Host-Kopf zu. Sonst könnte eine
// fremde Webseite per DNS-Rebinding ihren Namen auf die Zentrale zeigen lassen.
func (z *Zentrale) hostPruefen(n http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		host := r.Host
		if h, _, err := net.SplitHostPort(host); err == nil {
			host = h
		}
		host = strings.Trim(strings.ToLower(host), "[]")
		if net.ParseIP(host) != nil || host == "localhost" || slices.ContainsFunc(z.cfg.Hosts, func(x string) bool {
			return strings.EqualFold(strings.TrimSpace(x), host)
		}) {
			n.ServeHTTP(w, r)
			return
		}
		http.Error(w, "Unbekannter Host", http.StatusMisdirectedRequest)
	})
}

func sicherheit(n http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		h := w.Header()
		h.Set("X-Content-Type-Options", "nosniff")
		h.Set("X-Frame-Options", "DENY")
		h.Set("Referrer-Policy", "same-origin")
		h.Set("Content-Security-Policy", "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'")
		n.ServeHTTP(w, r)
	})
}

func json200(w http.ResponseWriter, v any) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	w.Header().Set("Cache-Control", "no-store")
	_ = json.NewEncoder(w).Encode(v)
}

func fehler(w http.ResponseWriter, code int, text string) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	w.WriteHeader(code)
	_ = json.NewEncoder(w).Encode(map[string]string{"fehler": text})
}

// aenderung: nur aus der eigenen Seite (eigener Kopf, den fremde Seiten ohne CORS nicht
// setzen dürfen), danach die neue Lage zurück.
func (z *Zentrale) aenderung(f func(w http.ResponseWriter, r *http.Request) error) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("X-Zentrale") != "1" {
			fehler(w, http.StatusForbidden, "nur aus der Zentrale")
			return
		}
		// Ohne Anmeldung (weder SSO noch Konto) ändert niemand etwas, außer per Notaus.
		if !z.sso.Geschuetzt() && !z.sso.notaus {
			fehler(w, http.StatusForbidden, "Bitte zuerst unter „Anmeldung und Konten“ ein Konto anlegen oder SSO einrichten")
			return
		}
		r.Body = http.MaxBytesReader(w, r.Body, 64<<10)
		if err := f(w, r); err != nil {
			fehler(w, http.StatusBadRequest, err.Error())
			return
		}
		z.lage(w, r)
	}
}

func lesenJSON(r *http.Request, ziel any) error {
	roh, err := io.ReadAll(r.Body)
	if err != nil {
		return err
	}
	if len(roh) == 0 {
		return nil
	}
	if err := json.Unmarshal(roh, ziel); err != nil {
		return errors.New("Eingabe unlesbar")
	}
	return nil
}

type geraetAnsicht struct {
	Geraet
	Schluessel bool `json:"schluessel"`
	Lage
}

func (z *Zentrale) lage(w http.ResponseWriter, r *http.Request) {
	d := z.daten.lesen()
	var geraete []geraetAnsicht
	for _, g := range d.Geraete {
		geraete = append(geraete, geraetAnsicht{Geraet: g, Schluessel: g.Schluessel != "", Lage: z.lagen.holen(g.ID)})
	}
	// Gefunden, aber noch nicht gekoppelt.
	var neu []Fund
	for _, f := range z.suche.lesen() {
		// Schon gekoppelt: gleiche Adresse oder gleicher Rechnername (ein Rechner meldet sich oft über mehrere Adressen).
		if !slices.ContainsFunc(d.Geraete, func(g Geraet) bool {
			return (g.Adresse == f.Adresse && g.Port == f.Port) || (rechnerName(g.Name) != "" && rechnerName(g.Name) == rechnerName(f.Name))
		}) {
			neu = append(neu, f)
		}
	}
	z.serverMu.RLock()
	s := z.serverLage
	z.serverMu.RUnlock()
	z.meldMu.Lock()
	meldungen := slices.Clone(z.meldungen)
	z.meldMu.Unlock()
	slices.Reverse(meldungen)
	nutzer, _ := z.sso.Wer(r)
	json200(w, map[string]any{
		"version":     version,
		"geraete":     geraete,
		"gefunden":    neu,
		"server":      s,
		"modelle":     d.Modelle,
		"automatisch": d.Automatisch,
		"angewendet":  d.Angewendet,
		"geplant":     z.rpcListe(),
		"laden":       z.lader.lesen(),
		"meldungen":   meldungen,
		"nutzer":      nutzer,
		"geschuetzt":  z.sso.Geschuetzt(),
		"anfragen":    z.anfragen.offen(),
		"agenten":     z.cfg.Agenten,
		"zentrale":    z.agentenLage(d),
	})
}

func (z *Zentrale) koppeln(w http.ResponseWriter, r *http.Request) error {
	var e struct {
		Name, Adresse, Schluessel string
		Port                      int
	}
	if err := lesenJSON(r, &e); err != nil {
		return err
	}
	e.Adresse, e.Schluessel, e.Name = strings.TrimSpace(e.Adresse), strings.TrimSpace(e.Schluessel), strings.TrimSpace(e.Name)
	if e.Port == 0 {
		e.Port = 50053
	}
	if e.Port < 1024 || e.Port > 65535 {
		return errors.New("Port ungültig")
	}
	ip := net.ParseIP(e.Adresse)
	if ip == nil {
		return errors.New("Adresse bitte als IP angeben (z. B. 10.0.0.7)")
	}
	if ip.IsLoopback() || ip.IsLinkLocalUnicast() || ip.IsMulticast() || ip.IsUnspecified() {
		return errors.New("diese Adresse geht nicht")
	}
	if len(e.Schluessel) < 32 {
		return errors.New("Schlüssel fehlt: in Spreadr unter Einstellungen, Fernverwaltung, Kopieren")
	}
	g := Geraet{ID: neueID(), Name: e.Name, Adresse: e.Adresse, Port: e.Port, Schluessel: e.Schluessel, ImVerbund: true}
	st, err := anfrage(g, http.MethodGet, "/api/zustand", nil)
	if err != nil {
		return err
	}
	if g.Name == "" {
		g.Name = st.Rechner
	}
	z.lagen.setzen(g.ID, st, nil)
	z.melden("Gekoppelt: " + g.Name + " (" + g.Adresse + ")")
	return z.daten.aendern(func(d *datenInhalt) error {
		if slices.ContainsFunc(d.Geraete, func(x Geraet) bool { return x.Adresse == g.Adresse && x.Port == g.Port }) {
			return errors.New("dieser Rechner ist schon gekoppelt")
		}
		d.Geraete = append(d.Geraete, g)
		return nil
	})
}

func (z *Zentrale) entkoppeln(w http.ResponseWriter, r *http.Request) error {
	id := r.PathValue("id")
	z.lagen.vergessen(id)
	return z.daten.aendern(func(d *datenInhalt) error {
		d.Geraete = slices.DeleteFunc(d.Geraete, func(g Geraet) bool { return g.ID == id })
		return nil
	})
}

func (z *Zentrale) geraetAus(r *http.Request) (Geraet, error) {
	g, ok := z.daten.geraet(r.PathValue("id"))
	if !ok {
		return g, errors.New("Rechner unbekannt")
	}
	return g, nil
}

func (z *Zentrale) freigabe(w http.ResponseWriter, r *http.Request) error {
	g, err := z.geraetAus(r)
	if err != nil {
		return err
	}
	var e struct{ An bool }
	if err := lesenJSON(r, &e); err != nil {
		return err
	}
	st, err := anfrage(g, http.MethodPost, "/api/freigabe", map[string]bool{"an": e.An})
	z.lagen.setzen(g.ID, st, err)
	if err == nil {
		z.melden(fmt.Sprintf("%s: Freigabe %s", g.Name, map[bool]string{true: "an", false: "aus"}[e.An]))
	}
	return err
}

func (z *Zentrale) geraetEinstellen(w http.ResponseWriter, r *http.Request) error {
	g, err := z.geraetAus(r)
	if err != nil {
		return err
	}
	var e map[string]any
	if err := lesenJSON(r, &e); err != nil {
		return err
	}
	erlaubt := map[string]bool{"build": true, "variante": true, "geraete": true, "wach_halten": true}
	for k := range e {
		if !erlaubt[k] {
			return fmt.Errorf("unbekannte Einstellung %q", k)
		}
	}
	if b, ok := e["build"].(string); ok && !buildMuster.MatchString(strings.TrimSpace(b)) {
		return errors.New("Build: leer oder etwa b13019")
	}
	if g, ok := e["geraete"].(string); ok && !geraeteMuster.MatchString(g) {
		return errors.New("Geräte: etwa CUDA0 oder CUDA0,CUDA1")
	}
	st, err := anfrage(g, http.MethodPost, "/api/einstellungen", e)
	z.lagen.setzen(g.ID, st, err)
	if err == nil {
		z.melden(g.Name + ": Einstellungen geändert")
	}
	return err
}

func (z *Zentrale) imVerbund(w http.ResponseWriter, r *http.Request) error {
	var e struct{ An bool }
	if err := lesenJSON(r, &e); err != nil {
		return err
	}
	id := r.PathValue("id")
	return z.daten.aendern(func(d *datenInhalt) error {
		for i := range d.Geraete {
			if d.Geraete[i].ID == id {
				d.Geraete[i].ImVerbund = e.An
				return nil
			}
		}
		return errors.New("Rechner unbekannt")
	})
}

func (z *Zentrale) modellDazu(w http.ResponseWriter, r *http.Request) error {
	var m Modell
	if err := lesenJSON(r, &m); err != nil {
		return err
	}
	m.Name = strings.ToLower(strings.TrimSpace(m.Name))
	if !modellName.MatchString(m.Name) {
		return errors.New("Name: Kleinbuchstaben, Ziffern, Punkt, Strich, ohne Doppelpunkt")
	}
	if !slices.ContainsFunc(modellDateien(z.cfg.ModellOrdner), func(d ModellDatei) bool { return d.Pfad == m.Datei }) {
		return errors.New("Datei liegt nicht im Modellordner")
	}
	if m.Kontext < 0 || m.Kontext > 1<<20 {
		return errors.New("Kontext ungültig")
	}
	if err := extraPruefen(m.Extra); err != nil {
		return err
	}
	z.serverMu.RLock()
	if s := z.serverLage; s != nil {
		for _, x := range s.Modelle {
			if x.ID == m.Name && !x.Verbund {
				z.serverMu.RUnlock()
				return errors.New("diesen Namen hat schon ein Modell des Servers")
			}
		}
	}
	z.serverMu.RUnlock()
	if err := z.daten.aendern(func(d *datenInhalt) error {
		if slices.ContainsFunc(d.Modelle, func(x Modell) bool { return x.Name == m.Name }) {
			return errors.New("Name schon vergeben")
		}
		d.Modelle = append(d.Modelle, m)
		return nil
	}); err != nil {
		return err
	}
	return z.anwenden("Modell "+m.Name+" dazu", true)
}

func (z *Zentrale) modellWeg(w http.ResponseWriter, r *http.Request) error {
	name := r.PathValue("name")
	if err := z.daten.aendern(func(d *datenInhalt) error {
		d.Modelle = slices.DeleteFunc(d.Modelle, func(m Modell) bool { return m.Name == name })
		return nil
	}); err != nil {
		return err
	}
	return z.anwenden("Modell "+name+" entfernt", true)
}

// modellKontext ändert den Kontext eines Cluster-Modells; llama-server startet dafür neu.
func (z *Zentrale) modellKontext(w http.ResponseWriter, r *http.Request) error {
	name := r.PathValue("name")
	var e struct{ Kontext int }
	if err := lesenJSON(r, &e); err != nil {
		return err
	}
	if e.Kontext < 2048 || e.Kontext > 1<<20 {
		return errors.New("Kontext zwischen 2048 und 1048576 Token")
	}
	gefunden := false
	if err := z.daten.aendern(func(d *datenInhalt) error {
		for i := range d.Modelle {
			if d.Modelle[i].Name == name {
				d.Modelle[i].Kontext = e.Kontext
				gefunden = true
			}
		}
		if !gefunden {
			return errors.New("kein Cluster-Modell mit diesem Namen")
		}
		return nil
	}); err != nil {
		return err
	}
	return z.anwenden(fmt.Sprintf("Modell %s: Kontext %d", name, e.Kontext), true)
}

func (z *Zentrale) automatikSetzen(w http.ResponseWriter, r *http.Request) error {
	var e struct{ An bool }
	if err := lesenJSON(r, &e); err != nil {
		return err
	}
	return z.daten.aendern(func(d *datenInhalt) error { d.Automatisch = e.An; return nil })
}

func (z *Zentrale) ladenStarten(w http.ResponseWriter, r *http.Request) error {
	var e struct{ Adresse string }
	if err := lesenJSON(r, &e); err != nil {
		return err
	}
	if err := z.lader.starten(e.Adresse); err != nil {
		return err
	}
	z.melden("Download gestartet: " + strconv.Quote(z.lader.lesen().Datei))
	return nil
}

// Erlaubte weitere llama-server-Einstellungen je Modell: nur Stichproben- und Speicherwerte,
// keine Pfade, Adressen oder Dateien (Liste statt Verbote, damit kein Alias durchrutscht).
var extraErlaubt = map[string]bool{
	"override-kv": true, "temp": true, "top-k": true, "top-p": true, "min-p": true,
	"repeat-penalty": true, "presence-penalty": true, "frequency-penalty": true,
	"reasoning": true, "reasoning-budget": true, "jinja": true, "parallel": true,
	"n-gpu-layers": true, "n-cpu-moe": true, "cache-type-k": true, "cache-type-v": true,
	"flash-attn": true, "batch-size": true, "ubatch-size": true, "threads": true,
	"split-mode": true, "tensor-split": true, "cache-ram": true, "mmproj-offload": true,
}

// extraPruefen: nur erlaubte Schlüssel, Werte ohne Zeilenumbrüche, Klammern oder Pfade.
func extraPruefen(extra map[string]string) error {
	if len(extra) > 32 {
		return errors.New("zu viele weitere Einstellungen")
	}
	for k, v := range extra {
		if !extraErlaubt[k] {
			return fmt.Errorf("Einstellung %q nicht erlaubt", k)
		}
		if len(v) > 512 || strings.ContainsAny(v, "\r\n[]/\\") {
			return fmt.Errorf("Wert für %q ungültig", k)
		}
	}
	return nil
}

// rechnerName vergleicht Namen ohne Groß/Klein und ohne Netz-Endung (.fritz.box, .local, .lan).
func rechnerName(n string) string {
	n = strings.ToLower(strings.TrimSpace(n))
	for _, e := range []string{".fritz.box", ".local", ".lan", ".home"} {
		n = strings.TrimSuffix(n, e)
	}
	return n
}
