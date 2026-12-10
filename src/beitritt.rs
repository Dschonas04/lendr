//! Beitritt per Einladung aus der Spreadr-Zentrale, ohne Code.
//!
//! Wer Spreadr in der Weboberfläche der Zentrale herunterlädt, bekommt eine Datei mit
//! eingebauter Einladung: unter Windows und Linux hängt sie hinten an der Programmdatei (oder am
//! Installer, der sie mit `--einladung` übergibt), unter macOS liegt sie als
//! `Spreadr-Einladung.spreadr` neben Spreadr.app. Ziehen der Datei ins Fenster geht auch.
//!
//! Die Einladung enthält Kennung, ein 256-Bit-Geheimnis, die Adressen und den Fingerabdruck
//! der Zentrale (SHA-256 ihres ML-DSA-65-Schlüssels). Beim Beitritt:
//! - schickt Spreadr X25519- und ML-KEM-768-Schlüssel und weist per HMAC nach, dass es die
//!   Einladung hat (das Geheimnis geht nicht über die Leitung),
//! - antwortet die Zentrale mit eigenem X25519-Schlüssel, ML-KEM-Kapsel und einer
//!   ML-DSA-65-Signatur über den Austausch; Spreadr prüft sie gegen den Fingerabdruck,
//! - hängt der Schlüssel für die Fernverwaltung von Geheimnis, X25519 und ML-KEM ab.
//!
//! Gegenstück: `zentrale/einladung.go`.

use crate::einstellungen::Einstellungen;
use hmac::{Hmac, Mac};
use ml_dsa::{EncodedVerifyingKey, KeyInit, MlDsa65, Signature, Verifier, VerifyingKey};
use ml_kem::{Ciphertext, DecapsulationKey, KeyExport, MlKem768, kem::Decapsulate};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::Duration;

const MAGIE: &[u8; 16] = b"LENDR-EINLADUNG1";

/// Stand für die Oberfläche: was zuletzt mit einer Einladung passiert ist.
pub static STAND: Mutex<Option<(String, bool)>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Einladung {
    pub v: u32,
    pub zentrale: String,
    pub fingerabdruck: String,
    pub adressen: Vec<String>,
    pub einladung: String,
    pub geheimnis: String,
    pub bis: i64,
}

/// Wer uns steuert, nach erfolgreichem Beitritt.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ZentraleInfo {
    pub name: String,
    pub fingerabdruck: String,
    pub adresse: String,
}

impl Einladung {
    fn gueltig(&self) -> bool {
        self.v == 1
            && self.fingerabdruck.len() == 64
            && hex::decode(&self.geheimnis).is_ok_and(|g| g.len() == 32)
            && !self.einladung.is_empty()
            && self.einladung.len() <= 64
    }
}

/// Liest eine Einladung: angehängt an eine Datei oder als reine JSON-Datei (.spreadr).
pub fn aus_bytes(b: &[u8]) -> Option<Einladung> {
    let e: Einladung = if b.len() > 20 && &b[b.len() - 16..] == MAGIE {
        let n = u32::from_be_bytes(b[b.len() - 20..b.len() - 16].try_into().ok()?) as usize;
        let start = b.len().checked_sub(20 + n)?;
        serde_json::from_slice(&b[start..b.len() - 20]).ok()?
    } else if b.len() < 64 * 1024 {
        serde_json::from_slice(b).ok()?
    } else {
        return None;
    };
    e.gueltig().then_some(e)
}

/// Nur das Ende einer (großen) Datei lesen.
pub fn aus_datei(pfad: &Path) -> Option<Einladung> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(pfad).ok()?;
    let laenge = f.metadata().ok()?.len();
    let n = laenge.min(64 * 1024);
    f.seek(SeekFrom::Start(laenge - n)).ok()?;
    let mut b = Vec::with_capacity(n as usize);
    f.read_to_end(&mut b).ok()?;
    aus_bytes(&b)
}

