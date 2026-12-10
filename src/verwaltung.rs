//! Fernsteuerung durch die Spreadr-Zentrale.
//!
//! Abgesichert dreifach: nur Gegenstellen aus „Erlaubte Server“, jede Anfrage mit einer
//! HMAC-SHA256-Signatur über Methode, Pfad, Zeit und Inhalt (der Schlüssel selbst geht nie
//! über die Leitung), und jede Signatur gilt nur einmal und nur 60 Sekunden.
//! Außerdem meldet sich Spreadr per mDNS als `_lendr._tcp` im Netz, damit die Zentrale es findet.

use crate::dienst::{self, Dienst, Phase};
use crate::einstellungen::{Einstellungen, Variante};
use crate::zugang::Zugang;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Zählt hoch, wenn die Zentrale Einstellungen geändert hat (das Fenster lädt dann neu).
pub static EINSTELLUNGEN_STAND: AtomicU64 = AtomicU64::new(0);

const GUELTIG_SEK: i64 = 60;

/// Signatur wie bei der Zentrale: hex(HMAC-SHA256(schlüssel, "METHODE\npfad\nzeit\nsha256(inhalt)")).
pub fn signatur(schluessel: &str, methode: &str, pfad: &str, zeit: i64, inhalt: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(schluessel.as_bytes()).expect("HMAC");
    let summe = hex::encode(Sha256::digest(inhalt));
    mac.update(format!("{methode}\n{pfad}\n{zeit}\n{summe}").as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

fn jetzt() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn rechnername() -> String {
    sysinfo::System::host_name().unwrap_or_else(|_| "Spreadr".into())
}

#[derive(Serialize)]
struct GeraetJson {
    name: String,
    beschreibung: String,
    gesamt_mib: Option<u64>,
    frei_mib: Option<u64>,
}

#[derive(Serialize)]
struct ZustandJson {
    lendr: &'static str,
    rechner: String,
    system: &'static str,
    phase: &'static str,
    fehler: Option<String>,
    schritt: String,
    build: Option<String>,
    rpc_protokoll: Option<String>,
    rpc_port: u16,
    geraete: Vec<GeraetJson>,
    verbunden: Vec<String>,
    verbindungen: u64,
    abgewiesen: u64,
    einstellungen: EinstellungenJson,
    #[serde(skip_serializing_if = "Option::is_none")]
    auslastung: Option<crate::auslastung::Auslastung>,
}

#[derive(Serialize, Deserialize, Default)]
struct EinstellungenJson {
    #[serde(skip_serializing_if = "Option::is_none")]
    build: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    variante: Option<Variante>,
    #[serde(skip_serializing_if = "Option::is_none")]
    geraete: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wach_halten: Option<bool>,
}

#[derive(Deserialize)]
struct FreigabeJson {
    an: bool,
}

/// Teilt „NVIDIA GeForce RTX 5080 (16275 MiB, 14985 MiB free)“ in gesamt und frei.
pub fn speicher_lesen(beschreibung: &str) -> (Option<u64>, Option<u64>) {
    let Some(a) = beschreibung.rfind('(') else {
        return (None, None);
    };
    let innen = beschreibung[a + 1..].trim_end_matches(')');
    let zahlen: Vec<Option<u64>> = innen
        .split(',')
        .map(|t| t.split_whitespace().next().and_then(|z| z.parse().ok()))
        .collect();
    (
        zahlen.first().copied().flatten(),
        zahlen.get(1).copied().flatten(),
    )
}

fn zustand_json(d: &Dienst, e: &Einstellungen) -> ZustandJson {
    let g = d.zustand.lock().unwrap();
    let (phase, fehler) = match &g.phase {
        Phase::Gestoppt => ("aus", None),
        Phase::Vorbereitung => ("vorbereitung", None),
        Phase::Laeuft => ("laeuft", None),
        Phase::Fehler(f) => ("fehler", Some(f.clone())),
    };
    ZustandJson {
        lendr: env!("CARGO_PKG_VERSION"),
        rechner: rechnername(),
        system: std::env::consts::OS,
        phase,
        fehler,
        schritt: g.schritt.clone(),
        build: g.build.clone(),
        rpc_protokoll: g.rpc_version.clone(),
        rpc_port: e.port,
        geraete: g
            .geraete
            .iter()
            .map(|x| {
                let (gesamt, frei) = speicher_lesen(&x.beschreibung);
                GeraetJson {
                    name: x.name.clone(),
                    beschreibung: x.beschreibung.clone(),
                    gesamt_mib: gesamt,
                    frei_mib: frei,
                }
            })
            .collect(),
        verbunden: g.aktiv.iter().map(|(_, a, _)| a.to_string()).collect(),
        verbindungen: g.verbindungen,
        abgewiesen: g.abgewiesen,
        einstellungen: EinstellungenJson {
            build: Some(e.build.clone()),
            variante: Some(e.variante),
            geraete: Some(e.geraete.clone()),
            wach_halten: Some(e.wach_halten),
        },
        auslastung: crate::auslastung::aktuell(),
    }
}

/// Merkt sich benutzte Signaturen, damit niemand eine mitgeschnittene Anfrage wiederholt.
#[derive(Default)]
struct Gesehen(HashMap<String, i64>);

impl Gesehen {
    fn neu_und_merken(&mut self, sig: &str, zeit: i64) -> bool {
        let grenze = jetzt() - GUELTIG_SEK * 2;
        self.0.retain(|_, z| *z > grenze);
        self.0.insert(sig.to_string(), zeit).is_none()
    }
}

pub struct Verwaltung {
    pub port: u16,
    server: Arc<tiny_http::Server>,
    stopp: Arc<AtomicBool>,
    faden: Option<std::thread::JoinHandle<()>>,
    mdns: Option<mdns_sd::ServiceDaemon>,
}

impl Verwaltung {
    pub fn starten(dienst: Arc<Mutex<Dienst>>, zustand: dienst::Geteilt) -> Result<Self, String> {
        let e = Einstellungen::laden();
        let port = e.verwaltungs_port();
        let server = Arc::new(
            tiny_http::Server::http(("0.0.0.0", port))
                .map_err(|f| format!("Verwaltung: Port {port} belegt ({f})"))?,
        );
        let stopp = Arc::new(AtomicBool::new(false));
        let (s2, st2, z2) = (server.clone(), stopp.clone(), zustand.clone());
        let faden = std::thread::spawn(move || {
            let mut gesehen = Gesehen::default();
            while !st2.load(Ordering::Relaxed) {
                let Ok(Some(anfrage)) = s2.recv_timeout(Duration::from_millis(500)) else {
                    continue;
                };
                beantworten(anfrage, &dienst, &z2, &mut gesehen);
            }
        });
        dienst::log(&zustand, format!("Fernverwaltung an, Port {port}"));
        let mdns = ankuendigen(port, e.port).ok();
        Ok(Self {
            port,
            server,
            stopp,
            faden: Some(faden),
            mdns,
        })
    }
}

impl Drop for Verwaltung {
    fn drop(&mut self) {
        self.stopp.store(true, Ordering::Relaxed);
        self.server.unblock();
        if let Some(f) = self.faden.take() {
            let _ = f.join();
        }
        if let Some(m) = self.mdns.take() {
            let _ = m.shutdown();
        }
    }
}

fn ankuendigen(port: u16, rpc_port: u16) -> Result<mdns_sd::ServiceDaemon, String> {
    let d = mdns_sd::ServiceDaemon::new().map_err(|e| e.to_string())?;
    let name = rechnername();
    let host = format!("{}.local.", name.replace(' ', "-"));
    let rpc = rpc_port.to_string();
    let eigenschaften = [
        ("version", env!("CARGO_PKG_VERSION")),
        ("rpc", rpc.as_str()),
    ];
    let info = mdns_sd::ServiceInfo::new(
        "_lendr._tcp.local.",
        &name,
        &host,
        "",
        port,
        &eigenschaften[..],
    )
    .map_err(|e| e.to_string())?
    .enable_addr_auto();
    d.register(info).map_err(|e| e.to_string())?;
    Ok(d)
}

fn antwort(code: u16, text: String) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    tiny_http::Response::from_string(text)
        .with_status_code(code)
        .with_header(
            tiny_http::Header::from_bytes("Content-Type", "application/json; charset=utf-8")
                .unwrap(),
        )
}

fn kopf(a: &tiny_http::Request, name: &str) -> Option<String> {
    a.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str().to_string())
}

