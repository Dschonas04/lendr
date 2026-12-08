package main

// Der Verbund: welche Spreadr-Rechner der llama-server mitnimmt. Die Zentrale schreibt
// dafür verbund.ini (je Modell ein Abschnitt mit rpc = ...), der llama-server-Dienst
// hängt sie beim Start an seine modelle.ini an. Danach wird er neu gestartet.

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"maps"
	"net"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"time"
)

var modellName = regexp.MustCompile(`^[a-z0-9][a-z0-9._-]{0,63}$`)

// rpcListe sind die Rechner, die gerade freigeben und im Verbund sein sollen.
func (z *Zentrale) rpcListe() []string {
	var l []string
	for _, g := range z.daten.geraete() {
		lage := z.lagen.holen(g.ID)
		if !g.ImVerbund || lage.Zustand == nil || lage.Zustand.Phase != "laeuft" {
			continue
		}
		if z.server.RPCProtokoll != "" && lage.Zustand.RPCProtokoll != "" &&
			hauptversion(lage.Zustand.RPCProtokoll) != hauptversion(z.server.RPCProtokoll) {
			continue
		}
		l = append(l, net.JoinHostPort(g.Adresse, strconv.Itoa(lage.Zustand.RPCPort)))
	}
	slices.Sort(l)
	return l
}

func hauptversion(v string) string {
	h, _, _ := strings.Cut(strings.TrimPrefix(v, "v"), ".")
	return h
}

// iniText baut verbund.ini.
func iniText(modelle []Modell, rpc []string) string {
	var b strings.Builder
	b.WriteString("\n; Von der Spreadr-Zentrale geschrieben, nicht von Hand ändern.\n")
	for _, m := range modelle {
		fmt.Fprintf(&b, "\n[%s]\nmodel = %s\n", m.Name, m.Datei)
		if len(rpc) > 0 {
			fmt.Fprintf(&b, "rpc = %s\n", strings.Join(rpc, ","))
		}
		if m.Kontext > 0 {
			fmt.Fprintf(&b, "ctx-size = %d\n", m.Kontext)
		}
		for _, k := range slices.Sorted(maps.Keys(m.Extra)) {
			fmt.Fprintf(&b, "%s = %s\n", k, m.Extra[k])
		}
	}
	return b.String()
}

// anwenden schreibt verbund.ini und startet llama-server neu, wenn sich etwas ändert.
func (z *Zentrale) anwenden(grund string, erzwingen bool) error {
	z.anwendenMu.Lock()
	defer z.anwendenMu.Unlock()
	d := z.daten.lesen()
	rpc := z.rpcListe()
	text := iniText(d.Modelle, rpc)
	alt, _ := os.ReadFile(z.cfg.VerbundIni)
	if string(alt) == text && !erzwingen {
		return nil
	}
	// An Ort und Stelle schreiben: eine systemd-Pfadeinheit kann so auf die Änderung warten.
	if err := os.WriteFile(z.cfg.VerbundIni, []byte(text), 0o644); err != nil {
		return err
	}
	_ = z.daten.aendern(func(x *datenInhalt) error { x.Angewendet = rpc; return nil })
	z.melden(fmt.Sprintf("%s: Cluster %s, llama-server startet neu", grund, beschreibeRPC(rpc)))
	if z.cfg.Dienst == "" {
		// Neustart übernimmt eine Pfadeinheit (die Zentrale läuft dann ohne Rechte).
		return nil
	}
	ctx, abbruch := context.WithTimeout(context.Background(), 60*time.Second)
	defer abbruch()
	if aus, err := exec.CommandContext(ctx, "systemctl", "restart", z.cfg.Dienst).CombinedOutput(); err != nil {
		return fmt.Errorf("Neustart von %s: %v %s", z.cfg.Dienst, err, strings.TrimSpace(string(aus)))
	}
	return nil
}

func beschreibeRPC(rpc []string) string {
	if len(rpc) == 0 {
		return "nur Server-Grafikkarten"
	}
	return strings.Join(rpc, ", ")
}

// automatisch passt den Verbund an, sobald sich die freigebenden Rechner geändert haben
// und das 20 Sekunden so bleibt (kein Neustart bei jedem Wackler).
func (z *Zentrale) automatisch() {
	var kandidat []string
	var seit time.Time
	for range time.Tick(5 * time.Second) {
		d := z.daten.lesen()
		if !d.Automatisch || len(d.Modelle) == 0 {
			kandidat = nil
			continue
		}
		jetzt := z.rpcListe()
		if slices.Equal(jetzt, d.Angewendet) {
			kandidat = nil
			continue
		}
		if !slices.Equal(jetzt, kandidat) {
			kandidat, seit = jetzt, time.Now()
			continue
		}
		if time.Since(seit) >= 20*time.Second {
			if err := z.anwenden("Automatisch", false); err != nil {
				z.melden("Fehler: " + err.Error())
			}
			kandidat = nil
		}
	}
}