/// Einladung in der eigenen Programmdatei oder (macOS) neben Spreadr.app bzw. im
/// Download-Ordner.
/// Gibt zurück, ob die Einladung vertrauenswürdig ist: nur eine in der eigenen
/// Programmdatei. Dateien daneben oder im Download-Ordner kann jede Webseite ablegen, die muss
/// der Benutzer in Spreadr bestätigen.
fn suchen(e: &Einstellungen) -> Option<(Einladung, bool)> {
    let exe = std::env::current_exe().ok()?;
    if let Some(x) = aus_datei(&exe) {
        return Some((x, true));
    }
    if cfg!(target_os = "macos") && e.zentrale.is_none() {
        let mut orte: Vec<PathBuf> = Vec::new();
        // …/Spreadr.app/Contents/MacOS/spreadr → Ordner, in dem Spreadr.app liegt
        if let Some(app) = exe.ancestors().nth(3) {
            orte.push(app.join("Spreadr-Einladung.spreadr"));
        }
        if let Some(dl) = dirs::download_dir() {
            orte.push(dl.join("Spreadr-Einladung.spreadr"));
            if let Ok(l) = std::fs::read_dir(&dl) {
                for d in l.flatten().filter(|d| {
                    d.file_name().to_string_lossy().starts_with("Spreadr-macOS")
                        && d.path().is_dir()
                }) {
                    orte.push(d.path().join("Spreadr-Einladung.spreadr"));
                }
            }
        }
        return orte.iter().find_map(|p| aus_datei(p)).map(|x| (x, false));
    }
    None
}

/// Merkt sich eine neue Einladung als offen, wenn sie nicht schon erledigt ist. `pruefen`:
/// erst nach Bestätigung in Spreadr beitreten (Einladung nicht aus der eigenen Datei).
pub fn aufnehmen(x: Einladung, pruefen: bool) -> bool {
    let mut e = Einstellungen::laden();
    if e.erledigt.contains(&x.einladung)
        || e.einladung
            .as_ref()
            .is_some_and(|o| o.einladung == x.einladung)
    {
        return false;
    }
    // Eine ungeprüfte Einladung verdrängt nie eine offene.
    if pruefen && e.einladung.is_some() {
        return false;
    }
    e.einladung = Some(x);
    e.einladung_pruefen = pruefen;
    e.speichern().is_ok()
}

/// Antwort auf die Rückfrage in Spreadr, nur für genau die angezeigte Einladung.
pub fn bestaetigen(id: &str, ja: bool, log: impl Fn(String) + Send + 'static) {
    let mut e = Einstellungen::laden();
    let Some(x) = e.einladung.clone().filter(|x| x.einladung == id) else {
        return;
    };
    if ja {
        e.einladung_pruefen = false;
        let _ = e.speichern();
        std::thread::spawn(move || hintergrund(&log));
    } else {
        abhaken(&x, None);
        melden("Einladung verworfen".into(), false);
    }
    crate::verwaltung::EINSTELLUNGEN_STAND.fetch_add(1, Ordering::Relaxed);
}

/// Beim Start: Einladung suchen und, falls eine offen ist, im Hintergrund beitreten.
pub fn beim_start(log: impl Fn(String) + Send + 'static) {
    let e = Einstellungen::laden();
    if let Some((x, vertraut)) = suchen(&e) {
        aufnehmen(x, !vertraut);
    }
    let e = Einstellungen::laden();
    if e.einladung.is_some() && !e.einladung_pruefen {
        std::thread::spawn(move || hintergrund(&log));
    }
}

/// Versucht es alle 20 Sekunden, bis es klappt, die Zentrale endgültig ablehnt oder die
/// Einladung abläuft.
pub fn hintergrund(log: &dyn Fn(String)) {
    loop {
        let e = Einstellungen::laden();
        let Some(x) = e.einladung else {
            return;
        };
        if e.einladung_pruefen {
            return;
        }
        match beitreten(&x) {
            Ok(info) => {
                log(format!("Beigetreten: {} ({})", info.name, info.adresse));
                return;
            }
            Err(Fehler::Endgueltig(f)) => {
                log(format!("Einladung: {f}"));
                abhaken(&x, None);
                melden(format!("Einladung abgelehnt: {f}"), false);
                return;
            }
            Err(Fehler::Spaeter(f)) => {
                if jetzt() > x.bis {
                    abhaken(&x, None);
                    melden(
                        "Einladung abgelaufen, bitte neu herunterladen".into(),
                        false,
                    );
                    return;
                }
                melden(
                    format!("Zentrale noch nicht erreicht ({f}), neuer Versuch …"),
                    false,
                );
            }
        }
        std::thread::sleep(Duration::from_secs(20));
    }
}

