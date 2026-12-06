package main

// HTTPS für die Weboberfläche, wenn kein Proxy davor sitzt (etwa im Container).
//
// Ohne eigenes Zertifikat (ZENTRALE_ZERTIFIKAT + ZENTRALE_ZERTIFIKAT_SCHLUESSEL) erzeugt die
// Zentrale beim ersten Start ein selbst signiertes (ECDSA P-384, alle eigenen Adressen als
// Namen) und erneuert es vor Ablauf. Der Schlüsselaustausch ist hybrid Post-Quantum:
// X25519MLKEM768 zuerst, mit ZENTRALE_NUR_PQ=1 ausschließlich PQ-Gruppen. Zertifikate mit
// ML-DSA verstehen Browser noch nicht; die Signatur schützt aber nur die laufende Verbindung,
// das Mitschneiden für später verhindert der PQ-Schlüsselaustausch.

import (
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/sha256"
	"crypto/tls"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/hex"
	"encoding/pem"
	"log"
	"math/big"
	"net"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"time"
)

type tlsLage struct {
	Aktiv         bool   `json:"aktiv"`
	Eigenes       bool   `json:"eigenes"`
	Fingerabdruck string `json:"fingerabdruck"`
	Bis           string `json:"bis"`
	NurPQ         bool   `json:"nur_pq"`
}

type zertifikate struct {
	mu      sync.Mutex
	zert    *tls.Certificate
	stand   time.Time
	datei   string
	schlues string
	eigenes bool
	ordner  string
	namen   []string
	lage    tlsLage
}

// tlsNoetig: an, aus oder automatisch (aus, wenn nur auf Loopback gelauscht wird).
func tlsNoetig(modus, adresse string) bool {
	switch strings.ToLower(modus) {
	case "an", "1", "ja":
		return true
	case "aus", "0", "nein":
		return false
	}
	h, _, err := net.SplitHostPort(adresse)
	if err != nil {
		return true
	}
	ip := net.ParseIP(h)
	return !(h == "localhost" || (ip != nil && ip.IsLoopback()))
}

func tlsEinrichten(ordner string, namen []string) (*tls.Config, *zertifikate, error) {
	z := &zertifikate{ordner: filepath.Join(ordner, "tls"), namen: namen}
	z.datei, z.schlues = os.Getenv("ZENTRALE_ZERTIFIKAT"), os.Getenv("ZENTRALE_ZERTIFIKAT_SCHLUESSEL")
	z.eigenes = z.datei != "" && z.schlues != ""
	if !z.eigenes {
		z.datei = filepath.Join(z.ordner, "zentrale.crt")
		z.schlues = filepath.Join(z.ordner, "zentrale.key")
	}
	if _, err := z.holen(); err != nil {
		return nil, nil, err
	}
	nurPQ := os.Getenv("ZENTRALE_NUR_PQ") == "1"
	gruppen := []tls.CurveID{tls.X25519MLKEM768, tls.SecP384r1MLKEM1024, tls.SecP256r1MLKEM768}
	if !nurPQ {
		gruppen = append(gruppen, tls.X25519, tls.CurveP384)
	}
	z.lage.NurPQ = nurPQ
	z.lage.Aktiv = true
	k := &tls.Config{
		MinVersion:       tls.VersionTLS13,
		CurvePreferences: gruppen,
		GetCertificate: func(*tls.ClientHelloInfo) (*tls.Certificate, error) {
			return z.holen()
		},
	}
	return k, z, nil
}

// holen lädt das Zertifikat, liest es bei Änderung neu und erneuert ein eigenes vor Ablauf.
func (z *zertifikate) holen() (*tls.Certificate, error) {
	z.mu.Lock()
	defer z.mu.Unlock()
	if z.zert != nil && time.Since(z.stand) < time.Minute {
		return z.zert, nil
	}
	z.stand = time.Now()
	if !z.eigenes && z.erneuern() {
		if err := z.erzeugen(); err != nil {
			if z.zert != nil {
				log.Printf("tls: erneuern: %v", err)
				return z.zert, nil
			}
			return nil, err
		}
	}
	c, err := tls.LoadX509KeyPair(z.datei, z.schlues)
	if err != nil {
		if z.zert != nil {
			return z.zert, nil
		}
		return nil, err
	}
	z.zert = &c
	if c.Leaf != nil {
		summe := sha256.Sum256(c.Leaf.Raw)
		z.lage.Fingerabdruck = hex.EncodeToString(summe[:])
		z.lage.Bis = c.Leaf.NotAfter.Format("2006-01-02")
	}
	z.lage.Eigenes = z.eigenes
	return z.zert, nil
}

