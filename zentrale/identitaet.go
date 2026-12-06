package main

// Identität der Zentrale: ein ML-DSA-65-Schlüsselpaar (Post-Quantum-Signatur, FIPS 204),
// beim ersten Start erzeugt. Jeder Agent-Download trägt den Fingerabdruck (SHA-256 des
// öffentlichen Schlüssels); beim Beitritt signiert die Zentrale ihre Antwort, und Spreadr
// prüft, dass sie wirklich von der Zentrale kommt, bei der es heruntergeladen wurde.

import (
	"crypto/mldsa"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
)

type Identitaet struct {
	sk  *mldsa.PrivateKey
	pub []byte
	fp  string
}

type identitaetDatei struct {
	Art  string `json:"art"`
	Kern string `json:"kern"` // 32 Byte Seed, daraus folgt das ganze Schlüsselpaar
}

func identitaetLaden(ordner string) (*Identitaet, error) {
	datei := filepath.Join(ordner, "identitaet.json")
	var d identitaetDatei
	if roh, err := os.ReadFile(datei); err == nil {
		if err := json.Unmarshal(roh, &d); err != nil {
			return nil, fmt.Errorf("%s: %w", datei, err)
		}
	}
	seed, err := base64.StdEncoding.DecodeString(d.Kern)
	if err != nil || len(seed) != mldsa.PrivateKeySize {
		seed = make([]byte, mldsa.PrivateKeySize)
		if _, err := rand.Read(seed); err != nil {
			return nil, err
		}
		roh, _ := json.MarshalIndent(identitaetDatei{Art: "ML-DSA-65", Kern: base64.StdEncoding.EncodeToString(seed)}, "", "  ")
		if err := os.MkdirAll(ordner, 0o700); err != nil {
			return nil, err
		}
		if err := os.WriteFile(datei+".neu", roh, 0o600); err != nil {
			return nil, err
		}
		if err := os.Rename(datei+".neu", datei); err != nil {
			return nil, err
		}
	}
	sk, err := mldsa.NewPrivateKey(mldsa.MLDSA65(), seed)
	if err != nil {
		return nil, err
	}
	pub := sk.PublicKey().Bytes()
	summe := sha256.Sum256(pub)
	return &Identitaet{sk: sk, pub: pub, fp: hex.EncodeToString(summe[:])}, nil
}

// Fingerabdruck: SHA-256 des öffentlichen ML-DSA-Schlüssels, hex.
func (i *Identitaet) Fingerabdruck() string { return i.fp }

// kurz: die ersten 16 Zeichen, für mDNS und Anzeige.
func (i *Identitaet) kurz() string { return i.fp[:16] }

// signieren: reines ML-DSA-65 ohne Kontext; die Nachricht trägt selbst ein Präfix.
func (i *Identitaet) signieren(nachricht []byte) ([]byte, error) {
	return i.sk.Sign(rand.Reader, nachricht, &mldsa.Options{})
}
