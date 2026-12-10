//! Alles, was Spreadr im Hintergrund weiterlaufen lässt: nur eine Instanz, Fenster verstecken
//! und wieder zeigen, Symbol im Infobereich (Windows) bzw. in der Menüleiste (macOS).

use crate::dienst::Dienst;
use eframe::egui;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// Lokaler Port, über den eine zweite Instanz die erste bittet, ihr Fenster zu zeigen.
const INSTANZ_PORT: u16 = 47853;
const BITTE: &[u8] = b"lendr-zeigen\n";
/// Antwort des Agenten ohne Fenster: er beendet sich und überlässt dem Fenster alles.
const WEICHE: &[u8] = b"lendr-weiche\n";
/// Vorher fragt der Agent nach einem Nachweis: HMAC mit dem Schlüssel aus den Einstellungen
/// (nur der Benutzer kann sie lesen), damit nicht jedes lokale Programm ihn beenden kann.
const FRAGE: &str = "lendr-weiche?";
/// Prüft, ob am Instanz-Port wirklich ein Spreadr lauscht.
const DA: &[u8] = b"lendr-da?\n";
const JA: &[u8] = b"lendr-ja\n";

fn zeile(s: &mut TcpStream) -> Option<String> {
    let mut l = Vec::new();
    let mut b = [0u8; 1];
    while l.len() < 200 {
        match s.read(&mut b) {
            Ok(1) if b[0] == b'\n' => return String::from_utf8(l).ok(),
            Ok(1) => l.push(b[0]),
            _ => return None,
        }
    }
    None
}

fn nachweis(nonce: &str) -> String {
    use hmac::{Hmac, KeyInit, Mac};
    let e = crate::einstellungen::Einstellungen::laden();
    let mut m = Hmac::<sha2::Sha256>::new_from_slice(e.schluessel.as_bytes()).expect("hmac");
    m.update(b"lendr-weiche\0");
    m.update(nonce.as_bytes());
    hex::encode(m.finalize().into_bytes())
}

static KONTEXT: OnceLock<egui::Context> = OnceLock::new();
#[cfg(windows)]
static FENSTER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Läuft schon ein Spreadr, wird dessen Fenster gezeigt und `None` zurückgegeben.
pub fn einzige_instanz() -> Option<TcpListener> {
    if let Ok(mut s) = TcpStream::connect_timeout(
        &(Ipv4Addr::LOCALHOST, INSTANZ_PORT).into(),
        Duration::from_millis(500),
    ) {
        let _ = s.write_all(BITTE);
        let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
        // Ein Fenster antwortet nicht, ein Agent fragt nach dem Nachweis.
        let nonce = zeile(&mut s).and_then(|z| z.strip_prefix(FRAGE).map(str::to_string))?;
        let _ = s.write_all(format!("{}\n", nachweis(&nonce)).as_bytes());
        let mut p = [0u8; 16];
        let weicht = matches!(s.read(&mut p), Ok(n) if &p[..n] == WEICHE);
        if !weicht {
            return None;
        }
        // Der Agent beendet sich; sobald der Port frei ist, ist er weg (samt RPC-Dienst).
        for _ in 0..60 {
            if let Ok(l) = TcpListener::bind((Ipv4Addr::LOCALHOST, INSTANZ_PORT)) {
                return Some(l);
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    // Belegt ein fremdes Programm den Port, trotzdem starten.
    Some(
        TcpListener::bind((Ipv4Addr::LOCALHOST, INSTANZ_PORT))
            .unwrap_or_else(|_| TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("lokaler Port")),
    )
}

/// Für den Agenten ohne Fenster: den Instanz-Port belegen, solange noch ein Fenster läuft
/// (etwa beim Abmelden) warten. `None`, wenn nach zwei Minuten immer noch eins läuft.
/// Ist der Port von einem fremden Programm belegt, läuft der Agent trotzdem (ohne Übergabe).
pub fn agent_platz() -> Option<Option<TcpListener>> {
    for _ in 0..60 {
        if let Ok(l) = TcpListener::bind((Ipv4Addr::LOCALHOST, INSTANZ_PORT)) {
            return Some(Some(l));
        }
        let spreadr = TcpStream::connect_timeout(
            &(Ipv4Addr::LOCALHOST, INSTANZ_PORT).into(),
            Duration::from_millis(300),
        )
        .ok()
        .is_some_and(|mut s| {
            let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
            let _ = s.write_all(DA);
            let mut p = [0u8; 16];
            matches!(s.read(&mut p), Ok(n) if &p[..n] == JA)
        });
        if !spreadr {
            return Some(None);
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    None
}

/// Agent: öffnet jemand das Fenster, Platz machen und beenden.
pub fn agent_weichen(l: TcpListener, beenden: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut s = s;
            let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
            let mut puffer = [0u8; 16];
            let Ok(n) = s.read(&mut puffer) else { continue };
            if &puffer[..n] == DA {
                let _ = s.write_all(JA);
                continue;
            }
            if &puffer[..n] != BITTE {
                continue;
            }
            let mut z = [0u8; 16];
            if getrandom::fill(&mut z).is_err() {
                continue;
            }
            let nonce = hex::encode(z);
            let _ = s.write_all(format!("{FRAGE}{nonce}\n").as_bytes());
            let erwartet = nachweis(&nonce);
            let stimmt = zeile(&mut s).is_some_and(|a| {
                a.len() == erwartet.len()
                    && a.bytes()
                        .zip(erwartet.bytes())
                        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
                        == 0
            });
            if stimmt {
                let _ = s.write_all(WEICHE);
                drop(s);
                beenden();
            }
        }
    });
}

/// Nimmt Bitten weiterer Instanzen an.
pub fn instanz_lauschen(l: TcpListener) {
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut s = s;
            let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
            let mut puffer = [0u8; 16];
            match s.read(&mut puffer) {
                Ok(n) if &puffer[..n] == BITTE => zeigen(),
                Ok(n) if &puffer[..n] == DA => {
                    let _ = s.write_all(JA);
                }
                _ => {}
            }
        }
    });
}