// ServerLage beschreibt den llama-server und seine Grafikkarten.
type ServerLage struct {
	Erreichbar   bool            `json:"erreichbar"`
	Build        string          `json:"build"`
	RPCProtokoll string          `json:"rpc_protokoll"`
	Grafik       []SpreadrGeraet `json:"grafik"`
	Modelle      []ServerModell  `json:"modelle"`
	Dateien      []ModellDatei   `json:"dateien"`
	FreiPlatte   uint64          `json:"frei_platte"`
}

// ServerModell ist ein Eintrag aus GET /models des Routers.
type ServerModell struct {
	ID      string `json:"id"`
	Status  string `json:"status"`
	RPC     string `json:"rpc"`
	Verbund bool   `json:"verbund"`
	Datei   string `json:"datei,omitempty"`
	Kontext int    `json:"kontext,omitempty"`
	// Ruhe: Sekunden ohne Anfrage, bis das Modell schläft und den Grafikspeicher freigibt (0 = nie).
	Ruhe int `json:"ruhe,omitempty"`
	// Gescheitert: der letzte Start ist abgebrochen (meist zu wenig Speicher für Modell und Kontext).
	Gescheitert bool `json:"gescheitert,omitempty"`
}

// ModellDatei ist eine GGUF-Datei im Modellordner.
type ModellDatei struct {
	Pfad  string `json:"pfad"`
	Name  string `json:"name"`
	Bytes int64  `json:"bytes"`
}

var serverClient = &http.Client{Timeout: 3 * time.Second}

// serverAbfragen liest Modelle, Grafikkarten und Dateien.
func (z *Zentrale) serverAbfragen() {
	var s ServerLage
	s.Build, s.RPCProtokoll = z.server.Build, z.server.RPCProtokoll
	if a, err := serverClient.Get(z.cfg.LlamaURL + "/models"); err == nil {
		var roh struct {
			Data []struct {
				ID     string `json:"id"`
				Status struct {
					Value  string   `json:"value"`
					Args   []string `json:"args"`
					Failed bool     `json:"failed"`
				} `json:"status"`
			} `json:"data"`
		}
		if json.NewDecoder(a.Body).Decode(&roh) == nil {
			s.Erreichbar = true
			verbund := map[string]bool{}
			for _, m := range z.daten.lesen().Modelle {
				verbund[m.Name] = true
			}
			for _, m := range roh.Data {
				sm := ServerModell{ID: m.ID, Status: m.Status.Value, Verbund: verbund[m.ID], Gescheitert: m.Status.Failed && m.Status.Value == "unloaded"}
				for i, x := range m.Status.Args {
					if i+1 >= len(m.Status.Args) {
						break
					}
					wert := m.Status.Args[i+1]
					switch x {
					case "--rpc":
						sm.RPC = wert
					case "--model":
						sm.Datei = wert
					case "--ctx-size":
						sm.Kontext, _ = strconv.Atoi(wert)
					case "--sleep-idle-seconds":
						sm.Ruhe, _ = strconv.Atoi(wert)
					}
				}
				s.Modelle = append(s.Modelle, sm)
			}
		}
		a.Body.Close()
	}
	ctx, abbruch := context.WithTimeout(context.Background(), 5*time.Second)
	defer abbruch()
	if aus, err := exec.CommandContext(ctx, "nvidia-smi", "--query-gpu=name,memory.total,memory.used",
		"--format=csv,noheader,nounits").Output(); err == nil {
		for i, zeile := range strings.Split(strings.TrimSpace(string(aus)), "\n") {
			t := strings.Split(zeile, ",")
			if len(t) != 3 {
				continue
			}
			gesamt, _ := strconv.ParseUint(strings.TrimSpace(t[1]), 10, 64)
			belegt, _ := strconv.ParseUint(strings.TrimSpace(t[2]), 10, 64)
			s.Grafik = append(s.Grafik, SpreadrGeraet{Name: fmt.Sprintf("CUDA%d", i),
				Beschreibung: strings.TrimSpace(t[0]), GesamtMiB: gesamt, FreiMiB: gesamt - min(belegt, gesamt)})
		}
	}
	s.Dateien = modellDateien(z.cfg.ModellOrdner)
	s.FreiPlatte = freierPlatz(z.cfg.ModellOrdner)
	z.serverMu.Lock()
	z.serverLage = &s
	z.serverMu.Unlock()
}