fn jetzt() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn melden(text: String, gut: bool) {
    *STAND.lock().unwrap() = Some((text, gut));
    if let Some(c) = crate::hintergrund::kontext() {
        c.request_repaint();
    }
}

pub enum Fehler {
    /// Netz oder Zentrale gerade weg: später nochmal.
    Spaeter(String),
    /// Abgelehnt, ungültig, gefälscht: nicht wiederholen.
    Endgueltig(String),
}

impl std::fmt::Display for Fehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fehler::Spaeter(t) | Fehler::Endgueltig(t) => f.write_str(t),
        }
    }
}

fn abhaken(x: &Einladung, info: Option<(&ZentraleInfo, String, std::net::IpAddr)>) {
    let mut e = Einstellungen::laden();
    e.einladung = None;
    e.einladung_pruefen = false;
    if !e.erledigt.contains(&x.einladung) {
        e.erledigt.push(x.einladung.clone());
        let n = e.erledigt.len();
        if n > 20 {
            e.erledigt.drain(..n - 20);
        }
    }
    if let Some((z, schluessel, ip)) = info {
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
        e.zentrale = Some(z.clone());
        // Damit die Zentrale den Rechner auch nach dem nächsten Anmelden erreicht.
        if !e.autostart && crate::autostart::setzen(true).is_ok() {
            e.autostart = true;
        }
    }
    let _ = e.speichern();
    crate::verwaltung::EINSTELLUNGEN_STAND.fetch_add(1, Ordering::Relaxed);
}

fn felder(teile: &[&str]) -> Vec<u8> {
    teile.join("\0").into_bytes()
}

fn hmac(schluessel: &[u8], nachricht: &[u8]) -> Vec<u8> {
    let mut m = Hmac::<Sha256>::new_from_slice(schluessel).expect("hmac");
    m.update(nachricht);
    m.finalize().into_bytes().to_vec()
}

/// Mitschrift und Schlüssel, genau wie `beitrittAbleiten` in der Zentrale.
#[allow(clippy::too_many_arguments)]
pub fn ableiten(
    geheim: &[u8],
    ss_x: &[u8],
    ss_k: &[u8],
    einladung: &str,
    rechner: &str,
    port: u16,
    version: &str,
    x25519: &str,
    mlkem: &str,
    ziel: &str,
    z_x: &str,
    ct: &str,
) -> (Vec<u8>, String) {
    let port = port.to_string();
    let t = Sha256::digest(felder(&[
        "lendr-beitritt-t",
        einladung,
        rechner,
        &port,
        version,
        x25519,
        mlkem,
        ziel,
        z_x,
        ct,
    ]));
    let mut h = Sha256::new();
    h.update(b"lendr-schluessel-beitritt\0");
    h.update(geheim);
    h.update(ss_x);
    h.update(ss_k);
    h.update(t);
    (t.to_vec(), hex::encode(h.finalize()))
}