pub fn einrichten(cc: &eframe::CreationContext<'_>) {
    let _ = KONTEXT.set(cc.egui_ctx.clone());
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = cc.window_handle()
            && let RawWindowHandle::Win32(w) = h.as_raw()
        {
            FENSTER.store(w.hwnd.get(), std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// Der egui-Kontext, wenn das Fenster schon steht.
pub fn kontext() -> Option<egui::Context> {
    KONTEXT.get().cloned()
}

/// Holt das Fenster nach vorn. Darf aus jedem Faden gerufen werden.
pub fn zeigen() {
    // Ein verstecktes Fenster bekommt unter Windows keine Zeichenaufrufe mehr, egui würde den
    // Befehl also nie ausführen. Deshalb direkt über die Windows-Schnittstelle.
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let h = FENSTER.load(std::sync::atomic::Ordering::Relaxed)
            as windows_sys::Win32::Foundation::HWND;
        if !h.is_null() {
            ShowWindow(h, SW_SHOW);
            ShowWindow(h, SW_RESTORE);
            SetForegroundWindow(h);
        }
    }
    if let Some(ctx) = KONTEXT.get() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }
}

/// Fenster weg, Spreadr läuft weiter.
pub fn verstecken(ctx: &egui::Context) {
    if cfg!(windows) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    } else {
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
    }
}

/// Gibt es ein Symbol im Infobereich bzw. in der Menüleiste?
pub const MIT_SYMBOL: bool = cfg!(any(windows, target_os = "macos"));

#[cfg(any(windows, target_os = "macos"))]
pub struct Symbol {
    _symbol: tray_icon::TrayIcon,
    freigabe: tray_icon::menu::CheckMenuItem,
    zuletzt: Option<bool>,
}

#[cfg(not(any(windows, target_os = "macos")))]
pub struct Symbol;

#[cfg(any(windows, target_os = "macos"))]
impl Symbol {
    pub fn neu(dienst: Arc<Mutex<Dienst>>) -> Option<Self> {
        use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
        use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

        let oeffnen = MenuItem::new("Spreadr öffnen", true, None);
        let freigabe = CheckMenuItem::new("Grafikkarte freigegeben", true, false, None);
        let beenden = MenuItem::new("Spreadr beenden", true, None);
        let menue = Menu::new();
        menue
            .append_items(&[
                &oeffnen,
                &PredefinedMenuItem::separator(),
                &freigabe,
                &PredefinedMenuItem::separator(),
                &beenden,
            ])
            .ok()?;

        // macOS: einfarbiges Vorlagenbild, das sich hellem und dunklem Menübalken anpasst.
        let (w, h, px) = if cfg!(target_os = "macos") {
            crate::bild_rgba(crate::SYMBOL_PNG, 44)?
        } else {
            crate::bild_rgba(crate::LOGO_PNG, 32)?
        };
        let icon = tray_icon::Icon::from_rgba(px, w, h).ok()?;
        let bau = TrayIconBuilder::new()
            .with_menu(Box::new(menue))
            .with_tooltip("Spreadr");
        // macOS: Vorlage, damit das Symbol der hellen und dunklen Menüleiste folgt.
        #[cfg(target_os = "macos")]
        let bau = bau.with_icon_templated(icon);
        #[cfg(not(target_os = "macos"))]
        let bau = bau.with_icon(icon);
        let symbol = bau
            .with_menu_on_left_click(cfg!(target_os = "macos"))
            .build()
            .ok()?;

        let (id_oeffnen, id_freigabe, id_beenden) = (
            oeffnen.id().clone(),
            freigabe.id().clone(),
            beenden.id().clone(),
        );
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if e.id == id_oeffnen {
                zeigen();
            } else if e.id == id_freigabe {
                let mut d = dienst.lock().unwrap();
                if d.laeuft() {
                    d.stoppen();
                } else {
                    d.starten(crate::einstellungen::Einstellungen::laden());
                }
                if let Some(ctx) = KONTEXT.get() {
                    ctx.request_repaint();
                }
            } else if e.id == id_beenden {
                dienst.lock().unwrap().stoppen();
                std::process::exit(0);
            }
        })));
        TrayIconEvent::set_event_handler(Some(|e: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                zeigen();
            }
        }));
        Some(Self {
            _symbol: symbol,
            freigabe,
            zuletzt: None,
        })
    }

    /// Haken im Menü an den echten Zustand angleichen.
    pub fn abgleichen(&mut self, laeuft: bool) {
        if self.zuletzt != Some(laeuft) {
            self.freigabe.set_checked(laeuft);
            self.zuletzt = Some(laeuft);
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
impl Symbol {
    pub fn neu(_dienst: Arc<Mutex<Dienst>>) -> Option<Self> {
        None
    }
    pub fn abgleichen(&mut self, _laeuft: bool) {}
}