func modellDateien(ordner string) []ModellDatei {
	var l []ModellDatei
	eintraege, _ := os.ReadDir(ordner)
	for _, e := range eintraege {
		n := e.Name()
		if e.IsDir() || !strings.HasSuffix(n, ".gguf") || strings.Contains(n, "mmproj") {
			continue
		}
		// Geteilte Modelle: nur die erste Datei, Größe aller Teile zusammen.
		namen := teile(n)
		if namen[0] != n {
			continue
		}
		var groesse int64
		ganz := true
		for _, t := range namen {
			info, err := os.Stat(filepath.Join(ordner, t))
			if err != nil {
				ganz = false
				break
			}
			groesse += info.Size()
		}
		if !ganz {
			continue
		}
		name := strings.TrimSuffix(n, ".gguf")
		if m := teilName.FindStringSubmatch(n); m != nil {
			name = m[1]
		}
		l = append(l, ModellDatei{Pfad: filepath.Join(ordner, n), Name: name, Bytes: groesse})
	}
	return l
}

// rpcProtokollLesen holt RPC_PROTO_MAJOR/MINOR aus dem Quelltext, aus dem llama-server gebaut ist.
func rpcProtokollLesen(kopf string) string {
	roh, err := os.ReadFile(kopf)
	if err != nil {
		return ""
	}
	wert := func(name string) string {
		m := regexp.MustCompile(`#define\s+` + name + `\s+(\d+)`).FindSubmatch(roh)
		if m == nil {
			return "0"
		}
		return string(m[1])
	}
	return wert("RPC_PROTO_MAJOR_VERSION") + "." + wert("RPC_PROTO_MINOR_VERSION") + "." + wert("RPC_PROTO_PATCH_VERSION")
}

// modellSteuern lädt ein Modell (an) oder entlädt es sofort (aus) über den Router.
// Ein schlafendes Modell weckt eine kleine Anfrage, das Laden selbst läuft im Hintergrund weiter.
func (z *Zentrale) modellSteuern(name string, an bool) error {
	z.serverMu.RLock()
	s := z.serverLage
	z.serverMu.RUnlock()
	var status string
	if s != nil {
		for _, m := range s.Modelle {
			if m.ID == name {
				status = m.Status
			}
		}
	}
	if status == "" {
		return fmt.Errorf("Modell %q kennt der Server nicht", name)
	}
	pfad, koerper := "/models/unload", map[string]any{"model": name}
	switch {
	case an && status == "sleeping":
		pfad, koerper = "/v1/completions", map[string]any{"model": name, "prompt": " ", "max_tokens": 1}
	case an:
		pfad = "/models/load"
	}
	roh, _ := json.Marshal(koerper)
	// Wecken wartet nicht aufs Ende, das Laden kann bei großen Modellen Minuten dauern.
	if pfad == "/v1/completions" {
		go func() {
			if a, err := http.Post(z.cfg.LlamaURL+pfad, "application/json", bytes.NewReader(roh)); err == nil {
				a.Body.Close()
			}
			z.serverAbfragen()
		}()
		z.melden("Modell " + name + " wird geweckt")
		return nil
	}
	a, err := serverClient.Post(z.cfg.LlamaURL+pfad, "application/json", bytes.NewReader(roh))
	if err != nil {
		return fmt.Errorf("llama-server nicht erreichbar: %w", err)
	}
	defer a.Body.Close()
	if a.StatusCode != http.StatusOK {
		t, _ := io.ReadAll(io.LimitReader(a.Body, 300))
		return fmt.Errorf("llama-server: %s", strings.TrimSpace(string(t)))
	}
	if an {
		z.melden("Modell " + name + " wird gestartet")
		go z.startBeobachten(name)
	} else {
		z.melden("Modell " + name + " entladen")
	}
	z.serverAbfragen()
	return nil
}

// startBeobachten fragt nach einem Start den Router, bis das Modell läuft oder der
// Start scheitert, und schreibt das Ergebnis ins Protokoll.
func (z *Zentrale) startBeobachten(name string) {
	for i := 0; i < 240; i++ {
		time.Sleep(5 * time.Second)
		z.serverAbfragen()
		z.serverMu.RLock()
		s := z.serverLage
		z.serverMu.RUnlock()
		if s == nil {
			continue
		}
		for _, m := range s.Modelle {
			if m.ID != name {
				continue
			}
			switch {
			case m.Status == "loaded":
				z.melden("Modell " + name + " läuft")
				return
			case m.Gescheitert && i > 0:
				if m.Verbund {
					z.melden("Modell " + name + " konnte nicht starten: zu wenig Speicher im Cluster für Modell und Kontext. Kontext verkleinern oder mehr Rechner in den Cluster nehmen.")
				} else {
					z.melden("Modell " + name + " konnte nicht starten: zu wenig Grafikspeicher.")
				}
				return
			}
		}
	}
}
