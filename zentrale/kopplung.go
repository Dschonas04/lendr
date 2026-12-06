package main

// Agenten koppeln sich selbst: Spreadr findet die Zentrale im LAN (mDNS _lendr-zentrale._tcp)
// oder bekommt ihre Adresse von Hand und schickt eine Kopplungsanfrage an den Agenten-Port.
//
// Beide Seiten tauschen X25519-Schlüssel und leiten daraus den gemeinsamen Schlüssel für
// die Fernverwaltung ab. Über die Leitung geht nur der öffentliche Teil. Gegen einen
// Mann in der Mitte zeigen beide Seiten einen sechsstelligen Code, der aus demselben
// Geheimnis stammt: erst wenn er auf beiden Seiten bestätigt ist, gilt die Kopplung.
//
// Damit niemand dazwischen seine Schlüssel so lange würfelt, bis beide Codes gleich sind,
// sagt Spreadr seinen öffentlichen Schlüssel zuerst nur als Hash zu, bekommt dann den der
// Zentrale und legt seinen erst danach offen (wie der Zahlenvergleich bei Bluetooth).
//
// Post-Quantum (ab 1.5.0): Spreadr schickt neben X25519 einen ML-KEM-768-Schlüssel mit, die
// Zentrale kapselt dazu ein zweites Geheimnis. Der Schlüssel hängt von beiden ab (hybrid),
// ein Quantenrechner, der X25519 bricht, kommt also nicht an ihn heran.

import (
	"crypto/ecdh"
	"crypto/mlkem"
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"regexp"
	"slices"
	"strings"
	"sync"
	"time"

	"golang.org/x/net/dns/dnsmessage"
)

const (
	anfrageDauer   = 10 * time.Minute
	zentraleDienst = "_lendr-zentrale._tcp.local."
)

// Anfrage ist eine noch nicht bestätigte Kopplung.
type Anfrage struct {
	ID      string    `json:"id"`
	Name    string    `json:"name"`
	Adresse string    `json:"adresse"`
	Port    int       `json:"port"`
	Code    string    `json:"code"`
	Version string    `json:"version"`
	Bis     time.Time `json:"bis"`
	Status  string    `json:"status"` // zugesagt, offen, bestaetigt, abgelehnt

	schluessel string
	zusage     []byte
	eigen      *ecdh.PrivateKey
	gruppe     string
}

type Anfragen struct {
	mu sync.Mutex
	l  []*Anfrage
}

func (a *Anfragen) aufraeumen() {
	jetzt := time.Now()
	a.l = slices.DeleteFunc(a.l, func(x *Anfrage) bool { return jetzt.After(x.Bis) })
}

func (a *Anfragen) offen() []Anfrage {
	a.mu.Lock()
	defer a.mu.Unlock()
	a.aufraeumen()
	var l []Anfrage
	for _, x := range a.l {
		if x.Status == "offen" {
			l = append(l, *x)
		}
	}
	return l
}

// ableiten muss genau wie kopplung::ableiten in Spreadr rechnen.
func ableiten(geteilt, agent, kopf []byte) (schluessel, code string) {
	h := sha256.New()
	h.Write([]byte("lendr-schluessel\x00"))
	h.Write(geteilt)
	h.Write(agent)
	h.Write(kopf)
	schluessel = hex.EncodeToString(h.Sum(nil))
	c := sha256.New()
	c.Write([]byte("lendr-code\x00"))
	c.Write(geteilt)
	c.Write(agent)
	c.Write(kopf)
	n := binary.BigEndian.Uint32(c.Sum(nil)[:4]) % 1000000
	return schluessel, fmt.Sprintf("%03d %03d", n/1000, n%1000)
}

var rechnerMuster = regexp.MustCompile(`^[\p{L}\p{N} ._'-]{1,64}$`)

type koppelWunsch struct {
	Rechner string `json:"rechner"`
	Port    int    `json:"port"`
	// sha256 des öffentlichen Schlüssels von Spreadr, offengelegt erst im zweiten Schritt.
	Zusage  string `json:"zusage"`
	Version string `json:"version"`
}

