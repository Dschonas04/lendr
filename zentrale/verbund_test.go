package main

import (
	"net"
	"strings"
	"testing"
)

func TestSignaturWieSpreadr(t *testing.T) {
	// Gegenprobe zu verwaltung::signatur in Spreadr (gleicher Aufbau, HMAC-SHA256).
	a := signatur("geheim", "GET", "/api/zustand", 1700000000, nil)
	if len(a) != 64 || a == signatur("geheim", "GET", "/api/zustand", 1700000001, nil) {
		t.Fatal(a)
	}
}

func TestIniText(t *testing.T) {
	s := iniText([]Modell{{Name: "qwen", Datei: "/m/q.gguf", Kontext: 32768}}, []string{"10.0.0.5:50052", "10.0.0.7:50052"})
	for _, w := range []string{"[qwen]", "model = /m/q.gguf", "rpc = 10.0.0.5:50052,10.0.0.7:50052", "ctx-size = 32768"} {
		if !strings.Contains(s, w) {
			t.Fatalf("%q fehlt in\n%s", w, s)
		}
	}
	if strings.Contains(iniText([]Modell{{Name: "x", Datei: "/x.gguf"}}, nil), "rpc") {
		t.Fatal("ohne Rechner kein rpc")
	}
}

func TestZielAus(t *testing.T) {
	u, n, err := zielAus("https://huggingface.co/a/b/blob/main/M-Q4_K_M.gguf")
	if err != nil || n != "M-Q4_K_M.gguf" || !strings.Contains(u.Path, "/resolve/") {
		t.Fatal(u, n, err)
	}
	for _, schlecht := range []string{"http://x/y.gguf", "https://x/../etc/passwd", "https://x/y.bin", "https://x/.gguf"} {
		if _, _, err := zielAus(schlecht); err == nil {
			t.Fatal(schlecht)
		}
	}
}

func TestHauptversion(t *testing.T) {
	if hauptversion("v11.0.0") != hauptversion("11.0.0") {
		t.Fatal("v-Präfix")
	}
}

func TestTeile(t *testing.T) {
	l := teile("Qwen4-35B-A3B-Q4_K_M-00001-of-00003.gguf")
	if len(l) != 3 || l[2] != "Qwen4-35B-A3B-Q4_K_M-00003-of-00003.gguf" {
		t.Fatal(l)
	}
	if len(teile("x.gguf")) != 1 {
		t.Fatal("ungeteilt")
	}
}

func TestOeffentlich(t *testing.T) {
	for _, x := range []string{"10.0.2.16", "127.0.0.1", "192.168.1.1", "100.64.1.1", "169.254.1.1", "::1", "fd00::1"} {
		if oeffentlich(net.ParseIP(x)) {
			t.Fatal(x)
		}
	}
	if !oeffentlich(net.ParseIP("18.164.1.1")) {
		t.Fatal("öffentlich")
	}
}

func TestAbleitenFest(t *testing.T) {
	// Gleiche Werte prüft kopplung::tests in Spreadr.
	g := make([]byte, 32)
	a := make([]byte, 32)
	k := make([]byte, 32)
	for i := range g {
		g[i], a[i], k[i] = byte(i), byte(i+32), byte(i+64)
	}
	s, c := ableiten(g, a, k)
	if s != "e967bc0abd0605c9cb23bf09af60c481ed6568405131902fe641e32e07c2b9e9" || c != "705 952" {
		t.Fatal(s, c)
	}
}

func TestIniExtra(t *testing.T) {
	txt := iniText([]Modell{{Name: "m", Datei: "/x.gguf", Extra: map[string]string{"override-kv": "a=int:1", "b": "2"}}}, nil)
	if !strings.Contains(txt, "b = 2\noverride-kv = a=int:1\n") {
		t.Fatal(txt)
	}
	if extraPruefen(map[string]string{"rpc": "x"}) == nil || extraPruefen(map[string]string{"temp": "1\n[b]"}) == nil || extraPruefen(map[string]string{"log-file": "x"}) == nil || extraPruefen(map[string]string{"override-kv": "x=int:1"}) != nil {
		t.Fatal("extraPruefen")
	}
}