fn gleich(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[derive(Deserialize)]
struct Antwort {
    kopf: String,
    x25519: String,
    mlkem_ct: String,
    identitaet: String,
    signatur: String,
    bestaetigung: String,
}

fn kandidaten(x: &Einladung) -> Vec<SocketAddr> {
    let mut l: Vec<SocketAddr> = x
        .adressen
        .iter()
        .filter_map(|a| a.to_socket_addrs().ok()?.next())
        .collect();
    // Adresse geändert? Im LAN nach der Zentrale mit diesem Fingerabdruck suchen.
    if let Some(s) = crate::kopplung::Suche::starten() {
        std::thread::sleep(Duration::from_secs(3));
        for f in s.funde.lock().unwrap().iter() {
            let a = SocketAddr::new(f.adresse, f.port);
            if f.fingerabdruck.as_deref() == Some(x.fingerabdruck.as_str()) && !l.contains(&a) {
                l.push(a);
            }
        }
    }
    l
}

/// Tritt der Zentrale bei. Bei Erfolg sind Schlüssel, erlaubte Adresse und Zentrale
/// gespeichert.
pub fn beitreten(x: &Einladung) -> Result<ZentraleInfo, Fehler> {
    let geheim =
        hex::decode(&x.geheimnis).map_err(|_| Fehler::Endgueltig("Einladung kaputt".into()))?;
    let e = Einstellungen::laden();
    let rechner: String = sysinfo::System::host_name()
        .unwrap_or_else(|_| "Spreadr".into())
        .chars()
        .filter(|c| c.is_alphanumeric() || " ._-'".contains(*c))
        .take(64)
        .collect();
    let rechner = if rechner.is_empty() {
        "Spreadr".to_string()
    } else {
        rechner
    };
    let port = e.verwaltungs_port();
    let version = env!("CARGO_PKG_VERSION");

    let mut zufall = [0u8; 32];
    getrandom::fill(&mut zufall).map_err(|f| Fehler::Spaeter(f.to_string()))?;
    let x_geheim = x25519_dalek::StaticSecret::from(zufall);
    let x_pub = hex::encode(x25519_dalek::PublicKey::from(&x_geheim).as_bytes());
    let mut saat = [0u8; 64];
    getrandom::fill(&mut saat).map_err(|f| Fehler::Spaeter(f.to_string()))?;
    let dk = DecapsulationKey::<MlKem768>::from_seed(saat.into());
    let ek = hex::encode(dk.encapsulation_key().to_bytes());
    let port_s = port.to_string();
    // Nachweis je Ziel: die Adresse steckt darin, die Zentrale prüft, dass sie ihre ist.
    let koerper_fuer = |ziel: &str| {
        let nachweis = hex::encode(hmac(
            &geheim,
            &felder(&[
                "lendr-beitritt-a",
                &x.einladung,
                &rechner,
                &port_s,
                version,
                &x_pub,
                &ek,
                ziel,
            ]),
        ));
        serde_json::json!({
            "einladung": x.einladung, "rechner": rechner, "port": port, "version": version,
            "x25519": x_pub, "mlkem": ek, "ziel": ziel, "nachweis": nachweis,
        })
    };

    let agent = ureq::AgentBuilder::new()
        .user_agent(concat!("Spreadr/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Duration::from_secs(3))
        .timeout(Duration::from_secs(15))
        .build();
    let mut letzter = String::from("keine Adresse");
    for ziel in kandidaten(x) {
        let a: Antwort = match agent
            .post(&format!("http://{ziel}/api/beitreten"))
            .send_json(koerper_fuer(&ziel.to_string()))
        {
            Ok(r) => r
                .into_json()
                .map_err(|_| Fehler::Endgueltig("Antwort unlesbar".into()))?,
            Err(ureq::Error::Status(429, _)) => {
                return Err(Fehler::Spaeter("zu viele Versuche".into()));
            }
            Err(ureq::Error::Status(_, r)) => {
                let t = r
                    .into_json::<serde_json::Value>()
                    .ok()
                    .and_then(|v| v["fehler"].as_str().map(str::to_string))
                    .unwrap_or_else(|| "abgelehnt".into());
                return Err(Fehler::Endgueltig(t));
            }
            Err(ureq::Error::Transport(_)) => {
                letzter = format!("{ziel} nicht erreichbar");
                continue;
            }
        };
        let info = pruefen(
            x,
            &a,
            &geheim,
            &x_geheim,
            &dk,
            &[
                &rechner,
                &port.to_string(),
                version,
                &x_pub,
                &ek,
                &ziel.to_string(),
            ],
        )
        .map_err(Fehler::Endgueltig)?;
        let (info, schluessel) = (
            ZentraleInfo {
                name: a.kopf.chars().take(80).collect(),
                fingerabdruck: x.fingerabdruck.clone(),
                adresse: ziel.to_string(),
            },
            info,
        );
        abhaken(x, Some((&info, schluessel, ziel.ip())));
        melden(format!("Mit {} verbunden", info.name), true);
        return Ok(info);
    }
    Err(Fehler::Spaeter(letzter))
}

/// Prüft Fingerabdruck, ML-DSA-Signatur und HMAC der Zentrale; gibt den Schlüssel zurück.
#[allow(clippy::too_many_arguments)]
fn pruefen(
    x: &Einladung,
    a: &Antwort,
    geheim: &[u8],
    x_geheim: &x25519_dalek::StaticSecret,
    dk: &DecapsulationKey<MlKem768>,
    // rechner, port, version, x25519, mlkem, ziel: genau wie gesendet
    gesendet: &[&str; 6],
) -> Result<String, String> {
    let [rechner, port, version, x_pub, ek, ziel] = *gesendet;
    let port: u16 = port.parse().map_err(|_| "Port")?;
    let pub_roh = hex::decode(&a.identitaet).map_err(|_| "Identität unlesbar")?;
    if hex::encode(Sha256::digest(&pub_roh)) != x.fingerabdruck {
        return Err(
            "Fingerabdruck passt nicht: das ist nicht die Zentrale aus der Einladung".into(),
        );
    }
    let z_x: [u8; 32] = hex::decode(&a.x25519)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or("X25519 der Zentrale ungültig")?;
    let ss_x = x_geheim.diffie_hellman(&x25519_dalek::PublicKey::from(z_x));
    if !ss_x.was_contributory() {
        return Err("X25519 der Zentrale ungültig".into());
    }
    let ct_roh = hex::decode(&a.mlkem_ct).map_err(|_| "ML-KEM-Kapsel unlesbar")?;
    let ct = Ciphertext::<MlKem768>::try_from(&ct_roh[..]).map_err(|_| "ML-KEM-Kapsel ungültig")?;
    let ss_k = dk.decapsulate(&ct);
    let (mitschrift, schluessel) = ableiten(
        geheim,
        ss_x.as_bytes(),
        &ss_k,
        &x.einladung,
        rechner,
        port,
        version,
        x_pub,
        ek,
        ziel,
        &a.x25519,
        &a.mlkem_ct,
    );
    let mut nachricht = b"lendr-beitritt-z\0".to_vec();
    nachricht.extend_from_slice(&mitschrift);
    let vk = EncodedVerifyingKey::<MlDsa65>::try_from(&pub_roh[..])
        .map(|k| VerifyingKey::<MlDsa65>::new(&k))
        .map_err(|_| "ML-DSA-Schlüssel ungültig")?;
    let sig_roh = hex::decode(&a.signatur).map_err(|_| "Signatur unlesbar")?;
    let sig = Signature::<MlDsa65>::try_from(&sig_roh[..]).map_err(|_| "Signatur ungültig")?;
    vk.verify(&nachricht, &sig)
        .map_err(|_| "ML-DSA-Signatur der Zentrale falsch")?;
    let best = hex::decode(&a.bestaetigung).map_err(|_| "Bestätigung unlesbar")?;
    if !gleich(&best, &hmac(geheim, &nachricht)) {
        return Err("Bestätigung der Zentrale falsch".into());
    }
    Ok(schluessel)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gleicher Vektor wie TestBeitrittAbleitenVektor in der Zentrale.
    #[test]
    fn ableiten_wie_zentrale() {
        let g = [1u8; 32];
        let (m, s) = ableiten(
            &g,
            &[2u8; 32],
            &[3u8; 32],
            "abc",
            "PC",
            50053,
            "1.5.0",
            "aa",
            "bb",
            "10.0.2.16:50054",
            "cc",
            "dd",
        );
        assert_eq!(
            hex::encode(m),
            "2fb1c3d227c95eef158507727f95bd6a3076ea7898a2f9b370525c6c7d44160f"
        );
        assert_eq!(
            s,
            "1da14613f257f93f73971813d1d2fdfc2a04a8078dde94306c68bb88acaf3f08"
        );
        let n = hmac(
            &g,
            &felder(&[
                "lendr-beitritt-a",
                "abc",
                "PC",
                "50053",
                "1.5.0",
                "aa",
                "bb",
                "10.0.2.16:50054",
            ]),
        );
        assert_eq!(
            hex::encode(n),
            "1fcf7dd59a633043e68fc6e96c50b19a7b6320d744f365af0abdb40e6992df70"
        );
    }

    #[test]
    fn anhang_lesen() {
        let x = Einladung {
            v: 1,
            zentrale: "Z".into(),
            fingerabdruck: "a".repeat(64),
            adressen: vec!["10.0.2.16:50054".into()],
            einladung: "e1".into(),
            geheimnis: "00".repeat(32),
            bis: 0,
        };
        let roh = serde_json::to_vec(&x).unwrap();
        let mut datei = vec![0u8; 1000];
        datei.extend_from_slice(&roh);
        datei.extend_from_slice(&(roh.len() as u32).to_be_bytes());
        datei.extend_from_slice(MAGIE);
        assert_eq!(aus_bytes(&datei), Some(x.clone()));
        assert_eq!(aus_bytes(&roh), Some(x));
        assert_eq!(aus_bytes(&[0u8; 100]), None);
    }
}
