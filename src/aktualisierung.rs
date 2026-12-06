//! Schaut einmal beim Start, ob es auf GitHub eine neuere Spreadr-Version gibt.

use serde::Deserialize;
use std::sync::{Arc, Mutex};

const NEUESTE: &str = "https://api.github.com/repos/Dschonas04/spreadr/releases/latest";

#[derive(Clone, Debug)]
pub struct Neuer {
    pub version: String,
    pub adresse: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
}

fn zahlen(v: &str) -> Vec<u64> {
    v.trim_start_matches('v')
        .split(['.', '-'])
        .map_while(|t| t.parse().ok())
        .collect()
}

/// Ist `kandidat` neuer als `aktuell`? (1.2.10 > 1.2.9)
pub fn neuer_als(kandidat: &str, aktuell: &str) -> bool {
    zahlen(kandidat) > zahlen(aktuell)
}

pub fn pruefen(ziel: Arc<Mutex<Option<Neuer>>>) {
    std::thread::spawn(move || {
        let agent = ureq::AgentBuilder::new()
            .user_agent(concat!("Spreadr/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(15))
            .build();
        let Ok(antwort) = agent.get(NEUESTE).call() else {
            return;
        };
        let Ok(r) = antwort.into_json::<Release>() else {
            return;
        };
        if neuer_als(&r.tag_name, env!("CARGO_PKG_VERSION")) {
            *ziel.lock().unwrap() = Some(Neuer {
                version: r.tag_name.trim_start_matches('v').to_string(),
                adresse: r.html_url,
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versionen_vergleichen() {
        assert!(neuer_als("v1.0.10", "1.0.9"));
        assert!(neuer_als("v2.0.0", "1.9.9"));
        assert!(!neuer_als("v1.0.1", "1.0.1"));
        assert!(!neuer_als("v1.0.0", "1.0.1"));
    }
}
