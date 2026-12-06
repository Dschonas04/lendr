//! Sucht die passende llama.cpp-Fassung auf GitHub, lädt sie herunter und packt sie aus.

use crate::einstellungen::{Variante, daten_ordner};
use serde::Deserialize;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const RELEASES: &str = "https://api.github.com/repos/ggml-org/llama.cpp/releases";

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize, Clone)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
}

/// Fertig ausgepackte Fassung.
#[derive(Debug, Clone)]
pub struct Installation {
    pub build: String,
    pub programm: PathBuf,
}

/// Rückmeldung während des Herunterladens.
pub trait Fortschritt {
    fn meldung(&self, text: String);
    fn anteil(&self, geladen: u64, gesamt: u64);
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(concat!("Spreadr/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(std::time::Duration::from_secs(15))
        .build()
}

/// Wählt bei „Automatisch“ die Fassung für diesen Rechner.
pub fn variante_aufloesen(v: Variante) -> Variante {
    if v != Variante::Automatisch {
        return v;
    }
    if cfg!(target_os = "macos") {
        return Variante::Metal;
    }
    match cuda_version() {
        Some(c) if c >= 13.0 => Variante::Cuda13,
        Some(c) if c >= 12.4 => Variante::Cuda12,
        _ => Variante::Vulkan,
    }
}

/// Höchste CUDA-Version, die der installierte NVIDIA-Treiber kann (aus `nvidia-smi`).
pub fn cuda_version() -> Option<f32> {
    let mut cmd = std::process::Command::new("nvidia-smi");
    crate::dienst::ohne_fenster(&mut cmd);
    let out = cmd.output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    // Ältere Treiber schreiben „CUDA Version:“, neuere „CUDA UMD Version:“.
    let marke = ["CUDA UMD Version:", "CUDA Version:"]
        .into_iter()
        .find(|m| text.contains(m))?;
    let pos = text.find(marke)? + marke.len();
    text[pos..]
        .split_whitespace()
        .next()?
        .trim_end_matches('|')
        .parse()
        .ok()
}

fn arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x64"
    }
}

/// Erkennt das Hauptpaket einer Fassung am Namen.
fn passt(name: &str, v: Variante) -> bool {
    let a = arch();
    if cfg!(target_os = "windows") {
        let ende = format!("-{a}.zip");
        name.starts_with("llama-")
            && name.ends_with(&ende)
            && match v {
                Variante::Cuda13 => name.contains("-bin-win-cuda-13."),
                Variante::Cuda12 => name.contains("-bin-win-cuda-12."),
                Variante::Vulkan => name.contains("-bin-win-vulkan-"),
                _ => name.contains("-bin-win-cpu-"),
            }
    } else if cfg!(target_os = "macos") {
        name.starts_with("llama-") && name.ends_with(&format!("-bin-macos-{a}.tar.gz"))
    } else {
        let ende = format!("-{a}.tar.gz");
        name.starts_with("llama-")
            && name.ends_with(&ende)
            && match v {
                Variante::Cuda13 => name.contains("-bin-ubuntu-cuda-13."),
                Variante::Cuda12 => name.contains("-bin-ubuntu-cuda-12."),
                Variante::Vulkan => name.contains("-bin-ubuntu-vulkan-"),
                _ => name.ends_with(&format!("-bin-ubuntu-{a}.tar.gz")),
            }
    }
}

/// Die CUDA-Laufzeit liegt bei NVIDIA-Fassungen in einem eigenen Paket gleicher CUDA-Version.
fn laufzeit_name(haupt: &str) -> Option<String> {
    let pos = haupt.find("-cuda-")?;
    let rest = &haupt[pos + 6..];
    let version = rest.split('-').next()?;
    let sys = if haupt.contains("-win-") {
        "win"
    } else {
        "ubuntu"
    };
    Some(format!("-bin-{sys}-cuda-{version}-{}", arch()))
}

fn pakete_waehlen(r: &Release, v: Variante) -> Option<Vec<Asset>> {
    let haupt = r.assets.iter().find(|a| passt(&a.name, v))?.clone();
    let mut liste = vec![haupt.clone()];
    if matches!(v, Variante::Cuda12 | Variante::Cuda13) {
        let teil = laufzeit_name(&haupt.name)?;
        let lz = r
            .assets
            .iter()
            .find(|a| a.name.starts_with("cudart-") && a.name.contains(&teil))?;
        liste.push(lz.clone());
    }
    Some(liste)
}