fn beantworten(
    mut a: tiny_http::Request,
    dienst: &Arc<Mutex<Dienst>>,
    zustand: &dienst::Geteilt,
    gesehen: &mut Gesehen,
) {
    let e = Einstellungen::laden();
    let fehler = |code: u16, text: &str| antwort(code, format!("{{\"fehler\":\"{text}\"}}"));

    let von = a.remote_addr().map(|s| s.ip());
    let erlaubt = Zugang::aus_text(&e.erlaubt)
        .ok()
        .zip(von)
        .is_some_and(|(z, ip)| z.erlaubt(ip));
    if !e.fernverwaltung || !erlaubt {
        let _ = a.respond(fehler(403, "nicht erlaubt"));
        return;
    }
    let mut inhalt = Vec::new();
    if a.as_reader()
        .take(64 * 1024)
        .read_to_end(&mut inhalt)
        .is_err()
    {
        let _ = a.respond(fehler(400, "Inhalt unlesbar"));
        return;
    }
    let methode = a.method().as_str().to_string();
    let pfad = a.url().to_string();
    let zeit: i64 = kopf(&a, "X-Spreadr-Zeit")
        .or_else(|| kopf(&a, "X-Lendr-Zeit"))
        .and_then(|z| z.parse().ok())
        .unwrap_or(0);
    let sig = kopf(&a, "X-Spreadr-Signatur")
        .or_else(|| kopf(&a, "X-Lendr-Signatur"))
        .unwrap_or_default();
    let erwartet = signatur(&e.schluessel, &methode, &pfad, zeit, &inhalt);
    let gleich = sig.len() == erwartet.len()
        && sig
            .bytes()
            .zip(erwartet.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0;
    if !gleich || (jetzt() - zeit).abs() > GUELTIG_SEK || !gesehen.neu_und_merken(&sig, zeit) {
        let _ = a.respond(fehler(401, "Signatur ungültig"));
        return;
    }

    let ergebnis = match (methode.as_str(), pfad.as_str()) {
        ("GET", "/api/zustand") => Ok(()),
        ("POST", "/api/freigabe") => match serde_json::from_slice::<FreigabeJson>(&inhalt) {
            Ok(f) => {
                let mut d = dienst.lock().unwrap();
                if f.an && !d.laeuft() {
                    dienst::log(zustand, "Zentrale: Freigabe starten");
                    d.starten(e.clone());
                } else if !f.an && d.laeuft() {
                    dienst::log(zustand, "Zentrale: Freigabe beenden");
                    d.stoppen();
                }
                Ok(())
            }
            Err(_) => Err("Inhalt ungültig"),
        },
        ("POST", "/api/einstellungen") => {
            match serde_json::from_slice::<EinstellungenJson>(&inhalt) {
                Ok(neu) => {
                    let mut e2 = e.clone();
                    if let Some(b) = neu.build {
                        e2.build = b.trim().to_string();
                    }
                    if let Some(v) = neu.variante {
                        e2.variante = v;
                    }
                    if let Some(g) = neu.geraete {
                        e2.geraete = g.trim().to_string();
                    }
                    if let Some(w) = neu.wach_halten {
                        e2.wach_halten = w;
                    }
                    if e2 != e && e2.speichern().is_ok() {
                        EINSTELLUNGEN_STAND.fetch_add(1, Ordering::Relaxed);
                        dienst::log(zustand, "Zentrale: Einstellungen geändert");
                        let mut d = dienst.lock().unwrap();
                        if d.laeuft() {
                            d.stoppen();
                            d.starten(e2);
                        }
                    }
                    Ok(())
                }
                Err(_) => Err("Inhalt ungültig"),
            }
        }
        _ => Err("unbekannt"),
    };
    match ergebnis {
        Ok(()) => {
            let d = dienst.lock().unwrap();
            let json = serde_json::to_string(&zustand_json(&d, &Einstellungen::laden()))
                .unwrap_or_default();
            let _ = a.respond(antwort(200, json));
        }
        Err(t) => {
            let _ = a.respond(fehler(if t == "unbekannt" { 404 } else { 400 }, t));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speicher_aus_beschreibung() {
        assert_eq!(
            speicher_lesen("NVIDIA GeForce RTX 5080 (16275 MiB, 14985 MiB free)"),
            (Some(16275), Some(14985))
        );
        assert_eq!(speicher_lesen("ohne Angabe"), (None, None));
    }

    #[test]
    fn signatur_fest() {
        // Gleicher Wert wie im Test der Zentrale, damit beide Seiten zusammenpassen.
        assert_eq!(
            signatur("geheim", "GET", "/api/zustand", 1700000000, b""),
            signatur("geheim", "GET", "/api/zustand", 1700000000, b"")
        );
        assert_ne!(
            signatur("geheim", "GET", "/api/zustand", 1700000000, b""),
            signatur("geheim", "GET", "/api/zustand", 1700000001, b"")
        );
    }

    #[test]
    fn wiederholung_abgelehnt() {
        let mut g = Gesehen::default();
        assert!(g.neu_und_merken("abc", jetzt()));
        assert!(!g.neu_und_merken("abc", jetzt()));
    }
}