// agentenWege: ohne Anmeldung erreichbar, kann aber nur Anfragen stellen und deren
// Stand abfragen. Gekoppelt wird erst durch die Bestätigung in der Oberfläche.
func (z *Zentrale) agentenWege() http.Handler {
	m := http.NewServeMux()
	m.HandleFunc("POST /api/koppeln", z.koppelAnfrage)
	m.HandleFunc("POST /api/koppeln/{id}/offenlegen", z.koppelOffenlegen)
	m.HandleFunc("GET /api/koppeln/{id}", z.koppelStand)
	m.HandleFunc("POST /api/beitreten", z.beitreten)
	m.HandleFunc("GET /api/kopf", func(w http.ResponseWriter, r *http.Request) {
		json200(w, map[string]string{"lendr_zentrale": version, "name": kopfName()})
	})
	return m
}

func kopfName() string {
	h, _ := os.Hostname()
	if h == "" {
		h = "Server"
	}
	return "Spreadr-Zentrale " + h
}

// absenderGruppe: IPv4 einzeln, IPv6 je /64 (sonst zählt jede Adresse eines Netzes extra).
func absenderGruppe(adresse string) string {
	ip := net.ParseIP(adresse)
	if ip == nil || ip.To4() != nil {
		return adresse
	}
	return ip.Mask(net.CIDRMask(64, 128)).String() + "/64"
}

func gegenstelle(r *http.Request) string {
	h, _, err := net.SplitHostPort(r.RemoteAddr)
	if err != nil {
		return r.RemoteAddr
	}
	if ip := net.ParseIP(h); ip != nil && ip.To4() != nil {
		return ip.To4().String()
	}
	return h
}

func (z *Zentrale) koppelAnfrage(w http.ResponseWriter, r *http.Request) {
	var k koppelWunsch
	roh, err := io.ReadAll(io.LimitReader(r.Body, 4096))
	if err != nil || json.Unmarshal(roh, &k) != nil {
		fehler(w, http.StatusBadRequest, "Anfrage unlesbar")
		return
	}
	k.Rechner = strings.TrimSpace(k.Rechner)
	zusage, err := hex.DecodeString(k.Zusage)
	if err != nil || len(zusage) != 32 || !rechnerMuster.MatchString(k.Rechner) || k.Port < 1024 || k.Port > 65535 || len(k.Version) > 20 {
		fehler(w, http.StatusBadRequest, "Anfrage ungültig (Spreadr ab 1.5.0 nötig)")
		return
	}
	eigen, err := ecdh.X25519().GenerateKey(rand.Reader)
	if err != nil {
		fehler(w, http.StatusInternalServerError, "Zufall fehlt")
		return
	}
	von := gegenstelle(r)
	gruppe := absenderGruppe(von)

	z.anfragen.mu.Lock()
	z.anfragen.aufraeumen()
	jeGruppe := 0
	for _, x := range z.anfragen.l {
		// Alle Einträge zählen, auch abgelehnte: sonst gäbe ein Absender seinen Platz je
		// Gruppe frei, belegte aber weiter die gemeinsame Obergrenze.
		if x.gruppe == gruppe {
			jeGruppe++
		}
	}
	if jeGruppe >= 3 || len(z.anfragen.l) >= 50 {
		z.anfragen.mu.Unlock()
		fehler(w, http.StatusTooManyRequests, "zu viele offene Anfragen, bitte warten")
		return
	}
	a := &Anfrage{ID: neueID() + neueID(), Name: k.Rechner, Adresse: von, Port: k.Port, Version: k.Version,
		Bis: time.Now().Add(anfrageDauer), Status: "zugesagt", zusage: zusage, eigen: eigen, gruppe: gruppe}
	z.anfragen.l = append(z.anfragen.l, a)
	z.anfragen.mu.Unlock()
	json200(w, map[string]string{"id": a.ID, "oeffentlich": hex.EncodeToString(eigen.PublicKey().Bytes()), "kopf": kopfName()})
}