fn release_suchen(build: &str, v: Variante) -> Result<(Release, Vec<Asset>), String> {
    let agent = agent();
    if !build.is_empty() {
        let r: Release = agent
            .get(&format!("{RELEASES}/tags/{build}"))
            .call()
            .map_err(|e| format!("Build {build} nicht gefunden: {e}"))?
            .into_json()
            .map_err(|e| e.to_string())?;
        let p = pakete_waehlen(&r, v)
            .ok_or_else(|| format!("Build {build} hat kein Paket für {}", v.name()))?;
        return Ok((r, p));
    }
    let liste: Vec<Release> = agent
        .get(&format!("{RELEASES}?per_page=20"))
        .call()
        .map_err(|e| format!("GitHub nicht erreichbar: {e}"))?
        .into_json()
        .map_err(|e| e.to_string())?;
    liste
        .into_iter()
        .filter(|r| r.tag_name.starts_with('b'))
        .find_map(|r| pakete_waehlen(&r, v).map(|p| (r, p)))
        .ok_or_else(|| format!("Keine aktuelle Fassung für {} gefunden", v.name()))
}

fn ordner_name(build: &str, v: Variante) -> String {
    format!("{build}-{v:?}").to_lowercase()
}

fn llama_ordner() -> PathBuf {
    daten_ordner().join("llama")
}

/// Sucht das RPC-Programm in einem ausgepackten Ordner.
pub fn programm_finden(ordner: &Path) -> Option<PathBuf> {
    let namen: &[&str] = if cfg!(windows) {
        &["ggml-rpc-server.exe", "rpc-server.exe"]
    } else {
        &["ggml-rpc-server", "rpc-server"]
    };
    let mut stapel = vec![ordner.to_path_buf()];
    while let Some(d) = stapel.pop() {
        for e in std::fs::read_dir(&d).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stapel.push(p);
            } else if let Some(n) = p.file_name().and_then(|n| n.to_str())
                && namen.contains(&n)
            {
                return Some(p);
            }
        }
    }
    None
}

/// Bereits vorhandene Installation ohne Netz (für den Start ohne Internet).
pub fn vorhandene(build: &str, v: Variante) -> Option<Installation> {
    let basis = llama_ordner();
    let mut kandidaten: Vec<PathBuf> = std::fs::read_dir(&basis)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("fertig").exists())
        .collect();
    let endung = format!("-{v:?}").to_lowercase();
    kandidaten.retain(|p| {
        let n = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        n.ends_with(&endung) && (build.is_empty() || n.starts_with(&format!("{build}-")))
    });
    kandidaten.sort();
    let ordner = kandidaten.pop()?;
    let name = ordner.file_name()?.to_str()?.to_string();
    Some(Installation {
        build: name.trim_end_matches(&endung).to_string(),
        programm: programm_finden(&ordner)?,
    })
}

/// Sorgt dafür, dass die gewünschte Fassung ausgepackt bereitliegt.
pub fn bereitstellen(
    build: &str,
    v: Variante,
    f: &dyn Fortschritt,
) -> Result<Installation, String> {
    if !crate::einstellungen::build_gueltig(build) {
        return Err(format!("Build „{build}“ ungültig, erwartet etwa b13019"));
    }
    f.meldung("Suche llama.cpp-Fassung auf GitHub".into());
    let (release, pakete) = match release_suchen(build, v) {
        Ok(x) => x,
        Err(e) => {
            if let Some(i) = vorhandene(build, v) {
                f.meldung(format!("{e}; nutze vorhandene Fassung {}", i.build));
                return Ok(i);
            }
            return Err(e);
        }
    };
    let ziel = llama_ordner().join(ordner_name(&release.tag_name, v));
    if ziel.join("fertig").exists()
        && let Some(p) = programm_finden(&ziel)
    {
        return Ok(Installation {
            build: release.tag_name,
            programm: p,
        });
    }
    let _ = std::fs::remove_dir_all(&ziel);
    std::fs::create_dir_all(&ziel).map_err(|e| e.to_string())?;
    let gesamt: u64 = pakete.iter().map(|a| a.size).sum();
    let mut bisher = 0u64;
    for a in &pakete {
        if !a
            .browser_download_url
            .starts_with("https://github.com/ggml-org/llama.cpp/releases/download/")
            || a.name.contains(['/', '\\'])
            || a.name.starts_with('.')
        {
            return Err(format!("Unerwartetes Paket {}", a.name));
        }
        f.meldung(format!("Lade {} ({} MB)", a.name, a.size / 1_048_576));
        let datei = ziel.join(&a.name);
        laden(&a.browser_download_url, &datei, |n| {
            f.anteil(bisher + n, gesamt)
        })?;
        bisher += a.size;
        f.meldung(format!("Packe {} aus", a.name));
        auspacken(&datei, &ziel)?;
        let _ = std::fs::remove_file(&datei);
    }
    let programm = programm_finden(&ziel).ok_or("Im Paket fehlt ggml-rpc-server")?;
    std::fs::write(ziel.join("fertig"), &release.tag_name).map_err(|e| e.to_string())?;
    aufraeumen(&ziel);
    Ok(Installation {
        build: release.tag_name,
        programm,
    })
}

