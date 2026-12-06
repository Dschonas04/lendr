package main

// Gespeicherte Daten der Zentrale: gekoppelte Rechner, Modelle im Verbund.

import (
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"os"
	"path/filepath"
	"slices"
	"sync"
)

// Geraet ist ein gekoppelter Spreadr-Rechner.
type Geraet struct {
	ID         string `json:"id"`
	Name       string `json:"name"`
	Adresse    string `json:"adresse"`
	Port       int    `json:"port"`
	Schluessel string `json:"schluessel"`
	// ImVerbund: wenn freigegeben, nimmt der Server diesen Rechner mit.
	ImVerbund bool `json:"im_verbund"`
}

// Modell läuft im Verbund, also über die Server-Grafikkarten und die Spreadr-Rechner.
type Modell struct {
	Name    string `json:"name"`
	Datei   string `json:"datei"`
	Kontext int    `json:"kontext"`
	// Weitere Einstellungen für den llama-server-Abschnitt, etwa override-kv.
	Extra map[string]string `json:"extra,omitempty"`
}

type datenInhalt struct {
	Geraete     []Geraet `json:"geraete"`
	Modelle     []Modell `json:"modelle"`
	Automatisch bool     `json:"automatisch"`
	// Zuletzt in verbund.ini geschrieben, zum Vergleich nach einem Neustart.
	Angewendet []string `json:"angewendet"`
	// Einladungen aus Agent-Downloads (mit Geheimnis, deshalb Datei nur 0600).
	Einladungen []Einladung `json:"einladungen,omitempty"`
}

// Daten liest und schreibt zentrale.json.
type Daten struct {
	mu    sync.RWMutex
	datei string
	d     datenInhalt
}

func datenLaden(ordner string) (*Daten, error) {
	if err := os.MkdirAll(ordner, 0o700); err != nil {
		return nil, err
	}
	x := &Daten{datei: filepath.Join(ordner, "zentrale.json")}
	x.d.Automatisch = true
	if roh, err := os.ReadFile(x.datei); err == nil {
		if err := json.Unmarshal(roh, &x.d); err != nil {
			return nil, err
		}
	}
	return x, nil
}

func (x *Daten) sichern() error {
	roh, err := json.MarshalIndent(x.d, "", "  ")
	if err != nil {
		return err
	}
	tmp := x.datei + ".tmp"
	if err := os.WriteFile(tmp, roh, 0o600); err != nil {
		return err
	}
	return os.Rename(tmp, x.datei)
}

// aendern führt f unter Sperre aus und speichert danach.
func (x *Daten) aendern(f func(d *datenInhalt) error) error {
	x.mu.Lock()
	defer x.mu.Unlock()
	if err := f(&x.d); err != nil {
		return err
	}
	return x.sichern()
}

func (x *Daten) lesen() datenInhalt {
	x.mu.RLock()
	defer x.mu.RUnlock()
	d := x.d
	d.Geraete = slices.Clone(d.Geraete)
	d.Modelle = slices.Clone(d.Modelle)
	d.Angewendet = slices.Clone(d.Angewendet)
	d.Einladungen = slices.Clone(d.Einladungen)
	return d
}

func (x *Daten) geraete() []Geraet { return x.lesen().Geraete }

func (x *Daten) geraet(id string) (Geraet, bool) {
	for _, g := range x.geraete() {
		if g.ID == id {
			return g, true
		}
	}
	return Geraet{}, false
}

func neueID() string {
	b := make([]byte, 6)
	_, _ = rand.Read(b)
	return hex.EncodeToString(b)
}