// koppelOffenlegen: zweiter Schritt, Spreadr zeigt seinen Schlüssel, der zur Zusage passen muss.
func (z *Zentrale) koppelOffenlegen(w http.ResponseWriter, r *http.Request) {
	var k struct {
		Oeffentlich string `json:"oeffentlich"`
		MLKEM       string `json:"mlkem"`
	}
	roh, err := io.ReadAll(io.LimitReader(r.Body, 8192))
	if err != nil || json.Unmarshal(roh, &k) != nil {
		fehler(w, http.StatusBadRequest, "Anfrage unlesbar")
		return
	}
	if k.MLKEM == "" {
		fehler(w, http.StatusBadRequest, "Spreadr ab 1.5.0 nötig (Post-Quantum-Kopplung)")
		return
	}
	pub, err := hex.DecodeString(k.Oeffentlich)
	ekRoh, err2 := hex.DecodeString(k.MLKEM)
	if err == nil {
		err = err2
	}
	summe := sha256.Sum256(append(slices.Clone(pub), ekRoh...))
	z.anfragen.mu.Lock()
	var a *Anfrage
	for _, x := range z.anfragen.l {
		if x.ID == r.PathValue("id") && x.Adresse == gegenstelle(r) && x.Status == "zugesagt" {
			a = x
		}
	}
	if a == nil {
		z.anfragen.mu.Unlock()
		fehler(w, http.StatusNotFound, "Anfrage abgelaufen")
		return
	}
	if err != nil || len(pub) != 32 || !hmacGleich(summe[:], a.zusage) {
		a.Status = "abgelehnt"
		z.anfragen.mu.Unlock()
		fehler(w, http.StatusBadRequest, "Schlüssel passt nicht zur Zusage")
		return
	}
	agent, err := ecdh.X25519().NewPublicKey(pub)
	var geteilt []byte
	if err == nil {
		geteilt, err = a.eigen.ECDH(agent)
	}
	var ek *mlkem.EncapsulationKey768
	if err == nil {
		ek, err = mlkem.NewEncapsulationKey768(ekRoh)
	}
	if err != nil {
		a.Status = "abgelehnt"
		z.anfragen.mu.Unlock()
		fehler(w, http.StatusBadRequest, "Schlüssel ungültig")
		return
	}
	ssKem, ct := ek.Encapsulate()
	a.schluessel, a.Code = ableiten(append(geteilt, ssKem...), append(slices.Clone(pub), ekRoh...), a.eigen.PublicKey().Bytes())
	a.eigen = nil
	a.Status = "offen"
	name, adresse, code := a.Name, a.Adresse, a.Code
	z.anfragen.mu.Unlock()
	z.melden(fmt.Sprintf("Kopplungsanfrage von %s (%s), Code %s", name, adresse, code))
	json200(w, map[string]string{"status": "offen", "mlkem_ct": hex.EncodeToString(ct)})
}

func hmacGleich(a, b []byte) bool {
	return len(a) == len(b) && subtle.ConstantTimeCompare(a, b) == 1
}

func (z *Zentrale) koppelStand(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	z.anfragen.mu.Lock()
	defer z.anfragen.mu.Unlock()
	for _, x := range z.anfragen.l {
		if x.ID == id && x.Adresse == gegenstelle(r) {
			json200(w, map[string]string{"status": x.Status})
			return
		}
	}
	fehler(w, http.StatusNotFound, "Anfrage abgelaufen")
}

// anfrageBeantworten: aus der Oberfläche, also angemeldet.
func (z *Zentrale) anfrageBeantworten(w http.ResponseWriter, r *http.Request) error {
	var e struct{ OK bool }
	if err := lesenJSON(r, &e); err != nil {
		return err
	}
	id := r.PathValue("id")
	z.anfragen.mu.Lock()
	var a *Anfrage
	for _, x := range z.anfragen.l {
		if x.ID == id && x.Status == "offen" {
			a = x
		}
	}
	if a == nil {
		z.anfragen.mu.Unlock()
		return errors.New("Anfrage abgelaufen")
	}
	if !e.OK {
		a.Status = "abgelehnt"
		z.anfragen.mu.Unlock()
		z.melden("Kopplung abgelehnt: " + a.Name)
		return nil
	}
	a.Status = "bestaetigt"
	// Spreadr übernimmt den Schlüssel erst, wenn es „bestaetigt“ liest; etwas Zeit lassen.
	a.Bis = time.Now().Add(2 * time.Minute)
	kopie := *a
	z.anfragen.mu.Unlock()

	err := z.daten.aendern(func(d *datenInhalt) error {
		for i := range d.Geraete {
			if d.Geraete[i].Adresse == kopie.Adresse && d.Geraete[i].Port == kopie.Port {
				d.Geraete[i].Schluessel = kopie.schluessel
				d.Geraete[i].Name = kopie.Name
				return nil
			}
		}
		d.Geraete = append(d.Geraete, Geraet{ID: neueID(), Name: kopie.Name, Adresse: kopie.Adresse,
			Port: kopie.Port, Schluessel: kopie.schluessel, ImVerbund: true})
		return nil
	})
	if err == nil {
		z.melden(fmt.Sprintf("Gekoppelt: %s (%s)", kopie.Name, kopie.Adresse))
	}
	return err
}