// erneuern: fehlt, läuft in 30 Tagen ab oder deckt eine eigene Adresse nicht ab.
func (z *zertifikate) erneuern() bool {
	c, err := tls.LoadX509KeyPair(z.datei, z.schlues)
	if err != nil || c.Leaf == nil {
		return true
	}
	if time.Until(c.Leaf.NotAfter) < 30*24*time.Hour {
		return true
	}
	for _, ip := range eigeneAdressen() {
		if !slices.ContainsFunc(c.Leaf.IPAddresses, ip.Equal) {
			return true
		}
	}
	return false
}

func (z *zertifikate) erzeugen() error {
	schluessel, err := ecdsa.GenerateKey(elliptic.P384(), rand.Reader)
	if err != nil {
		return err
	}
	nr, _ := rand.Int(rand.Reader, new(big.Int).Lsh(big.NewInt(1), 127))
	host, _ := os.Hostname()
	v := &x509.Certificate{
		SerialNumber:          nr,
		Subject:               pkix.Name{CommonName: "Spreadr-Zentrale " + host, Organization: []string{"Spreadr"}},
		NotBefore:             time.Now().Add(-time.Hour),
		NotAfter:              time.Now().Add(397 * 24 * time.Hour),
		KeyUsage:              x509.KeyUsageDigitalSignature,
		ExtKeyUsage:           []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth},
		BasicConstraintsValid: true,
		IPAddresses:           append([]net.IP{net.IPv4(127, 0, 0, 1)}, eigeneAdressen()...),
	}
	for _, n := range append([]string{host, "localhost"}, z.namen...) {
		n = strings.TrimSpace(n)
		if n != "" && net.ParseIP(n) == nil && !slices.Contains(v.DNSNames, n) {
			v.DNSNames = append(v.DNSNames, n)
		}
	}
	roh, err := x509.CreateCertificate(rand.Reader, v, v, &schluessel.PublicKey, schluessel)
	if err != nil {
		return err
	}
	pkcs8, err := x509.MarshalPKCS8PrivateKey(schluessel)
	if err != nil {
		return err
	}
	if err := os.MkdirAll(z.ordner, 0o700); err != nil {
		return err
	}
	if err := os.WriteFile(z.schlues+".neu", pem.EncodeToMemory(&pem.Block{Type: "PRIVATE KEY", Bytes: pkcs8}), 0o600); err != nil {
		return err
	}
	if err := os.WriteFile(z.datei+".neu", pem.EncodeToMemory(&pem.Block{Type: "CERTIFICATE", Bytes: roh}), 0o644); err != nil {
		return err
	}
	if err := os.Rename(z.schlues+".neu", z.schlues); err != nil {
		return err
	}
	summe := sha256.Sum256(roh)
	log.Printf("tls: neues Zertifikat (ECDSA P-384), SHA-256 %s", hex.EncodeToString(summe[:]))
	return os.Rename(z.datei+".neu", z.datei)
}

func (z *zertifikate) lesen() tlsLage {
	if z == nil {
		return tlsLage{}
	}
	z.mu.Lock()
	defer z.mu.Unlock()
	return z.lage
}

// eigeneAdressen: alle IPv4-Adressen der Schnittstellen (ohne Loopback), ZENTRALE_IP zuerst.
func eigeneAdressen() []net.IP {
	var l []net.IP
	if v := net.ParseIP(os.Getenv("ZENTRALE_IP")); v != nil {
		l = append(l, v.To4())
	}
	adressen, _ := net.InterfaceAddrs()
	for _, a := range adressen {
		if n, ok := a.(*net.IPNet); ok && n.IP.To4() != nil && !n.IP.IsLoopback() && !n.IP.IsLinkLocalUnicast() {
			if !slices.ContainsFunc(l, n.IP.Equal) {
				l = append(l, n.IP.To4())
			}
		}
	}
	return l
}
