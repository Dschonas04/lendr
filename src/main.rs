#![cfg_attr(windows, windows_subsystem = "windows")]
//! Spreadr leiht die Grafikkarte dieses Rechners an einen llama.cpp-Server im Netz.
//!
//! Aufruf:
//!   spreadr                  Fenster öffnen
//!   spreadr --hintergrund    ohne Fenster im Infobereich starten und freigeben (Autostart)
//!   spreadr --ohne-fenster   nur freigeben, Ausgabe auf der Konsole (z. B. per SSH)
//!   spreadr --agent          wie --ohne-fenster, aber räumt das Feld, sobald das Fenster
//!                          geöffnet wird (Start beim Hochfahren über die Aufgabenplanung)
//!   spreadr --hochfahren an|aus <benutzer>   Aufgabe dafür einrichten (als Administrator)
//!   spreadr --koppeln <adr>  mit einer Spreadr-Zentrale koppeln (Code dort bestätigen)
//!   spreadr --einladung <datei>  Einladung aus einem Zentrale-Download übernehmen und beitreten
//!   spreadr --bild x.png     Fenster als Bild speichern und beenden (Prüfung)

mod aktualisierung;
mod auslastung;
mod autostart;
mod beitritt;
mod dienst;
mod einstellungen;
mod hintergrund;
mod kopplung;
mod llama;
mod oberflaeche;
mod verwaltung;
mod wach;
mod zugang;

use std::sync::Arc;

pub const LOGO_PNG: &[u8] = include_bytes!("../assets/spreadr.png");
/// Nur das Symbol, weiß auf durchsichtig (Menüleiste unter macOS).
#[allow(dead_code)]
pub const SYMBOL_PNG: &[u8] = include_bytes!("../assets/spreadr-symbol.png");

/// Bild als RGBA-Pixel in der gewünschten Größe.
pub fn bild_rgba(png: &[u8], groesse: u32) -> Option<(u32, u32, Vec<u8>)> {
    let bild = image::load_from_memory(png).ok()?.to_rgba8();
    let klein = image::imageops::resize(
        &bild,
        groesse,
        groesse,
        image::imageops::FilterType::Lanczos3,
    );
    Some((groesse, groesse, klein.into_raw()))
}

pub fn logo_rgba(groesse: u32) -> Option<(u32, u32, Vec<u8>)> {
    bild_rgba(LOGO_PNG, groesse)
}

/// Unter Windows alle Kindprozesse an Spreadr binden: endet Spreadr (auch durch Absturz oder
/// Abmeldung), beendet Windows den RPC-Dienst mit.
#[cfg(windows)]
fn kinder_binden() {
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        AssignProcessToJobObject(job, GetCurrentProcess());
    }
}