// ---- mDNS: die Zentrale meldet sich im LAN ----

func eigeneIPv4() net.IP {
	if v := os.Getenv("ZENTRALE_IP"); v != "" {
		return net.ParseIP(v).To4()
	}
	adressen, _ := net.InterfaceAddrs()
	for _, a := range adressen {
		if n, ok := a.(*net.IPNet); ok && n.IP.To4() != nil && !n.IP.IsLoopback() && !n.IP.IsLinkLocalUnicast() {
			return n.IP.To4()
		}
	}
	return nil
}

// melden beantwortet mDNS-Fragen nach _lendr-zentrale._tcp mit PTR, SRV, TXT und A.
func (z *Zentrale) mdnsAntworten(port int) {
	gruppe := &net.UDPAddr{IP: net.IPv4(224, 0, 0, 251), Port: 5353}
	for {
		c, err := net.ListenMulticastUDP("udp4", nil, gruppe)
		if err != nil {
			time.Sleep(time.Minute)
			continue
		}
		puffer := make([]byte, 9000)
		for {
			n, _, err := c.ReadFromUDP(puffer)
			if err != nil {
				break
			}
			var m dnsmessage.Message
			if m.Unpack(puffer[:n]) != nil || m.Header.Response {
				continue
			}
			gefragt := slices.ContainsFunc(m.Questions, func(q dnsmessage.Question) bool {
				return strings.EqualFold(q.Name.String(), zentraleDienst) && (q.Type == dnsmessage.TypePTR || q.Type == dnsmessage.TypeALL)
			})
			if !gefragt {
				continue
			}
			if antwort, err := mdnsAntwort(port, z.identitaet.Fingerabdruck()); err == nil {
				_, _ = c.WriteToUDP(antwort, gruppe)
			}
		}
		c.Close()
	}
}

func mdnsAntwort(port int, fp string) ([]byte, error) {
	ip := eigeneIPv4()
	if ip == nil {
		return nil, errors.New("keine Adresse")
	}
	h, _ := os.Hostname()
	if h == "" {
		h = "spreadr-zentrale"
	}
	instanz := dnsmessage.MustNewName(strings.ReplaceAll(h, ".", "-") + "." + zentraleDienst)
	ziel := dnsmessage.MustNewName(strings.ReplaceAll(h, ".", "-") + ".local.")
	b := dnsmessage.NewBuilder(nil, dnsmessage.Header{Response: true, Authoritative: true})
	b.EnableCompression()
	if err := b.StartAnswers(); err != nil {
		return nil, err
	}
	kopf := func(name dnsmessage.Name, typ dnsmessage.Type) dnsmessage.ResourceHeader {
		return dnsmessage.ResourceHeader{Name: name, Type: typ, Class: dnsmessage.ClassINET, TTL: 120}
	}
	if err := b.PTRResource(kopf(dnsmessage.MustNewName(zentraleDienst), dnsmessage.TypePTR), dnsmessage.PTRResource{PTR: instanz}); err != nil {
		return nil, err
	}
	if err := b.StartAdditionals(); err != nil {
		return nil, err
	}
	if err := b.SRVResource(kopf(instanz, dnsmessage.TypeSRV), dnsmessage.SRVResource{Target: ziel, Port: uint16(port)}); err != nil {
		return nil, err
	}
	if err := b.TXTResource(kopf(instanz, dnsmessage.TypeTXT), dnsmessage.TXTResource{TXT: []string{"version=" + version, "name=" + kopfName(), "fp=" + fp}}); err != nil {
		return nil, err
	}
	var a [4]byte
	copy(a[:], ip)
	if err := b.AResource(kopf(ziel, dnsmessage.TypeA), dnsmessage.AResource{A: a}); err != nil {
		return nil, err
	}
	return b.Finish()
}
