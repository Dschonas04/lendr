//! Kopplung mit einer Spreadr-Zentrale (Spreadr ist der Agent, die Zentrale der Kopf).
//!
//! Spreadr findet Zentralen im LAN per mDNS (`_lendr-zentrale._tcp`) oder bekommt die Adresse
//! von Hand. Beide Seiten tauschen X25519-Schlüssel, der gemeinsame Schlüssel für die
//! Fernverwaltung geht nie über die Leitung. Beide zeigen einen sechsstelligen Code aus
//! demselben Geheimnis: erst wenn er in Spreadr UND in der Zentrale bestätigt ist, übernimmt
//! Spreadr den Schlüssel, trägt die Zentrale bei „Erlaubte Server“ ein und schaltet die
//! Fernverwaltung an. Spreadr sagt seinen Schlüssel zuerst nur als Hash zu und legt ihn erst
//! offen, wenn die Zentrale ihren geschickt hat: so kann niemand dazwischen passende Codes
//! erwürfeln. Ab 1.5.0 hybrid Post-Quantum: zu X25519 kommt ML-KEM-768, der Schlüssel hängt
//! von beiden Geheimnissen ab.

use crate::einstellungen::Einstellungen;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DIENST: &str = "_lendr-zentrale._tcp.local.";
pub const STANDARD_PORT: u16 = 50054;

/// Eine Zentrale im LAN.
#[derive(Clone, Debug, PartialEq)]
pub struct Fund {
    pub name: String,
    pub adresse: IpAddr,
    pub port: u16,
    /// Die ersten 16 Zeichen des Fingerabdrucks (TXT fp, ab Zentrale 1.5.0).
    pub fingerabdruck: Option<String>,
}

/// Sucht laufend nach Zentralen, solange das Objekt lebt.
pub struct Suche {
    daemon: mdns_sd::ServiceDaemon,
    pub funde: Arc<Mutex<Vec<Fund>>>,
}

impl Suche {
    pub fn starten() -> Option<Self> {
        let daemon = mdns_sd::ServiceDaemon::new().ok()?;
        let rx = daemon.browse(DIENST).ok()?;
        let funde: Arc<Mutex<Vec<Fund>>> = Arc::default();
        let f2 = funde.clone();
        std::thread::spawn(move || {
            while let Ok(e) = rx.recv() {
                match e {
                    mdns_sd::ServiceEvent::ServiceResolved(info) => {
                        let name = info
                            .get_property_val_str("name")
                            .map(str::to_string)
                            .unwrap_or_else(|| {
                                info.get_fullname()
                                    .trim_end_matches(DIENST)
                                    .trim_end_matches('.')
                                    .to_string()
                            });
                        let Some(adresse) = info
                            .get_addresses()
                            .iter()
                            .find(|a| a.is_ipv4())
                            .map(|a| a.to_ip_addr())
                        else {
                            continue;
                        };
                        let fund = Fund {
                            name,
                            adresse,
                            port: info.get_port(),
                            fingerabdruck: info.get_property_val_str("fp").map(str::to_string),
                        };
                        let mut l = f2.lock().unwrap();
                        l.retain(|x| x.adresse != fund.adresse);
                        l.push(fund);
                    }
                    mdns_sd::ServiceEvent::SearchStopped(_) => break,
                    _ => {}
                }
            }
        });
        Some(Self { daemon, funde })
    }
}

