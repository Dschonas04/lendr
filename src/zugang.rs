//! Welche Gegenstellen sich verbinden dürfen.
//!
//! Der llama.cpp-RPC-Dienst selbst kennt keine Anmeldung. Lendr lässt ihn deshalb nur auf
//! 127.0.0.1 lauschen und nimmt Verbindungen von außen selbst an: nur Adressen aus dieser
//! Liste werden durchgereicht.

use ipnet::IpNet;
use std::net::IpAddr;
use std::str::FromStr;

#[derive(Clone, Debug)]
pub struct Zugang {
    netze: Vec<IpNet>,
}

/// Private Netze, die ohne eigene Liste erlaubt sind.
const PRIVAT: &[&str] = &[
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "127.0.0.0/8",
    "fc00::/7",
    "fe80::/10",
    "::1/128",
];

impl Zugang {
    /// Liest eine Liste wie `10.0.2.16, 192.168.1.0/24`. Leer heißt: nur private Netze.
    pub fn aus_text(text: &str) -> Result<Self, String> {
        let teile: Vec<&str> = text
            .split([',', ';', ' ', '\n'])
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect();
        let quellen: Vec<&str> = if teile.is_empty() {
            PRIVAT.to_vec()
        } else {
            teile
        };
        let mut netze = Vec::new();
        for t in quellen {
            let netz = if t.contains('/') {
                IpNet::from_str(t).map_err(|_| format!("„{t}“ ist kein gültiges Netz"))?
            } else {
                let ip =
                    IpAddr::from_str(t).map_err(|_| format!("„{t}“ ist keine gültige Adresse"))?;
                IpNet::from(ip)
            };
            netze.push(netz);
        }
        Ok(Self { netze })
    }

    pub fn erlaubt(&self, ip: IpAddr) -> bool {
        // IPv4 über IPv6 (::ffff:a.b.c.d) wie IPv4 behandeln.
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
            v4 => v4,
        };
        self.netze.iter().any(|n| n.contains(&ip))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn leer_heisst_privat() {
        let z = Zugang::aus_text("").unwrap();
        assert!(z.erlaubt(ip("10.0.2.16")));
        assert!(z.erlaubt(ip("192.168.178.20")));
        assert!(!z.erlaubt(ip("8.8.8.8")));
        assert!(!z.erlaubt(ip("172.32.0.1")));
    }

    #[test]
    fn einzelne_adressen_und_netze() {
        let z = Zugang::aus_text("10.0.2.16; 192.168.1.0/24").unwrap();
        assert!(z.erlaubt(ip("10.0.2.16")));
        assert!(!z.erlaubt(ip("10.0.2.17")));
        assert!(z.erlaubt(ip("192.168.1.99")));
        assert!(z.erlaubt(ip("::ffff:10.0.2.16")));
    }

    #[test]
    fn fehler_wird_gemeldet() {
        assert!(Zugang::aus_text("10.0.2.300").is_err());
        assert!(Zugang::aus_text("10.0.0.0/40").is_err());
    }
}
