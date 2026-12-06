//! Gespeicherte Einstellungen in `<Konfigurationsordner>/Spreadr/einstellungen.json`.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Welche llama.cpp-Fassung heruntergeladen wird.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Variante {
    /// Automatisch wählen (NVIDIA → CUDA, sonst Vulkan bzw. Metal auf dem Mac).
    Automatisch,
    Cuda13,
    Cuda12,
    Vulkan,
    Cpu,
    Metal,
}

impl Variante {
    pub fn alle() -> &'static [Variante] {
        if cfg!(target_os = "macos") {
            &[Variante::Automatisch, Variante::Metal]
        } else {
            &[
                Variante::Automatisch,
                Variante::Cuda13,
                Variante::Cuda12,
                Variante::Vulkan,
                Variante::Cpu,
            ]
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Variante::Automatisch => "Automatisch",
            Variante::Cuda13 => "NVIDIA CUDA 13",
            Variante::Cuda12 => "NVIDIA CUDA 12 (ältere Treiber)",
            Variante::Vulkan => "Vulkan (AMD, Intel, NVIDIA)",
            Variante::Cpu => "Nur Prozessor",
            Variante::Metal => "Apple Metal",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Einstellungen {
    /// Port, auf dem Spreadr im Netz lauscht.
    pub port: u16,
    /// Erlaubte Gegenstellen: IP-Adressen oder Netze (z. B. `10.0.2.16, 192.168.1.0/24`).
    /// Pflicht: ohne Eintrag gibt Spreadr nichts frei.
    pub erlaubt: String,
    /// Feste llama.cpp-Build-Nummer wie `b13019`, leer heißt neueste.
    pub build: String,
    pub variante: Variante,
    /// Optional nur bestimmte Geräte freigeben, z. B. `CUDA0`.
    pub geraete: String,
    /// Rechner wach halten, solange die Freigabe läuft.
    pub wach_halten: bool,
    /// Spreadr beim Anmelden starten.
    pub autostart: bool,
    /// Freigabe beim Öffnen sofort starten.
    pub sofort_freigeben: bool,
    /// Windows: als Agent schon beim Hochfahren starten, ohne Anmeldung.
    pub beim_hochfahren: bool,
    /// Steuerung durch die Spreadr-Zentrale erlauben (Port = `port + 1`).
    pub fernverwaltung: bool,
    /// Geheimer Schlüssel für die Zentrale, wird nie übertragen, nur zum Signieren benutzt.
    pub schluessel: String,
    /// Offene Einladung einer Zentrale (aus dem Download), bis der Beitritt klappt.
    pub einladung: Option<crate::beitritt::Einladung>,
    /// Die offene Einladung erst nach Bestätigung im Fenster benutzen.
    pub einladung_pruefen: bool,
    /// Schon benutzte Einladungen, damit eine angehängte nicht immer wieder greift.
    pub erledigt: Vec<String>,
    /// Die Zentrale, der dieser Rechner per Einladung beigetreten ist.
    pub zentrale: Option<crate::beitritt::ZentraleInfo>,
}

impl Default for Einstellungen {
    fn default() -> Self {
        Self {
            port: 50052,
            erlaubt: String::new(),
            build: String::new(),
            variante: Variante::Automatisch,
            geraete: String::new(),
            wach_halten: true,
            autostart: false,
            sofort_freigeben: false,
            beim_hochfahren: false,
            fernverwaltung: false,
            schluessel: String::new(),
            einladung: None,
            einladung_pruefen: false,
            erledigt: Vec::new(),
            zentrale: None,
        }
    }
}

/// Spreadr hieß bis 1.5 Lendr: Einstellungen, Kopplung und Downloads vom alten Ordner
/// übernehmen (einmal, solange es den neuen noch nicht gibt).
pub fn von_lendr_umziehen() {
    for basis in [dirs::config_dir(), dirs::data_local_dir()]
        .into_iter()
        .flatten()
    {
        let (alt, neu) = (basis.join("Lendr"), basis.join("Spreadr"));
        if alt.is_dir() && !neu.exists() && std::fs::rename(&alt, &neu).is_err() {
            // Ordner noch in Benutzung: wenigstens die Einstellungen.
            let _ = std::fs::create_dir_all(&neu);
            let _ = std::fs::copy(
                alt.join("einstellungen.json"),
                neu.join("einstellungen.json"),
            );
        }
    }
}

/// Ordner für Einstellungen.
pub fn konfig_ordner() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Spreadr")
}

/// Ordner für heruntergeladene llama.cpp-Fassungen und das Protokoll.
pub fn daten_ordner() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Spreadr")
}

fn datei() -> PathBuf {
    konfig_ordner().join("einstellungen.json")
}

impl Einstellungen {
    pub fn laden() -> Self {
        let mut e: Self = std::fs::read(datei())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if e.schluessel.len() < 32 {
            e.schluessel = neuer_schluessel();
            let _ = e.speichern();
        }
        e
    }

    pub fn verwaltungs_port(&self) -> u16 {
        self.port.wrapping_add(1)
    }

    pub fn speichern(&self) -> std::io::Result<()> {
        use std::io::Write;
        std::fs::create_dir_all(konfig_ordner())?;
        let tmp = datei().with_extension("json.tmp");
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        // Enthält den Schlüssel der Fernverwaltung: nur für den Benutzer lesbar.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        o.open(&tmp)?.write_all(&serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, datei())
    }
}

/// Build-Nummer wie `b13019`, leer heißt neueste. Mehr nicht, sie landet in einer Adresse.
pub fn build_gueltig(b: &str) -> bool {
    b.is_empty()
        || (b.len() <= 8
            && b.starts_with('b')
            && b[1..].bytes().all(|c| c.is_ascii_digit())
            && b.len() > 1)
}

/// Geräteliste wie `CUDA0,CUDA1`.
pub fn geraete_gueltig(g: &str) -> bool {
    g.len() <= 200
        && g.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b',' || c == b' ' || c == b'_')
}

/// 32 zufällige Bytes als Hex.
pub fn neuer_schluessel() -> String {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("Zufall");
    hex::encode(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_pruefen() {
        assert!(build_gueltig(""));
        assert!(build_gueltig("b13019"));
        assert!(!build_gueltig("b"));
        assert!(!build_gueltig("../x"));
        assert!(!build_gueltig("b1/../../x"));
        assert!(geraete_gueltig("CUDA0, CUDA1"));
        assert!(!geraete_gueltig("CUDA0 -x"));
    }

    #[test]
    fn fehlende_felder_bekommen_vorgaben() {
        let e: Einstellungen = serde_json::from_str(r#"{"port":1234}"#).unwrap();
        assert_eq!(e.port, 1234);
        assert!(e.wach_halten);
        assert_eq!(e.variante, Variante::Automatisch);
    }
}
