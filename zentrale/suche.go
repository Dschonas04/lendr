package main

// Findet Spreadr-Rechner im Netz: Spreadr meldet sich per mDNS als _lendr._tcp.
// Eigene kleine Abfrage: eine PTR-Frage an 224.0.0.251:5353, dann vier Sekunden
// lang in der Gruppe mithören (PTR, SRV, TXT und A stehen meist im selben Paket).

import (
	"net"
	"slices"
	"strconv"
	"strings"
	"sync"
	"time"

	"golang.org/x/net/dns/dnsmessage"
)

const spreadrDienst = "_lendr._tcp.local."

// Fund ist ein Spreadr im Netz, gekoppelt oder nicht.
type Fund struct {
	Name    string `json:"name"`
	Adresse string `json:"adresse"`
	Port    int    `json:"port"`
	Version string `json:"version"`
	RPCPort int    `json:"rpc_port"`
}

type Suche struct {
	mu    sync.RWMutex
	funde []Fund
}

func (s *Suche) lesen() []Fund {
	s.mu.RLock()
	defer s.mu.RUnlock()
	return slices.Clone(s.funde)
}

func (s *Suche) laufen() {
	for {
		if f, err := suchen(4 * time.Second); err == nil {
			s.mu.Lock()
			s.funde = f
			s.mu.Unlock()
		}
		time.Sleep(26 * time.Second)
	}
}

func frage() ([]byte, error) {
	b := dnsmessage.NewBuilder(nil, dnsmessage.Header{})
	if err := b.StartQuestions(); err != nil {
		return nil, err
	}
	if err := b.Question(dnsmessage.Question{
		Name: dnsmessage.MustNewName(spreadrDienst), Type: dnsmessage.TypePTR, Class: dnsmessage.ClassINET,
	}); err != nil {
		return nil, err
	}
	return b.Finish()
}

func suchen(dauer time.Duration) ([]Fund, error) {
	gruppe := &net.UDPAddr{IP: net.IPv4(224, 0, 0, 251), Port: 5353}
	// Nicht jeder mDNS-Dienst antwortet direkt (Spreadr per mdns-sd antwortet an die Gruppe),
	// deshalb selbst in der Gruppe auf 5353 mithören.
	c, err := net.ListenMulticastUDP("udp4", nil, gruppe)
	if err != nil {
		return nil, err
	}
	defer c.Close()
	q, err := frage()
	if err != nil {
		return nil, err
	}
	if _, err := c.WriteToUDP(q, gruppe); err != nil {
		return nil, err
	}
	_ = c.SetReadDeadline(time.Now().Add(dauer))
	puffer := make([]byte, 9000)
	var pakete [][]byte
	for {
		n, _, err := c.ReadFromUDP(puffer)
		if err != nil {
			break
		}
		pakete = append(pakete, slices.Clone(puffer[:n]))
	}
	return auswerten(pakete), nil
}

// auswerten setzt aus allen Antworten die Funde zusammen.
func auswerten(pakete [][]byte) []Fund {
	instanzen := map[string]bool{}
	srv := map[string]dnsmessage.SRVResource{}
	txt := map[string][]string{}
	a := map[string]string{}
	for _, p := range pakete {
		var m dnsmessage.Message
		if m.Unpack(p) != nil {
			continue
		}
		for _, r := range slices.Concat(m.Answers, m.Additionals) {
			name := strings.ToLower(r.Header.Name.String())
			switch b := r.Body.(type) {
			case *dnsmessage.PTRResource:
				if name == spreadrDienst {
					instanzen[b.PTR.String()] = true
				}
			case *dnsmessage.SRVResource:
				srv[r.Header.Name.String()] = *b
			case *dnsmessage.TXTResource:
				txt[r.Header.Name.String()] = b.TXT
			case *dnsmessage.AResource:
				a[name] = net.IP(b.A[:]).String()
			}
		}
	}
	var funde []Fund
	for inst := range instanzen {
		s, ok := srv[inst]
		if !ok {
			continue
		}
		ip := a[strings.ToLower(s.Target.String())]
		if ip == "" {
			continue
		}
		f := Fund{Name: strings.TrimSuffix(inst, "."+spreadrDienst), Adresse: ip, Port: int(s.Port)}
		f.Name = strings.ReplaceAll(f.Name, `\ `, " ")
		for _, t := range txt[inst] {
			if v, ok := strings.CutPrefix(t, "version="); ok {
				f.Version = v
			}
			if v, ok := strings.CutPrefix(t, "rpc="); ok {
				f.RPCPort, _ = strconv.Atoi(v)
			}
		}
		funde = append(funde, f)
	}
	slices.SortFunc(funde, func(x, y Fund) int { return strings.Compare(x.Name, y.Name) })
	return funde
}