impl Drop for Suche {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stand {
    Verbinde(String),
    /// Wartet auf Bestätigung in der Zentrale.
    Code {
        kopf: String,
        code: String,
    },
    Fertig {
        kopf: String,
        adresse: IpAddr,
    },
    Fehler(String),
}

/// Liest „10.0.2.16“, „10.0.2.16:50054“ oder einen Hostnamen.
pub fn adresse_lesen(text: &str) -> Result<SocketAddr, String> {
    let t = text.trim();
    if t.is_empty() {
        return Err("Bitte die Adresse der Zentrale angeben".into());
    }
    let mit_port = if t.parse::<IpAddr>().is_ok() || !t.contains(':') {
        format!("{t}:{STANDARD_PORT}")
    } else {
        t.to_string()
    };
    mit_port
        .to_socket_addrs()
        .map_err(|_| format!("Adresse „{t}“ nicht gefunden"))?
        .find(|a| a.is_ipv4())
        .ok_or_else(|| format!("Adresse „{t}“ hat keine IPv4"))
}

/// Gemeinsamer Schlüssel und Code, genau wie `ableiten` in der Zentrale.
pub fn ableiten(geteilt: &[u8], agent: &[u8], kopf: &[u8]) -> (String, String) {
    let mut h = Sha256::new();
    h.update(b"lendr-schluessel\0");
    h.update(geteilt);
    h.update(agent);
    h.update(kopf);
    let schluessel = hex::encode(h.finalize());
    let mut c = Sha256::new();
    c.update(b"lendr-code\0");
    c.update(geteilt);
    c.update(agent);
    c.update(kopf);
    let d = c.finalize();
    let n = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) % 1_000_000;
    (schluessel, format!("{:03} {:03}", n / 1000, n % 1000))
}

#[derive(Deserialize)]
struct AntwortAnfrage {
    id: String,
    oeffentlich: String,
    kopf: String,
}

#[derive(Deserialize)]
struct Offengelegt {
    mlkem_ct: String,
}