/// Löscht ältere Fassungen, damit nicht mehrere Gigabyte liegen bleiben.
fn aufraeumen(behalten: &Path) {
    if let Ok(liste) = std::fs::read_dir(llama_ordner()) {
        for e in liste.flatten() {
            if e.path() != behalten {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

fn laden(url: &str, ziel: &Path, mut melde: impl FnMut(u64)) -> Result<(), String> {
    let antwort = agent()
        .get(url)
        .call()
        .map_err(|e| format!("Download fehlgeschlagen: {e}"))?;
    let mut leser = antwort.into_reader();
    let mut datei = std::fs::File::create(ziel).map_err(|e| e.to_string())?;
    let mut puffer = vec![0u8; 1 << 20];
    let mut summe = 0u64;
    loop {
        let n = leser
            .read(&mut puffer)
            .map_err(|e| format!("Download abgebrochen: {e}"))?;
        if n == 0 {
            break;
        }
        datei.write_all(&puffer[..n]).map_err(|e| e.to_string())?;
        summe += n as u64;
        melde(summe);
    }
    datei.sync_all().map_err(|e| e.to_string())
}

fn auspacken(datei: &Path, ziel: &Path) -> Result<(), String> {
    let name = datei.to_string_lossy();
    let f = std::fs::File::open(datei).map_err(|e| e.to_string())?;
    if name.ends_with(".zip") {
        let mut z = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
        z.extract(ziel).map_err(|e| e.to_string())
    } else {
        let gz = flate2::read::GzDecoder::new(f);
        let mut t = tar::Archive::new(gz);
        t.set_preserve_permissions(true);
        t.unpack(ziel).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(namen: &[&str]) -> Release {
        Release {
            tag_name: "b13019".into(),
            assets: namen
                .iter()
                .map(|n| Asset {
                    name: n.to_string(),
                    browser_download_url: String::new(),
                    size: 1,
                })
                .collect(),
        }
    }

    #[test]
    fn laufzeit_passt_zur_cuda_version() {
        assert_eq!(
            laufzeit_name("llama-b1-bin-win-cuda-13.5-x64.zip").unwrap(),
            format!("-bin-win-cuda-13.5-{}", arch())
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_pakete() {
        let r = rel(&[
            "llama-b13019-bin-ubuntu-x64.tar.gz",
            "llama-b13019-bin-ubuntu-vulkan-x64.tar.gz",
            "llama-b13019-bin-ubuntu-cuda-13.5-x64.tar.gz",
            "cudart-llama-b13019-bin-ubuntu-cuda-13.5-x64.tar.gz",
        ]);
        let v = pakete_waehlen(&r, Variante::Vulkan).unwrap();
        assert_eq!(v[0].name, "llama-b13019-bin-ubuntu-vulkan-x64.tar.gz");
        let c = pakete_waehlen(&r, Variante::Cuda13).unwrap();
        assert_eq!(c.len(), 2);
        assert!(c[1].name.starts_with("cudart-"));
        let p = pakete_waehlen(&r, Variante::Cpu).unwrap();
        assert_eq!(p[0].name, "llama-b13019-bin-ubuntu-x64.tar.gz");
        assert!(pakete_waehlen(&r, Variante::Cuda12).is_none());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_pakete() {
        let r = rel(&[
            "llama-b13019-bin-win-cuda-13.5-x64.zip",
            "cudart-llama-bin-win-cuda-13.5-x64.zip",
            "llama-b13019-bin-win-vulkan-x64.zip",
        ]);
        assert_eq!(pakete_waehlen(&r, Variante::Cuda13).unwrap().len(), 2);
        assert_eq!(pakete_waehlen(&r, Variante::Vulkan).unwrap().len(), 1);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_pakete() {
        let r = rel(&[
            "llama-b13019-bin-macos-arm64.tar.gz",
            "llama-b13019-bin-macos-x64.tar.gz",
        ]);
        let p = pakete_waehlen(&r, Variante::Metal).unwrap();
        assert_eq!(p.len(), 1);
        assert!(p[0].name.ends_with(&format!("-{}.tar.gz", arch())));
    }
}
