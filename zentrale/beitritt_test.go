package main

import (
	"bytes"
	"crypto/ecdh"
	"crypto/mldsa"
	"crypto/mlkem"
	"crypto/rand"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"net"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

// Vektor für beitritt.rs in Spreadr: dieselben Eingaben müssen denselben Schlüssel ergeben.
func TestBeitrittAbleitenVektor(t *testing.T) {
	b := beitrittWunsch{Einladung: "abc", Rechner: "PC", Port: 50053, Version: "1.5.0", X25519: "aa", MLKEM: "bb", Ziel: "10.0.2.16:50054"}
	g := bytes.Repeat([]byte{1}, 32)
	m, s := beitrittAbleiten(g, bytes.Repeat([]byte{2}, 32), bytes.Repeat([]byte{3}, 32), b, "cc", "dd")
	if hex.EncodeToString(m) != "2fb1c3d227c95eef158507727f95bd6a3076ea7898a2f9b370525c6c7d44160f" ||
		s != "1da14613f257f93f73971813d1d2fdfc2a04a8078dde94306c68bb88acaf3f08" ||
		hex.EncodeToString(hmacSumme(g, b.nachweisText())) != "1fcf7dd59a633043e68fc6e96c50b19a7b6320d744f365af0abdb40e6992df70" {
		t.Fatalf("Vektor geändert: %x %s %x", m, s, hmacSumme(g, b.nachweisText()))
	}
}

func TestEinladungAnhang(t *testing.T) {
	a := einladungAnhang(einladungDaten{V: 1, Einladung: "x"})
	if string(a[len(a)-16:]) != einladungMagie {
		t.Fatal("Magie fehlt")
	}
	n := binary.BigEndian.Uint32(a[len(a)-20 : len(a)-16])
	var d einladungDaten
	if err := json.Unmarshal(a[len(a)-20-int(n):len(a)-20], &d); err != nil || d.Einladung != "x" {
		t.Fatal(err, d)
	}
}

func TestTLSNoetig(t *testing.T) {
	for adr, soll := range map[string]bool{"127.0.0.1:28430": false, "0.0.0.0:8430": true, "localhost:1": false, "[::1]:5": false} {
		if tlsNoetig("", adr) != soll {
			t.Error(adr)
		}
	}
	if tlsNoetig("an", "127.0.0.1:1") != true || tlsNoetig("aus", "0.0.0.0:1") != false {
		t.Error("Schalter")
	}
}

// Ganzer Beitritt wie ein Agent: Nachweis, Antwort prüfen, Schlüssel gleich, nur einmal.
func TestBeitreten(t *testing.T) {
	dir := t.TempDir()
	daten, _ := datenLaden(dir)
	id, err := identitaetLaden(dir)
	if err != nil {
		t.Fatal(err)
	}
	z := &Zentrale{daten: daten, identitaet: id, sso: NeuesSSO("t", dir+"/sso.json", "X")}
	geheim := bytes.Repeat([]byte{9}, 32)
	_ = daten.aendern(func(d *datenInhalt) error {
		d.Einladungen = append(d.Einladungen, Einladung{ID: "ein1", Geheimnis: hex.EncodeToString(geheim), Bis: time.Now().Add(time.Hour)})
		return nil
	})
	srv := httptest.NewServer(z.agentenWege())
	defer srv.Close()

	versuch := func(nachweisFalsch bool) (int, map[string]string, beitrittWunsch, *ecdh.PrivateKey, *mlkem.DecapsulationKey768) {
		x, _ := ecdh.X25519().GenerateKey(rand.Reader)
		dk, _ := mlkem.GenerateKey768()
		b := beitrittWunsch{Einladung: "ein1", Rechner: "TestPC", Port: 50053, Version: "1.5.0",
			X25519: hex.EncodeToString(x.PublicKey().Bytes()), MLKEM: hex.EncodeToString(dk.EncapsulationKey().Bytes()),
			Ziel: strings.TrimPrefix(srv.URL, "http://")}
		k := geheim
		if nachweisFalsch {
			k = bytes.Repeat([]byte{8}, 32)
		}
		b.Nachweis = hex.EncodeToString(hmacSumme(k, b.nachweisText()))
		roh, _ := json.Marshal(b)
		a, err := http.Post(srv.URL+"/api/beitreten", "application/json", bytes.NewReader(roh))
		if err != nil {
			t.Fatal(err)
		}
		defer a.Body.Close()
		var m map[string]string
		_ = json.NewDecoder(a.Body).Decode(&m)
		return a.StatusCode, m, b, x, dk
	}
	if c, _, _, _, _ := versuch(true); c != http.StatusForbidden {
		t.Fatalf("falscher Nachweis: %d", c)
	}
	c, m, b, x, dk := versuch(false)
	if c != 200 {
		t.Fatalf("Beitritt: %d %v", c, m)
	}
	pubRoh, _ := hex.DecodeString(m["identitaet"])
	summe := sha256.Sum256(pubRoh)
	if hex.EncodeToString(summe[:]) != id.Fingerabdruck() {
		t.Fatal("Fingerabdruck")
	}
	zX, _ := hex.DecodeString(m["x25519"])
	zPub, _ := ecdh.X25519().NewPublicKey(zX)
	ssX, _ := x.ECDH(zPub)
	ct, _ := hex.DecodeString(m["mlkem_ct"])
	ssK, err := dk.Decapsulate(ct)
	if err != nil {
		t.Fatal(err)
	}
	mit, schluessel := beitrittAbleiten(geheim, ssX, ssK, b, m["x25519"], m["mlkem_ct"])
	pk, _ := mldsa.NewPublicKey(mldsa.MLDSA65(), pubRoh)
	sig, _ := hex.DecodeString(m["signatur"])
	if err := mldsa.Verify(pk, append([]byte("lendr-beitritt-z\x00"), mit...), sig, &mldsa.Options{}); err != nil {
		t.Fatal("Signatur", err)
	}
	g := daten.geraete()
	if len(g) != 1 || g[0].Schluessel != schluessel || g[0].Name != "TestPC" || g[0].Port != 50053 {
		t.Fatalf("Gerät %+v", g)
	}
	// Wiederholung vom selben Rechner geht, gleiche Einladung von woanders nicht (hier gleiche Adresse).
	if c, _, _, _, _ := versuch(false); c != 200 {
		t.Fatalf("Wiederholung: %d", c)
	}
	_ = daten.aendern(func(d *datenInhalt) error { d.Einladungen[0].Adresse = "10.9.9.9"; return nil })
	if c, _, _, _, _ := versuch(false); c != http.StatusGone {
		t.Fatalf("zweiter Rechner: %d", c)
	}
}

func TestEigeneZiel(t *testing.T) {
	lokal := &net.TCPAddr{IP: net.IPv4(10, 0, 2, 16), Port: 50054}
	if !eigeneZiel("10.0.2.16:50054", lokal) || eigeneZiel("10.0.2.16:1", lokal) ||
		eigeneZiel("127.0.0.1:50054", lokal) || eigeneZiel("203.0.113.9:50054", lokal) || eigeneZiel("kaputt", lokal) {
		t.Fatal("eigeneZiel")
	}
	t.Setenv("ZENTRALE_IP", "192.168.1.5")
	if !eigeneZiel("192.168.1.5:50054", lokal) {
		t.Fatal("ZENTRALE_IP")
	}
}
