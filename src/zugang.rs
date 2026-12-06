//! Welche Gegenstellen sich verbinden dürfen.
//!
//! Der llama.cpp-RPC-Dienst selbst kennt keine Anmeldung. Spreadr lässt ihn deshalb nur auf
//! 127.0.0.1 lauschen und nimmt Verbindungen von außen selbst an: nur Adressen aus dieser
//! Liste werden durchgereicht.

use ipnet::IpNet;
use std::net::IpAddr;
use std::str::FromStr;

#[derive(Clone, Debug)]
pub struct Zugang {
    netze: Vec<IpNet>,
}

impl Zugang {
    /// Liest eine Liste wie `10.0.2.16, 192.168.1.0/24`. Eine leere Liste ist ein Fehler:
    /// ohne ausdrücklich erlaubte Server gibt Spreadr nichts frei.
    pub fn aus_text(text: &str) -> Result<Self, String> {
        let teile: Vec<&str> = text
            .split([',', ';', ' ', '\n'])
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect();
        if teile.is_empty() {
            return Err(
                "Bitte unter Einstellungen die Adresse des Servers bei „Erlaubte Server“ eintragen"
                    .into(),
            );
        }
        let mut netze = Vec::new();
        for t in teile {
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
    fn leer_ist_nicht_erlaubt() {
        assert!(Zugang::aus_text("").is_err());
        assert!(Zugang::aus_text(" , ").is_err());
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
