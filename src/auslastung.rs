//! Auslastung des Rechners: Arbeitsspeicher, Prozessor und Grafikkarten.
//!
//! Ein Hintergrundfaden misst alle zwei Sekunden. NVIDIA-Karten liest `nvidia-smi`, auf dem
//! Mac kommen Belegung und Last der GPU aus `ioreg` (gemeinsamer Speicher, ohne Root).

use serde::Serialize;
use std::sync::{Mutex, Once};
use std::time::Duration;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Grafik {
    pub name: String,
    pub belegt_mib: u64,
    pub gesamt_mib: u64,
    /// Rechenlast in Prozent, wenn bekannt.
    pub last: Option<u8>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Auslastung {
    pub ram_belegt_mib: u64,
    pub ram_gesamt_mib: u64,
    pub cpu: f32,
    pub grafik: Vec<Grafik>,
}

static STAND: Mutex<Option<Auslastung>> = Mutex::new(None);
static START: Once = Once::new();

/// Letzte Messung; startet beim ersten Aufruf die Messung im Hintergrund.
pub fn aktuell() -> Option<Auslastung> {
    START.call_once(|| {
        std::thread::spawn(messen);
    });
    STAND.lock().unwrap().clone()
}

fn messen() {
    let Ok(mut s) = sysinfo::System::new() else {
        return;
    };
    loop {
        s.refresh_memory();
        s.refresh_cpu_usage();
        let a = Auslastung {
            ram_belegt_mib: s.used_memory() / 1_048_576,
            ram_gesamt_mib: s.total_memory() / 1_048_576,
            cpu: s.global_cpu_usage(),
            grafik: grafik(s.total_memory() / 1_048_576),
        };
        *STAND.lock().unwrap() = Some(a);
        std::thread::sleep(Duration::from_secs(2));
    }
}

#[cfg(target_os = "macos")]
fn grafik(ram_mib: u64) -> Vec<Grafik> {
    let Ok(aus) = std::process::Command::new("/usr/sbin/ioreg")
        .args(["-r", "-d", "1", "-c", "IOAccelerator"])
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&aus.stdout);
    let wert = |schluessel: &str| -> Option<u64> {
        let a = text.find(&format!("\"{schluessel}\"="))? + schluessel.len() + 3;
        text[a..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse()
            .ok()
    };
    let Some(belegt) = wert("Alloc system memory").or_else(|| wert("In use system memory")) else {
        return Vec::new();
    };
    // Metal darf etwa drei Viertel des gemeinsamen Speichers nutzen.
    vec![Grafik {
        name: "Apple GPU".into(),
        belegt_mib: belegt / 1_048_576,
        gesamt_mib: ram_mib * 3 / 4,
        last: wert("Device Utilization %").map(|p| p.min(100) as u8),
    }]
}

#[cfg(not(target_os = "macos"))]
fn grafik(_ram_mib: u64) -> Vec<Grafik> {
    let mut c = std::process::Command::new("nvidia-smi");
    c.args([
        "--query-gpu=name,memory.used,memory.total,utilization.gpu",
        "--format=csv,noheader,nounits",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let Ok(aus) = c.output() else {
        return Vec::new();
    };
    nvidia_lesen(&String::from_utf8_lossy(&aus.stdout))
}

/// „NVIDIA GeForce RTX 5080, 9263, 16303, 72“ je Zeile.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn nvidia_lesen(text: &str) -> Vec<Grafik> {
    text.lines()
        .filter_map(|z| {
            let t: Vec<&str> = z.split(',').map(str::trim).collect();
            let [name, belegt, gesamt, last] = t[..] else {
                return None;
            };
            Some(Grafik {
                name: name.trim_start_matches("NVIDIA ").to_string(),
                belegt_mib: belegt.parse().ok()?,
                gesamt_mib: gesamt.parse().ok()?,
                last: last.parse().ok(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn nvidia() {
        let g = super::nvidia_lesen("NVIDIA GeForce RTX 5080, 9263, 16303, 72\nkaputt\n");
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].name, "GeForce RTX 5080");
        assert_eq!(
            (g[0].belegt_mib, g[0].gesamt_mib, g[0].last),
            (9263, 16303, Some(72))
        );
    }
}
