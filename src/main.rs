#![cfg_attr(windows, windows_subsystem = "windows")]
//! Lendr leiht die Grafikkarte dieses Rechners an einen llama.cpp-Server im Netz.
//!
//! Aufruf:
//!   lendr                  Fenster öffnen
//!   lendr --hintergrund    minimiert starten und sofort freigeben (Autostart)
//!   lendr --ohne-fenster   nur freigeben, Ausgabe auf der Konsole (z. B. per SSH)
//!   lendr --bild x.png     Fenster als Bild speichern und beenden (Prüfung)

mod autostart;
mod dienst;
mod einstellungen;
mod llama;
mod oberflaeche;
mod wach;
mod zugang;

use std::sync::Arc;

const LOGO_PNG: &[u8] = include_bytes!("../assets/lendr.png");

/// Logo als RGBA-Pixel in der gewünschten Größe.
pub fn logo_rgba(groesse: u32) -> Option<(u32, u32, Vec<u8>)> {
    let bild = image::load_from_memory(LOGO_PNG).ok()?.to_rgba8();
    let klein = image::imageops::resize(
        &bild,
        groesse,
        groesse,
        image::imageops::FilterType::Lanczos3,
    );
    Some((groesse, groesse, klein.into_raw()))
}

/// Unter Windows alle Kindprozesse an Lendr binden: endet Lendr (auch durch Absturz oder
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

fn ohne_fenster() {
    #[cfg(windows)]
    konsole_anhaengen();
    let e = einstellungen::Einstellungen::laden();
    let mut d = dienst::Dienst::neu();
    d.zustand.lock().unwrap().ausgabe_konsole = true;
    dienst::log(
        &d.zustand,
        format!(
            "Lendr {} ohne Fenster, Port {}",
            env!("CARGO_PKG_VERSION"),
            e.port
        ),
    );
    for a in dienst::eigene_adressen() {
        dienst::log(&d.zustand, format!("Auf dem Server: --rpc {a}:{}", e.port));
    }
    d.starten(e);
    while d.laeuft() {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    if let dienst::Phase::Fehler(f) = &d.zustand.lock().unwrap().phase {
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
    if args.iter().any(|a| a == "--ohne-fenster") {
        ohne_fenster();
        return;
    }
    if args.iter().any(|a| a == "--version") {
        println!("Lendr {}", env!("CARGO_PKG_VERSION"));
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
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title("Lendr")
        .with_inner_size([860.0, 620.0])
        .with_min_inner_size([640.0, 460.0]);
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
        "Lendr",
        optionen,
        Box::new(move |cc| Ok(Box::new(oberflaeche::App::neu(cc, bild, &seite)))),
    );
}
