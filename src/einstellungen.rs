//! Gespeicherte Einstellungen in `<Konfigurationsordner>/Lendr/einstellungen.json`.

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
    /// Port, auf dem Lendr im Netz lauscht.
    pub port: u16,
    /// Erlaubte Gegenstellen: IP-Adressen oder Netze (z. B. `10.0.2.16, 192.168.1.0/24`).
    /// Pflicht: ohne Eintrag gibt Lendr nichts frei.
    pub erlaubt: String,
    /// Feste llama.cpp-Build-Nummer wie `b13019`, leer heißt neueste.
    pub build: String,
    pub variante: Variante,
    /// Optional nur bestimmte Geräte freigeben, z. B. `CUDA0`.
    pub geraete: String,
    /// Rechner wach halten, solange die Freigabe läuft.
    pub wach_halten: bool,
    /// Lendr beim Anmelden starten.
    pub autostart: bool,
    /// Freigabe beim Öffnen sofort starten.
    pub sofort_freigeben: bool,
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
        }
    }
}

/// Ordner für Einstellungen.
pub fn konfig_ordner() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Lendr")
}

/// Ordner für heruntergeladene llama.cpp-Fassungen und das Protokoll.
pub fn daten_ordner() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Lendr")
}

fn datei() -> PathBuf {
    konfig_ordner().join("einstellungen.json")
}

impl Einstellungen {
    pub fn laden() -> Self {
        std::fs::read(datei())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn speichern(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(konfig_ordner())?;
        let tmp = datei().with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, datei())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fehlende_felder_bekommen_vorgaben() {
        let e: Einstellungen = serde_json::from_str(r#"{"port":1234}"#).unwrap();
        assert_eq!(e.port, 1234);
        assert!(e.wach_halten);
        assert_eq!(e.variante, Variante::Automatisch);
    }
}
