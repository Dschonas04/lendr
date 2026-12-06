package main

import "testing"

func TestRechnerName(t *testing.T) {
	for ein, aus := range map[string]string{
		"MacBook-Pro-von-Jonas-2.fritz.box": "macbook-pro-von-jonas-2",
		"MacBook-Pro-von-Jonas-2.local":     "macbook-pro-von-jonas-2",
		" JonasPC ":                         "jonaspc",
		"":                                  "",
	} {
		if g := rechnerName(ein); g != aus {
			t.Errorf("rechnerName(%q) = %q, erwartet %q", ein, g, aus)
		}
	}
}