#[cfg(windows)]
fn konsole_anhaengen() {
    use windows_sys::Win32::System::Console::*;
    // Per SSH oder Umleitung gibt es schon eine Ausgabe; nur aus einem Konsolenfenster anhängen.
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        if h.is_null() || h == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn ohne_fenster(agent: bool) {
    #[cfg(windows)]
    konsole_anhaengen();
    let platz = if agent {
        match hintergrund::agent_platz() {
            Some(l) => l,
            // Es läuft ein Fenster: das gibt schon frei.
            None => return,
        }
    } else {
        None
    };
    let e = einstellungen::Einstellungen::laden();
    let d = dienst::Dienst::neu();
    d.zustand.lock().unwrap().ausgabe_konsole = true;
    let zustand = d.zustand.clone();
    let d = Arc::new(std::sync::Mutex::new(d));
    // Als Agent immer lauschen: nach einem Beitritt gilt die Fernverwaltung sofort (die
    // Einstellungen liest sie bei jeder Anfrage neu, vorher lehnt sie alles ab).
    let _verwaltung = if e.fernverwaltung || agent {
        verwaltung::Verwaltung::starten(d.clone(), zustand.clone())
            .map_err(|f| dienst::log(&zustand, f))
            .ok()
    } else {
        None
    };
    dienst::log(
        &zustand,
        format!(
            "Spreadr {} ohne Fenster, Port {}",
            env!("CARGO_PKG_VERSION"),
            e.port
        ),
    );
    for a in dienst::eigene_adressen() {
        dienst::log(&zustand, format!("Auf dem Server: --rpc {a}:{}", e.port));
    }
    let z2 = zustand.clone();
    beitritt::beim_start(move |t| dienst::log(&z2, t));
    let fern = agent || e.fernverwaltung || e.einladung.is_some();
    if let Some(l) = platz {
        let d2 = d.clone();
        hintergrund::agent_weichen(l, move || {
            d2.lock().unwrap().stoppen();
            std::process::exit(0);
        });
    }
    d.lock().unwrap().starten(e);
    // Mit Fernverwaltung weiterlaufen, auch wenn die Zentrale die Freigabe beendet.
    while fern || d.lock().unwrap().laeuft() {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    if let dienst::Phase::Fehler(f) = &zustand.lock().unwrap().phase {
        eprintln!("Fehler: {f}");
        std::process::exit(1);
    }
}

fn main() {
    #[cfg(windows)]
    kinder_binden();

    let args: Vec<String> = std::env::args().collect();
    #[cfg(unix)]
    if let Some(i) = args.iter().position(|a| a == "--waechter") {
        if let Some(pid) = args.get(i + 1).and_then(|p| p.parse().ok()) {
            dienst::waechter(pid);
        }
        return;
    }
    einstellungen::von_lendr_umziehen();
    if autostart::alte_entfernen() && einstellungen::Einstellungen::laden().autostart {
        let _ = autostart::setzen(true);
    }
    if args.iter().any(|a| a == "--ohne-fenster") {
        ohne_fenster(false);
        return;
    }
    if args.iter().any(|a| a == autostart::AGENT) {
        ohne_fenster(true);
        return;
    }
    #[cfg(any(windows, target_os = "linux"))]
    if let Some(i) = args.iter().position(|a| a == "--hochfahren") {
        #[cfg(windows)]
        konsole_anhaengen();
        let an = args.get(i + 1).map(String::as_str) == Some("an");
        let benutzer = args
            .get(i + 2)
            .cloned()
            .or_else(|| autostart::eigener_benutzer().ok())
            .unwrap_or_default();
        match autostart::hochfahren_einrichten(an, &benutzer) {
            Ok(()) => println!(
                "Start beim Hochfahren {}",
                if an { "eingerichtet" } else { "entfernt" }
            ),
            Err(e) => {
                eprintln!("Aufgabenplanung: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--koppeln") {
        #[cfg(windows)]
        konsole_anhaengen();
        let ziel = match kopplung::adresse_lesen(args.get(i + 1).map(String::as_str).unwrap_or(""))
        {
            Ok(z) => z,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        };
        let melden = |s: kopplung::Stand| match s {
            kopplung::Stand::Verbinde(z) => println!("Verbinde mit {z} …"),
            kopplung::Stand::Code { kopf, code } => {
                println!("{kopf}: Code {code}.");
                println!(
                    "Stimmt er mit der Zentrale (Rechner) überein? Dort bestätigen und hier j + Enter."
                );
            }
            kopplung::Stand::Fertig { kopf, adresse } => {
                println!("Gekoppelt mit {kopf} ({adresse}).")
            }
            kopplung::Stand::Fehler(e) => eprintln!("{e}"),
        };
        let antwort: Arc<std::sync::Mutex<Option<bool>>> = Arc::default();
        let a2 = antwort.clone();
        std::thread::spawn(move || {
            let mut zeile = String::new();
            let _ = std::io::stdin().read_line(&mut zeile);
            *a2.lock().unwrap() = Some(matches!(zeile.trim(), "j" | "J" | "ja" | "y"));
        });
        let frage = || *antwort.lock().unwrap();
        if let Err(e) = kopplung::koppeln(ziel, &melden, &frage) {
            eprintln!("Kopplung: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(i) = args.iter().position(|a| a == "--einladung") {
        #[cfg(windows)]
        konsole_anhaengen();
        let pfad = std::path::PathBuf::from(args.get(i + 1).cloned().unwrap_or_default());
        let Some(x) = beitritt::aus_datei(&pfad) else {
            eprintln!("Keine Einladung in {}", pfad.display());
            std::process::exit(2);
        };
        // Ausdrücklich übergeben (der Installer reicht seine eigene Datei weiter): vertraut.
        beitritt::aufnehmen(x.clone(), false);
        match beitritt::beitreten(&x) {
            Ok(z) => println!("Beigetreten: {} ({})", z.name, z.adresse),
            // Bleibt offen und wird beim nächsten Start wieder versucht.
            Err(beitritt::Fehler::Spaeter(f)) => println!("Später nochmal: {f}"),
            Err(beitritt::Fehler::Endgueltig(f)) => {
                eprintln!("Einladung: {f}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--version") {
        println!("Spreadr {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let bild = args
        .iter()
        .position(|a| a == "--bild")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);

    let seite = args
        .iter()
        .position(|a| a == "--seite")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_default();
    // Nur eine Instanz: ein zweiter Start holt das vorhandene Fenster nach vorn.
    // Linux ohne Bildschirm (Server, SSH): gleich als Agent laufen.
    #[cfg(target_os = "linux")]
    if bild.is_none()
        && std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
    {
        ohne_fenster(true);
        return;
    }
    let instanz = if bild.is_none() {
        match hintergrund::einzige_instanz() {
            Some(l) => Some(l),
            None => return,
        }
    } else {
        None
    };

    // Autostart unter Windows: gleich ins Symbol im Infobereich, ohne Fenster.
    let versteckt = autostart::ist_hintergrund_start() && cfg!(windows);
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Spreadr")
        .with_app_id("io.github.dschonas04.spreadr")
        .with_inner_size([860.0, 620.0])
        .with_min_inner_size([640.0, 460.0])
        .with_visible(!versteckt);
    if let Some((w, h, rgba)) = logo_rgba(256) {
        viewport = viewport.with_icon(Arc::new(eframe::egui::IconData {
            rgba,
            width: w,
            height: h,
        }));
    }
    let optionen = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Spreadr",
        optionen,
        Box::new(move |cc| {
            hintergrund::einrichten(cc);
            if let Some(l) = instanz {
                hintergrund::instanz_lauschen(l);
            }
            Ok(Box::new(oberflaeche::App::neu(cc, bild, &seite)))
        }),
    );
}