#[derive(Deserialize)]
struct AntwortStand {
    status: String,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(concat!("Spreadr/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(8))
        .build()
}

fn fehlertext(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(_, a) => a
            .into_json::<serde_json::Value>()
            .ok()
            .and_then(|v| v["fehler"].as_str().map(str::to_string))
            .unwrap_or_else(|| "Zentrale lehnt ab".into()),
        ureq::Error::Transport(_) => "Zentrale nicht erreichbar".into(),
    }
}

/// Koppelt mit der Zentrale unter `ziel`. Meldet den Stand über `melden`. `lokal` sagt, ob
/// der Benutzer den Code in Spreadr bestätigt hat (`None` = noch nicht, `Some(false)` = Abbruch).
/// Blockiert bis beide Seiten bestätigt haben, eine ablehnt oder 10 Minuten um sind.
pub fn koppeln(
    ziel: SocketAddr,
    melden: &dyn Fn(Stand),
    lokal: &dyn Fn() -> Option<bool>,
) -> Result<(String, IpAddr), String> {
    melden(Stand::Verbinde(ziel.to_string()));
    let mut e = Einstellungen::laden();
    let mut zufall = [0u8; 32];
    getrandom::fill(&mut zufall).map_err(|e| e.to_string())?;
    let geheim = x25519_dalek::StaticSecret::from(zufall);
    let eigen = x25519_dalek::PublicKey::from(&geheim);
    let mut saat = [0u8; 64];
    getrandom::fill(&mut saat).map_err(|e| e.to_string())?;
    let dk = ml_kem::DecapsulationKey::<ml_kem::MlKem768>::from_seed(saat.into());
    let ek: Vec<u8> = {
        use ml_kem::KeyExport;
        dk.encapsulation_key().to_bytes().to_vec()
    };
    // Agent-Teil der Mitschrift: X25519 und ML-KEM zusammen.
    let mut agent_teil = eigen.as_bytes().to_vec();
    agent_teil.extend_from_slice(&ek);
    let rechner = sysinfo::System::host_name().unwrap_or_else(|_| "Spreadr".into());
    let rechner: String = rechner
        .chars()
        .filter(|c| c.is_alphanumeric() || " ._-'".contains(*c))
        .take(64)
        .collect();

    let basis = format!("http://{ziel}");
    let a: AntwortAnfrage = agent()
        .post(&format!("{basis}/api/koppeln"))
        .send_json(serde_json::json!({
            "rechner": if rechner.is_empty() { "Spreadr".to_string() } else { rechner },
            "port": e.verwaltungs_port(),
            "zusage": hex::encode(Sha256::digest(&agent_teil)),
            "version": env!("CARGO_PKG_VERSION"),
        }))
        .map_err(fehlertext)?
        .into_json()
        .map_err(|_| "Antwort der Zentrale unlesbar".to_string())?;
    let kopf_pub: [u8; 32] = hex::decode(&a.oeffentlich)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or("Schlüssel der Zentrale ungültig")?;
    // Erst jetzt, nachdem die Zentrale ihren Schlüssel festgelegt hat, den eigenen zeigen.
    let o: Offengelegt = agent()
        .post(&format!("{basis}/api/koppeln/{}/offenlegen", a.id))
        .send_json(serde_json::json!({
            "oeffentlich": hex::encode(eigen.as_bytes()),
            "mlkem": hex::encode(&ek),
        }))
        .map_err(fehlertext)?
        .into_json()
        .map_err(|_| "Antwort der Zentrale unlesbar (Zentrale ab 1.5.0 nötig)".to_string())?;
    let geteilt = geheim.diffie_hellman(&x25519_dalek::PublicKey::from(kopf_pub));
    if !geteilt.was_contributory() {
        return Err("Schlüssel der Zentrale ungültig".into());
    }
    let ct_roh = hex::decode(&o.mlkem_ct).map_err(|_| "ML-KEM-Kapsel unlesbar")?;
    let ct = ml_kem::Ciphertext::<ml_kem::MlKem768>::try_from(&ct_roh[..])
        .map_err(|_| "ML-KEM-Kapsel ungültig")?;
    let ss_k = {
        use ml_kem::kem::Decapsulate;
        dk.decapsulate(&ct)
    };
    let mut beide = geteilt.as_bytes().to_vec();
    beide.extend_from_slice(&ss_k);
    let (schluessel, code) = ableiten(&beide, &agent_teil, &kopf_pub);
    let kopf: String = a.kopf.chars().take(80).collect();
    melden(Stand::Code {
        kopf: kopf.clone(),
        code,
    });

    let ende = Instant::now() + Duration::from_secs(600);
    let mut zentrale_ok = false;
    while Instant::now() < ende {
        std::thread::sleep(Duration::from_millis(1500));
        match lokal() {
            Some(false) => return Err("Abgebrochen".into()),
            Some(true) if zentrale_ok => {
                let ip = ziel.ip();
                // Neu laden: der Benutzer kann in der Zwischenzeit gespeichert haben.
                e = Einstellungen::laden();
                let schon = e
                    .erlaubt
                    .split([',', ';', ' '])
                    .any(|t| t.trim() == ip.to_string());
                if !schon {
                    e.erlaubt = if e.erlaubt.trim().is_empty() {
                        ip.to_string()
                    } else {
                        format!("{}, {ip}", e.erlaubt.trim())
                    };
                }
                e.fernverwaltung = true;
                e.schluessel = schluessel;
                e.speichern().map_err(|f| format!("Speichern: {f}"))?;
                crate::verwaltung::EINSTELLUNGEN_STAND.fetch_add(1, Ordering::Relaxed);
                melden(Stand::Fertig {
                    kopf: kopf.clone(),
                    adresse: ip,
                });
                return Ok((kopf, ip));
            }
            _ => {}
        }
        if zentrale_ok {
            continue;
        }
        let st: AntwortStand = match agent().get(&format!("{basis}/api/koppeln/{}", a.id)).call() {
            Ok(x) => x.into_json().map_err(|_| "Antwort unlesbar".to_string())?,
            Err(ureq::Error::Transport(_)) => continue,
            Err(f) => return Err(fehlertext(f)),
        };
        match st.status.as_str() {
            "bestaetigt" => zentrale_ok = true,
            "abgelehnt" => return Err("In der Zentrale abgelehnt".into()),
            _ => {}
        }
    }
    Err("Nicht rechtzeitig bestätigt".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ableiten_wie_zentrale() {
        let g: Vec<u8> = (0..32).collect();
        let a: Vec<u8> = (32..64).collect();
        let k: Vec<u8> = (64..96).collect();
        let (s, c) = ableiten(&g, &a, &k);
        assert_eq!(
            s,
            "e967bc0abd0605c9cb23bf09af60c481ed6568405131902fe641e32e07c2b9e9"
        );
        assert_eq!(c, "705 952");
    }

    #[test]
    fn adressen() {
        assert_eq!(adresse_lesen("10.0.2.16").unwrap().port(), STANDARD_PORT);
        assert_eq!(adresse_lesen("10.0.2.16:1234").unwrap().port(), 1234);
        assert!(adresse_lesen("").is_err());
    }
}
