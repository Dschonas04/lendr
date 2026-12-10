//! Fenster im Nexora-Stil: Seitenleiste links, Inhalt rechts, hell oder dunkel nach System.

use crate::aktualisierung::{self, Neuer};
use crate::autostart;
use crate::dienst::{self, Dienst, Geteilt, Phase};
use crate::einstellungen::{Einstellungen, Variante};
use crate::hintergrund::{self, Symbol};
use crate::kopplung;
use crate::verwaltung::{self, Verwaltung};
use crate::zugang::Zugang;
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(PartialEq, Clone, Copy)]
enum Seite {
    Freigabe,
    Server,
    Einstellungen,
    Protokoll,
}

struct Farben {
    bg: Color32,
    flaeche: Color32,
    seitenleiste: Color32,
    text: Color32,
    muted: Color32,
    rand: Color32,
    hover: Color32,
    akzent: Color32,
    gut: Color32,
    warn: Color32,
    schlecht: Color32,
    auf_akzent: Color32,
}

const HELL: Farben = Farben {
    bg: Color32::from_rgb(0xf7, 0xf7, 0xf6),
    flaeche: Color32::WHITE,
    seitenleiste: Color32::from_rgb(0xef, 0xef, 0xed),
    text: Color32::from_rgb(0x37, 0x35, 0x2f),
    muted: Color32::from_rgb(0x86, 0x84, 0x7f),
    rand: Color32::from_rgb(0xe2, 0xe2, 0xdf),
    hover: Color32::from_rgb(0xe7, 0xe7, 0xe4),
    akzent: Color32::from_rgb(0x25, 0x25, 0x23),
    gut: Color32::from_rgb(0x25, 0x25, 0x23),
    warn: Color32::from_rgb(0x6b, 0x69, 0x64),
    schlecht: Color32::from_rgb(0x25, 0x25, 0x23),
    auf_akzent: Color32::WHITE,
};

const DUNKEL: Farben = Farben {
    bg: Color32::from_rgb(0x1f, 0x1f, 0x1e),
    flaeche: Color32::from_rgb(0x2a, 0x2a, 0x28),
    seitenleiste: Color32::from_rgb(0x19, 0x19, 0x18),
    text: Color32::from_rgb(0xe6, 0xe5, 0xe2),
    muted: Color32::from_rgb(0x9a, 0x98, 0x92),
    rand: Color32::from_rgb(0x3a, 0x3a, 0x37),
    hover: Color32::from_rgb(0x33, 0x33, 0x30),
    akzent: Color32::from_rgb(0xec, 0xeb, 0xe8),
    gut: Color32::from_rgb(0xec, 0xeb, 0xe8),
    warn: Color32::from_rgb(0xb4, 0xb2, 0xac),
    schlecht: Color32::from_rgb(0xec, 0xeb, 0xe8),
    auf_akzent: Color32::from_rgb(0x1f, 0x1f, 0x1e),
};

pub struct App {
    dienst: Arc<Mutex<Dienst>>,
    zustand: Geteilt,
    symbol: Option<Symbol>,
    neuer: Arc<Mutex<Option<Neuer>>>,
    einst: Einstellungen,
    entwurf: Einstellungen,
    seite: Seite,
    meldung: Option<(String, bool)>,
    adressen: Vec<String>,
    bild: Option<std::path::PathBuf>,
    bild_angefordert: bool,
    logo: Option<egui::TextureHandle>,
    minimieren: bool,
    verwaltung: Option<Verwaltung>,
    einst_stand: u64,
    schluessel_zeigen: bool,
    suche: Option<kopplung::Suche>,
    kopplung: Arc<Mutex<Option<kopplung::Stand>>>,
    kopplung_lokal: Arc<Mutex<Option<bool>>>,
    server_eingabe: String,
}

impl App {
    pub fn neu(
        cc: &eframe::CreationContext<'_>,
        bild: Option<std::path::PathBuf>,
        seite: &str,
    ) -> Self {
        cc.egui_ctx
            .options_mut(|o| o.theme_preference = egui::ThemePreference::System);
        let einst = Einstellungen::laden();
        let mut dienst = Dienst::neu();
        if bild.is_none() && (einst.sofort_freigeben || autostart::ist_hintergrund_start()) {
            dienst.starten(einst.clone());
        }
        let zustand = dienst.zustand.clone();
        if bild.is_none() {
            let z = zustand.clone();
            crate::beitritt::beim_start(move |t| dienst::log(&z, t));
        }
        let dienst = Arc::new(Mutex::new(dienst));
        let symbol = if bild.is_none() {
            Symbol::neu(dienst.clone())
        } else {
            None
        };
        let neuer = Arc::new(Mutex::new(None));
        if bild.is_none() {
            aktualisierung::pruefen(neuer.clone());
        }
        let logo = crate::logo_rgba(64).map(|(w, h, px)| {
            cc.egui_ctx.load_texture(
                "logo",
                egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px),
                egui::TextureOptions::LINEAR,
            )
        });
        let mut app = Self {
            dienst,
            zustand,
            symbol,
            neuer,
            entwurf: einst.clone(),
            einst,
            seite: match seite {
                "einstellungen" => Seite::Einstellungen,
                "protokoll" => Seite::Protokoll,
                "server" => Seite::Server,
                _ => Seite::Freigabe,
            },
            meldung: None,
            adressen: dienst::eigene_adressen(),
            bild,
            bild_angefordert: false,
            logo,
            // Windows startet dann schon unsichtbar, macOS legt das Fenster ins Dock.
            minimieren: autostart::ist_hintergrund_start() && !cfg!(windows),
            verwaltung: None,
            einst_stand: 0,
            schluessel_zeigen: false,
            suche: None,
            kopplung: Arc::default(),
            kopplung_lokal: Arc::default(),
            server_eingabe: String::new(),
        };
        if app.bild.is_none() {
            app.verwaltung_abgleichen();
        }
        app
    }

    /// Fernverwaltung passend zu den Einstellungen starten oder beenden.
    fn verwaltung_abgleichen(&mut self) {
        // Läuft sie schon auf dem richtigen Port, bleibt sie (sie liest die Einstellungen bei
        // jeder Anfrage neu). Neu starten nur bei Portwechsel: den alten Port gibt das System
        // nicht sofort frei, darum ein paar Versuche.
        let port = self.einst.verwaltungs_port();
        if self.einst.fernverwaltung && self.verwaltung.as_ref().is_some_and(|v| v.port == port) {
            return;
        }
        self.verwaltung = None;
        if !self.einst.fernverwaltung {
            return;
        }
        for versuch in 0..10 {
            match Verwaltung::starten(self.dienst.clone(), self.zustand.clone()) {
                Ok(v) => {
                    self.verwaltung = Some(v);
                    return;
                }
                Err(e) if versuch == 9 => dienst::log(&self.zustand, e),
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(300)),
            }
        }
    }

    fn farben(ctx: &egui::Context) -> &'static Farben {
        if ctx.style().visuals.dark_mode {
            &DUNKEL
        } else {
            &HELL
        }
    }

    fn stil(ctx: &egui::Context) {
        let f = Self::farben(ctx);
        let mut s = (*ctx.style()).clone();
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        // Feste Bildlaufleiste mit eigenem Platz, damit sie nicht über Zahlen am rechten Rand liegt.
        s.spacing.scroll = egui::style::ScrollStyle::solid();
        s.spacing.scroll.bar_width = 6.0;
        s.spacing.scroll.bar_inner_margin = 6.0;
        let v = &mut s.visuals;
        v.panel_fill = f.bg;
        v.window_fill = f.flaeche;
        v.extreme_bg_color = f.flaeche;
        v.faint_bg_color = f.bg;
        v.override_text_color = Some(f.text);
        v.selection.bg_fill = f.akzent;
        v.hyperlink_color = f.akzent;
        for w in [&mut v.widgets.inactive, &mut v.widgets.noninteractive] {
            w.bg_stroke = Stroke::new(1.0_f32, f.rand);
            w.corner_radius = CornerRadius::same(4);
        }
        v.widgets.inactive.weak_bg_fill = f.flaeche;
        v.widgets.inactive.bg_fill = f.flaeche;
        v.widgets.hovered.weak_bg_fill = f.hover;
        v.widgets.hovered.bg_fill = f.hover;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, f.rand);
        v.widgets.hovered.corner_radius = CornerRadius::same(4);
        v.widgets.active.corner_radius = CornerRadius::same(4);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, f.rand);
        ctx.set_style(s);
    }

    /// Abschnitt ohne Kasten: kleine Überschrift, Inhalt auf derselben Fläche, feine Linie darunter.
    fn karte(ui: &mut egui::Ui, titel: &str, inhalt: impl FnOnce(&mut egui::Ui)) {
        let f = Self::farben(ui.ctx());
        ui.add_space(6.0);
        ui.label(
            RichText::new(titel.to_uppercase())
                .color(f.muted)
                .size(11.0)
                .strong()
                .extra_letter_spacing(0.6),
        );
        ui.add_space(6.0);
        ui.scope(|ui| {
            ui.set_width(ui.available_width());
            inhalt(ui);
        });
        ui.add_space(14.0);
        let breite = ui.available_width();
        let (r, _) = ui.allocate_exact_size(Vec2::new(breite, 1.0), egui::Sense::hover());
        ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, f.rand));
        ui.add_space(10.0);
    }

    fn seitenleiste(&mut self, ctx: &egui::Context) {
        let f = Self::farben(ctx);
        egui::SidePanel::left("seitenleiste")
            .exact_width(200.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(f.seitenleiste).inner_margin(12))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(t) = &self.logo {
                        ui.add(egui::Image::new(t).fit_to_exact_size(Vec2::splat(26.0)));
                    }
                    ui.label(RichText::new("Spreadr").strong().size(17.0));
                });
                ui.add_space(14.0);
                for (s, name) in [
                    (Seite::Freigabe, "Freigabe"),
                    (Seite::Server, "Server"),
                    (Seite::Einstellungen, "Einstellungen"),
                    (Seite::Protokoll, "Protokoll"),
                ] {
                    let aktiv = self.seite == s;
                    let knopf = egui::Button::new(RichText::new(name).size(14.0))
                        .fill(if aktiv { f.hover } else { Color32::TRANSPARENT })
                        .stroke(Stroke::NONE)
                        .min_size(Vec2::new(ui.available_width(), 30.0));
                    if ui.add(knopf).clicked() {
                        self.seite = s;
                    }
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.label(
                        RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                            .color(f.muted)
                            .size(12.0),
                    );
                });
            });
    }

    fn seite_freigabe(&mut self, ui: &mut egui::Ui) {
        let f = Self::farben(ui.ctx());
        let (phase, schritt, fortschritt, geraete, build, rpc, aktiv, anz, abgew) = {
            let g = self.zustand.lock().unwrap();
            (
                g.phase.clone(),
                g.schritt.clone(),
                g.fortschritt,
                g.geraete.clone(),
                g.build.clone(),
                g.rpc_version.clone(),
                g.aktiv.clone(),
                g.verbindungen,
                g.abgewiesen,
            )
        };
        let laeuft = self.dienst.lock().unwrap().laeuft();

        let neuer = self.neuer.lock().unwrap().clone();
        if let Some(n) = neuer {
            egui::Frame::new()
                .fill(f.akzent.gamma_multiply(0.10))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(format!("Spreadr {} ist erschienen.", n.version));
                        if ui.link("Herunterladen").clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(&n.adresse));
                        }
                    });
                });
            ui.add_space(12.0);
        }

        Self::karte(ui, "Freigabe", |ui| {
            let (text, farbe) = match &phase {
                Phase::Gestoppt => ("Aus".to_string(), f.muted),
                Phase::Vorbereitung => ("Wird vorbereitet".to_string(), f.warn),
                Phase::Laeuft if !aktiv.is_empty() => ("Verbunden".to_string(), f.gut),
                Phase::Laeuft => ("Bereit, wartet auf Server".to_string(), f.gut),
                Phase::Fehler(e) => (format!("Fehler: {e}"), f.schlecht),
            };
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 5.0, farbe);
                ui.label(RichText::new(text).color(farbe).size(15.0));
            });
            if phase == Phase::Vorbereitung {
                if !schritt.is_empty() {
                    ui.label(RichText::new(&schritt).color(f.muted));
                }
                if let Some((a, b)) = fortschritt
                    && b > 0
                {
                    ui.add(egui::ProgressBar::new(a as f32 / b as f32).text(format!(
                        "{} von {} MB",
                        a / 1_048_576,
                        b / 1_048_576
                    )));
                }
            }
            ui.add_space(6.0);
            let (beschriftung, fuell) = if laeuft {
                ("Freigabe beenden", f.schlecht)
            } else {
                ("Grafikkarte freigeben", f.akzent)
            };
            let knopf =
                egui::Button::new(RichText::new(beschriftung).color(f.auf_akzent).size(14.0))
                    .fill(fuell)
                    .min_size(Vec2::new(200.0, 34.0));
            if ui.add(knopf).clicked() {
                let mut d = self.dienst.lock().unwrap();
                if laeuft {
                    d.stoppen();
                } else {
                    d.starten(self.einst.clone());
                }
            }
            ui.add_space(8.0);
            ui.separator();
            if aktiv.is_empty() {
                ui.label(RichText::new("Kein Server verbunden").color(f.muted));
            }
            for (_, g, s) in &aktiv {
                let sek = s.elapsed().as_secs();
                ui.label(format!(
                    "Verbunden mit {} seit {}:{:02} min",
                    g,
                    sek / 60,
                    sek % 60
                ));
            }
            if anz > 0 || abgew > 0 {
                ui.label(
                    RichText::new(format!("{anz} Verbindungen, {abgew} abgewiesen"))
                        .color(f.muted)
                        .small(),
                );
            }
        });

        if let Some(a) = crate::auslastung::aktuell() {
            Self::karte(ui, "Auslastung", |ui| {
                let balken = |ui: &mut egui::Ui, titel: &str, anteil: f32, text: String| {
                    let anteil = anteil.clamp(0.0, 1.0);
                    let breite = ui.available_width();
                    let (r, _) =
                        ui.allocate_exact_size(Vec2::new(breite, 34.0), egui::Sense::hover());
                    let p = ui.painter();
                    let schrift = egui::FontId::proportional(13.0);
                    p.text(
                        r.left_top(),
                        egui::Align2::LEFT_TOP,
                        titel,
                        schrift.clone(),
                        f.text,
                    );
                    p.text(
                        r.right_top(),
                        egui::Align2::RIGHT_TOP,
                        text,
                        schrift,
                        f.muted,
                    );
                    let spur = egui::Rect::from_min_size(
                        egui::pos2(r.left(), r.top() + 19.0),
                        Vec2::new(breite, 8.0),
                    );
                    p.rect_filled(spur, CornerRadius::same(4), f.muted.gamma_multiply(0.25));
                    let farbe = if anteil > 0.9 {
                        f.schlecht
                    } else if anteil > 0.7 {
                        f.warn
                    } else {
                        f.akzent
                    };
                    let mut voll = spur;
                    voll.set_width((breite * anteil).max(if anteil > 0.0 { 4.0 } else { 0.0 }));
                    p.rect_filled(voll, CornerRadius::same(4), farbe);
                };
                let gb = |mib: u64| format!("{:.1} GB", mib as f64 / 1024.0);
                for g in &a.grafik {
                    let anteil = g.belegt_mib as f32 / g.gesamt_mib.max(1) as f32;
                    balken(
                        ui,
                        g.name.trim_start_matches("NVIDIA "),
                        anteil,
                        format!("{} / {}", gb(g.belegt_mib), gb(g.gesamt_mib)),
                    );
                    if let Some(l) = g.last {
                        balken(ui, "Grafiklast", l as f32 / 100.0, format!("{l} %"));
                    }
                }
                balken(
                    ui,
                    "Arbeitsspeicher",
                    a.ram_belegt_mib as f32 / a.ram_gesamt_mib.max(1) as f32,
                    format!("{} / {}", gb(a.ram_belegt_mib), gb(a.ram_gesamt_mib)),
                );
                balken(ui, "Prozessor", a.cpu / 100.0, format!("{:.0} %", a.cpu));
            });
        } else {
            Self::karte(ui, "Grafikkarten", |ui| {
                if geraete.is_empty() {
                    ui.label(
                        RichText::new("Erscheinen, sobald die Freigabe läuft.").color(f.muted),
                    );
                }
                for g in &geraete {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&g.name).strong().monospace());
                        ui.label(&g.beschreibung);
                    });
                }
            });
        }
        if self.einst.zentrale.is_some() {
            Self::karte(ui, "Technik", |ui| {
                ui.label(
                    RichText::new("Die Zentrale trägt diesen Rechner selbst beim Server ein.")
                        .color(f.muted),
                );
                egui::CollapsingHeader::new("Angaben für einen Server ohne Zentrale")
                    .id_salt("technik")
                    .show(ui, |ui| {
                        ui.label(
                        RichText::new(
                            "Diese Angabe beim llama-server oder llama-cli des Servers anhängen. \
                             Beide Seiten brauchen dieselbe llama.cpp-Build-Nummer.",
                        )
                        .color(f.muted),
                    );
                        for a in &self.adressen {
                            let zeile = format!("--rpc {a}:{}", self.einst.port);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&zeile).monospace());
                                if ui.small_button("Kopieren").clicked() {
                                    ui.ctx().copy_text(zeile.clone());
                                }
                            });
                        }
                        if let Some(b) = &build {
                            ui.label(format!("llama.cpp-Build: {b}"));
                        }
                        if let Some(r) = &rpc {
                            ui.label(RichText::new(format!("RPC-Protokoll {r}")).color(f.muted));
                        }
                    });
            });
        } else {
            Self::karte(ui, "Auf dem Server eintragen", |ui| {
                ui.label(
                    RichText::new(
                        "Diese Angabe beim llama-server oder llama-cli des Servers anhängen. \
                         Beide Seiten brauchen dieselbe llama.cpp-Build-Nummer.",
                    )
                    .color(f.muted),
                );
                for a in &self.adressen {
                    let zeile = format!("--rpc {a}:{}", self.einst.port);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&zeile).monospace());
                        if ui.small_button("Kopieren").clicked() {
                            ui.ctx().copy_text(zeile.clone());
                        }
                    });
                }
                if let Some(b) = &build {
                    ui.label(format!("llama.cpp-Build: {b}"));
                }
                if let Some(r) = &rpc {
                    ui.label(RichText::new(format!("RPC-Protokoll {r}")).color(f.muted));
                }
            });
        }
    }

    fn seite_einstellungen(&mut self, ui: &mut egui::Ui) {
        let f = Self::farben(ui.ctx());
        let mut e = self.entwurf.clone();
        Self::karte(ui, "Netz", |ui| {
            egui::Grid::new("netz")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Port");
                    ui.add(egui::DragValue::new(&mut e.port).range(1024..=65535));
                    ui.end_row();
                    ui.label("Erlaubte Server");
                    ui.add(
                        egui::TextEdit::singleline(&mut e.erlaubt)
                            .hint_text("z. B. 10.0.2.16")
                            .desired_width(280.0),
                    );
                    ui.end_row();
                });
            ui.label(
                RichText::new(
                    "Pflichtfeld: Adressen oder Netze, getrennt durch Komma, zum Beispiel 10.0.2.16 oder \
                     192.168.1.0/24. Andere Gegenstellen werden abgewiesen.",
                )
                .color(f.muted)
                .size(12.0),
            );
        });
        Self::karte(ui, "llama.cpp", |ui| {
            egui::Grid::new("llama")
                .num_columns(2)
                .spacing([12.0, 10.0])
                .show(ui, |ui| {
                    ui.label("Fassung");
                    egui::ComboBox::from_id_salt("variante")
                        .selected_text(e.variante.name())
                        .width(280.0)
                        .show_ui(ui, |ui| {
                            for v in Variante::alle() {
                                ui.selectable_value(&mut e.variante, *v, v.name());
                            }
                        });
                    ui.end_row();
                    ui.label("Build");
                    ui.add(
                        egui::TextEdit::singleline(&mut e.build)
                            .hint_text("leer = neueste, z. B. b13019")
                            .desired_width(280.0),
                    );
                    ui.end_row();
                    ui.label("Geräte");
                    ui.add(
                        egui::TextEdit::singleline(&mut e.geraete)
                            .hint_text("leer = alle, z. B. CUDA0")
                            .desired_width(280.0),
                    );
                    ui.end_row();
                });
            ui.label(
                RichText::new("Der Server muss genau denselben Build verwenden, sonst passt das RPC-Protokoll nicht.")
                    .color(f.muted)
                    .size(12.0),
            );
        });
        Self::karte(ui, "Verhalten", |ui| {
            ui.checkbox(
                &mut e.wach_halten,
                "Rechner wach halten, solange freigegeben",
            );
            ui.checkbox(&mut e.autostart, "Beim Anmelden starten und freigeben");
            if cfg!(any(windows, target_os = "linux")) {
                ui.checkbox(
                    &mut e.beim_hochfahren,
                    "Schon beim Hochfahren starten, ohne Anmeldung (Agent)",
                );
                ui.label(
                    RichText::new(
                        "Spreadr läuft dann auch, wenn sich niemand anmeldet, und wird von der Zentrale \
                         gesteuert. Zum Einrichten fragt Windows einmal nach Administratorrechten.",
                    )
                    .color(f.muted)
                    .size(12.0),
                );
            }
            ui.checkbox(&mut e.sofort_freigeben, "Beim Öffnen sofort freigeben");
            if hintergrund::MIT_SYMBOL {
                ui.label(
                    RichText::new(if cfg!(windows) {
                        "Schließt du das Fenster während der Freigabe, läuft Spreadr im Infobereich der Taskleiste weiter."
                    } else {
                        "Schließt du das Fenster während der Freigabe, läuft Spreadr in der Menüleiste weiter."
                    })
                    .color(f.muted)
                    .size(12.0),
                );
            }
        });
        Self::karte(ui, "Fernverwaltung", |ui| {
            ui.checkbox(
                &mut e.fernverwaltung,
                "Steuerung durch die Spreadr-Zentrale erlauben",
            );
            ui.label(
                RichText::new(format!(
                    "Die Zentrale findet Spreadr automatisch im Netz und meldet sich über Port {}. \
                     Erlaubt sind nur die Server von oben, jede Anfrage ist mit dem Schlüssel signiert.",
                    e.port.wrapping_add(1)
                ))
                .color(f.muted)
                .size(12.0),
            );
            ui.horizontal(|ui| {
                ui.label("Schlüssel");
                let anzeige = if self.schluessel_zeigen {
                    e.schluessel.clone()
                } else {
                    "•".repeat(24)
                };
                ui.label(RichText::new(anzeige).monospace());
            });
            ui.horizontal(|ui| {
                if ui
                    .small_button(if self.schluessel_zeigen {
                        "Verbergen"
                    } else {
                        "Anzeigen"
                    })
                    .clicked()
                {
                    self.schluessel_zeigen = !self.schluessel_zeigen;
                }
                if ui.small_button("Kopieren").clicked() {
                    ui.ctx().copy_text(e.schluessel.clone());
                }
                if ui.small_button("Neuen Schlüssel erzeugen").clicked() {
                    e.schluessel = crate::einstellungen::neuer_schluessel();
                }
            });
        });
        self.entwurf = e;

        let geaendert = self.entwurf != self.einst;
        ui.horizontal(|ui| {
            let knopf = egui::Button::new(RichText::new("Speichern").color(f.auf_akzent))
                .fill(if geaendert { f.akzent } else { f.muted });
            if ui.add_enabled(geaendert, knopf).clicked() {
                self.speichern();
            }
            if geaendert && ui.button("Verwerfen").clicked() {
                self.entwurf = self.einst.clone();
            }
        });
        if let Some((m, gut)) = &self.meldung {
            ui.label(RichText::new(m).color(if *gut { f.gut } else { f.schlecht }));
        }
    }

    fn speichern(&mut self) {
        if !self.entwurf.erlaubt.trim().is_empty()
            && let Err(e) = Zugang::aus_text(&self.entwurf.erlaubt)
        {
            self.meldung = Some((e, false));
            return;
        }
        if self.entwurf.autostart != self.einst.autostart
            && let Err(e) = autostart::setzen(self.entwurf.autostart)
        {
            self.meldung = Some((format!("Autostart: {e}"), false));
            return;
        }
        if self.entwurf.beim_hochfahren != self.einst.beim_hochfahren
            && let Err(e) = autostart::hochfahren_setzen(self.entwurf.beim_hochfahren)
        {
            self.entwurf.beim_hochfahren = self.einst.beim_hochfahren;
            self.meldung = Some((format!("Start beim Hochfahren: {e}"), false));
            return;
        }
        self.entwurf.build = self.entwurf.build.trim().to_string();
        if !crate::einstellungen::build_gueltig(&self.entwurf.build) {
            self.meldung = Some(("Build: leer lassen oder etwa b13019".into(), false));
            return;
        }
        if !crate::einstellungen::geraete_gueltig(&self.entwurf.geraete) {
            self.meldung = Some(("Geräte: etwa CUDA0 oder CUDA0,CUDA1".into(), false));
            return;
        }
        match self.entwurf.speichern() {
            Ok(()) => {
                let verwaltung_neu = self.entwurf.fernverwaltung != self.einst.fernverwaltung
                    || self.entwurf.port != self.einst.port
                    || self.entwurf.schluessel != self.einst.schluessel;
                if verwaltung_neu {
                    self.einst = self.entwurf.clone();
                    self.verwaltung_abgleichen();
                }
                let mut d = self.dienst.lock().unwrap();
                let neu_starten = d.laeuft();
                self.einst = self.entwurf.clone();
                if neu_starten {
                    d.stoppen();
                    d.starten(self.einst.clone());
                    self.meldung = Some(("Gespeichert, Freigabe neu gestartet".into(), true));
                } else {
                    self.meldung = Some(("Gespeichert".into(), true));
                }
            }
            Err(e) => self.meldung = Some((format!("Speichern fehlgeschlagen: {e}"), false)),
        }
    }

    fn koppeln_starten(&mut self, ziel: std::net::SocketAddr) {
        let stand = self.kopplung.clone();
        let lokal = self.kopplung_lokal.clone();
        *lokal.lock().unwrap() = None;
        let zustand = self.zustand.clone();
        let ctx = hintergrund::kontext();
        std::thread::spawn(move || {
            let melden = |s: kopplung::Stand| {
                *stand.lock().unwrap() = Some(s);
                if let Some(c) = &ctx {
                    c.request_repaint();
                }
            };
            let frage = || *lokal.lock().unwrap();
            match kopplung::koppeln(ziel, &melden, &frage) {
                Ok((kopf, ip)) => dienst::log(&zustand, format!("Gekoppelt mit {kopf} ({ip})")),
                Err(e) => {
                    dienst::log(&zustand, format!("Kopplung: {e}"));
                    melden(kopplung::Stand::Fehler(e));
                }
            }
        });
    }

    fn seite_server(&mut self, ui: &mut egui::Ui) {
        let f = Self::farben(ui.ctx());
        ui.label(RichText::new("Server").strong().size(22.0));
        ui.label(
            RichText::new(
                "Spreadr ist der Agent, die Spreadr-Zentrale auf dem llama.cpp-Server der Kopf. \
                 Nach dem Koppeln steuert die Zentrale Freigabe und Einstellungen und nimmt diese \
                 Grafikkarte in den Cluster.",
            )
            .color(f.muted),
        );
        ui.add_space(12.0);

        let beitritt = crate::beitritt::STAND.lock().unwrap().clone();
        let offen = self.einst.einladung.clone();
        if self.einst.zentrale.is_some() || offen.is_some() || beitritt.is_some() {
            Self::karte(ui, "Zentrale", |ui| {
                if let Some(z) = &self.einst.zentrale {
                    ui.label(RichText::new(&z.name).strong());
                    ui.label(
                        RichText::new(format!(
                            "{} · Fingerabdruck {} (ML-DSA-65)",
                            z.adresse,
                            z.fingerabdruck.get(..16).unwrap_or("")
                        ))
                        .color(f.muted)
                        .size(12.0),
                    );
                }
                if let Some(x) = &offen {
                    if self.einst.einladung_pruefen {
                        ui.label(RichText::new("Einladung gefunden").strong());
                        ui.label(format!("{} · {}", x.zentrale, x.adressen.join(", ")));
                        let fp: Vec<String> = x
                            .fingerabdruck
                            .as_bytes()
                            .chunks(4)
                            .take(8)
                            .map(|c| String::from_utf8_lossy(c).into_owned())
                            .collect();
                        ui.label(
                            RichText::new(format!("Fingerabdruck {}", fp.join(" ")))
                                .monospace()
                                .size(12.0),
                        );
                        ui.label(
                            RichText::new(
                                "Nur verbinden, wenn das deine Zentrale ist (der Fingerabdruck steht \
                                 dort unter Rechner). Die Zentrale steuert danach die Freigabe dieser \
                                 Grafikkarte.",
                            )
                            .color(f.muted)
                            .size(12.0),
                        );
                        ui.horizontal(|ui| {
                            let k =
                                egui::Button::new(RichText::new("Verbinden").color(f.auf_akzent))
                                    .fill(f.akzent);
                            if ui.add(k).clicked() {
                                let z = self.zustand.clone();
                                crate::beitritt::bestaetigen(&x.einladung, true, move |t| {
                                    dienst::log(&z, t)
                                });
                            }
                            if ui.button("Verwerfen").clicked() {
                                crate::beitritt::bestaetigen(&x.einladung, false, |_| {});
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(format!("Trete {} bei …", x.zentrale));
                        });
                    }
                }
                if let Some((t, gut)) = &beitritt {
                    ui.label(RichText::new(t).color(if *gut { f.gut } else { f.muted }));
                }
            });
        }

        let stand = self.kopplung.lock().unwrap().clone();
        let beschaeftigt = matches!(
            stand,
            Some(kopplung::Stand::Verbinde(_)) | Some(kopplung::Stand::Code { .. })
        );
        let lokal = self.kopplung_lokal.clone();
        if let Some(st) = &stand {
            Self::karte(ui, "Kopplung", |ui| match st {
                kopplung::Stand::Verbinde(z) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!("Verbinde mit {z} …"));
                    });
                }
                kopplung::Stand::Code { kopf, code } => {
                    ui.label(format!("Kopplung mit {kopf}"));
                    ui.add_space(6.0);
                    ui.label(RichText::new(code).size(34.0).strong());
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Steht in der Zentrale unter „Rechner“ derselbe Code? Dann hier und dort \
                             bestätigen. Weicht er ab, abbrechen: dann hat sich jemand dazwischen gehängt.",
                        )
                        .color(f.muted),
                    );
                    ui.add_space(6.0);
                    let bestaetigt = *lokal.lock().unwrap() == Some(true);
                    ui.horizontal(|ui| {
                        if bestaetigt {
                            ui.spinner();
                            ui.label("Bestätigt, warte auf die Zentrale …");
                        } else {
                            let k = egui::Button::new(
                                RichText::new("Code stimmt").color(f.auf_akzent),
                            )
                            .fill(f.akzent);
                            if ui.add(k).clicked() {
                                *lokal.lock().unwrap() = Some(true);
                            }
                        }
                        if ui.button("Abbrechen").clicked() {
                            *lokal.lock().unwrap() = Some(false);
                        }
                    });
                }
                kopplung::Stand::Fertig { kopf, adresse } => {
                    ui.label(
                        RichText::new(format!("Gekoppelt mit {kopf} ({adresse})")).color(f.gut),
                    );
                    ui.label(
                        RichText::new(
                            "Fernverwaltung ist an, der Server steht bei „Erlaubte Server“.",
                        )
                        .color(f.muted),
                    );
                }
                kopplung::Stand::Fehler(e) => {
                    ui.label(RichText::new(e).color(f.schlecht));
                }
            });
        }

        let funde = self
            .suche
            .as_ref()
            .map(|s| s.funde.lock().unwrap().clone())
            .unwrap_or_default();
        let mut ziel = None;
        Self::karte(ui, "Im Netz gefunden", |ui| {
            if funde.is_empty() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Suche nach Spreadr-Zentralen im LAN …").color(f.muted));
                });
            }
            for fund in &funde {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&fund.name).strong());
                    ui.label(RichText::new(fund.adresse.to_string()).color(f.muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let knopf =
                            egui::Button::new(RichText::new("Koppeln").color(f.auf_akzent))
                                .fill(f.akzent);
                        if ui.add_enabled(!beschaeftigt, knopf).clicked() {
                            ziel = Some(std::net::SocketAddr::new(fund.adresse, fund.port));
                        }
                    });
                });
            }
        });
        Self::karte(ui, "Von Hand", |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.server_eingabe)
                        .hint_text("Adresse der Zentrale, z. B. 192.168.1.10")
                        .desired_width(280.0),
                );
                let knopf = egui::Button::new(RichText::new("Koppeln").color(f.auf_akzent))
                    .fill(f.akzent);
                if ui.add_enabled(!beschaeftigt, knopf).clicked() {
                    match kopplung::adresse_lesen(&self.server_eingabe) {
                        Ok(a) => ziel = Some(a),
                        Err(e) => *self.kopplung.lock().unwrap() = Some(kopplung::Stand::Fehler(e)),
                    }
                }
            });
            ui.label(
                RichText::new(format!(
                    "Falls die Suche nichts findet (anderes Netz, mDNS gesperrt). Port {} wird ergänzt.",
                    kopplung::STANDARD_PORT
                ))
                .color(f.muted)
                .size(12.0),
            );
        });
        if let Some(z) = ziel {
            self.koppeln_starten(z);
        }

        Self::karte(ui, "Erlaubte Server", |ui| {
            if self.einst.erlaubt.trim().is_empty() {
                ui.label(RichText::new("Noch keiner.").color(f.muted));
            } else {
                ui.label(&self.einst.erlaubt);
            }
            ui.label(
                RichText::new(if self.einst.fernverwaltung {
                    "Fernverwaltung an. Ohne Zentrale lässt sich ein Server weiter unter Einstellungen eintragen."
                } else {
                    "Fernverwaltung aus. Ohne Zentrale lässt sich ein Server weiter unter Einstellungen eintragen."
                })
                .color(f.muted)
                .size(12.0),
            );
        });
    }

    fn seite_protokoll(&mut self, ui: &mut egui::Ui) {
        let zeilen: Vec<String> = self
            .zustand
            .lock()
            .unwrap()
            .protokoll
            .iter()
            .cloned()
            .collect();
        Self::karte(ui, "Protokoll", |ui| {
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .max_height(ui.available_height() - 40.0)
                .show(ui, |ui| {
                    for z in &zeilen {
                        ui.label(RichText::new(z).monospace().size(12.0));
                    }
                });
            if ui.small_button("Alles kopieren").clicked() {
                ui.ctx().copy_text(zeilen.join("\n"));
            }
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if std::mem::take(&mut self.minimieren) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        // Hat die Zentrale Einstellungen geändert, neu laden.
        let stand = verwaltung::EINSTELLUNGEN_STAND.load(std::sync::atomic::Ordering::Relaxed);
        if stand != self.einst_stand {
            self.einst_stand = stand;
            let alt = self.einst.clone();
            self.einst = Einstellungen::laden();
            self.entwurf = self.einst.clone();
            // Nach einer Kopplung: Fernverwaltung mit neuem Schlüssel starten.
            if alt.fernverwaltung != self.einst.fernverwaltung
                || alt.schluessel != self.einst.schluessel
                || alt.port != self.einst.port
            {
                self.verwaltung_abgleichen();
            }
        }
        // Einladung (.spreadr oder heruntergeladene Spreadr-Datei) ins Fenster gezogen.
        let gezogen: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|d| d.path.clone())
                .collect()
        });
        for p in gezogen {
            match crate::beitritt::aus_datei(&p) {
                Some(x) => {
                    // Erst nach Rückfrage (siehe Seite Server) beitreten.
                    let neu = crate::beitritt::aufnehmen(x, true);
                    self.seite = Seite::Server;
                    verwaltung::EINSTELLUNGEN_STAND
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if !neu {
                        self.meldung = Some(("Diese Einladung ist schon erledigt".into(), false));
                    }
                }
                None => self.meldung = Some(("Keine Einladung in dieser Datei".into(), false)),
            }
        }
        // Nach Zentralen im LAN nur suchen, solange die Seite offen ist.
        if self.seite == Seite::Server {
            if self.suche.is_none() {
                self.suche = kopplung::Suche::starten();
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(700));
        } else if self.suche.is_some() {
            self.suche = None;
        }
        let laeuft = self.dienst.lock().unwrap().laeuft();
        if let Some(s) = &mut self.symbol {
            s.abgleichen(laeuft);
        }
        // Schließen während der Freigabe: Fenster weg, Spreadr läuft im Symbol weiter.
        if ctx.input(|i| i.viewport().close_requested())
            && laeuft
            && self.symbol.is_some()
            && hintergrund::MIT_SYMBOL
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            hintergrund::verstecken(ctx);
        }
        Self::stil(ctx);
        self.seitenleiste(ctx);
        let f = Self::farben(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(f.bg).inner_margin(egui::Margin {
                left: 32,
                right: 10,
                top: 24,
                bottom: 24,
            }))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin {
                            left: 0,
                            right: 16,
                            top: 0,
                            bottom: 0,
                        })
                        .show(ui, |ui| match self.seite {
                            Seite::Freigabe => self.seite_freigabe(ui),
                            Seite::Server => self.seite_server(ui),
                            Seite::Einstellungen => self.seite_einstellungen(ui),
                            Seite::Protokoll => self.seite_protokoll(ui),
                        });
                });
            });

        // Bild für Prüfungen ohne Bildschirm: nach ein paar Bildern aufnehmen und beenden.
        if let Some(pfad) = self.bild.clone() {
            if !self.bild_angefordert && ctx.cumulative_pass_nr() > 5 && ctx.input(|i| i.time) > 4.0
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                self.bild_angefordert = true;
            }
            let bild = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(Arc::clone(image)),
                    _ => None,
                })
            });
            if let Some(b) = bild {
                let [w, h] = b.size;
                let px: Vec<u8> = b.pixels.iter().flat_map(|c| c.to_array()).collect();
                if let Some(img) = image::RgbaImage::from_raw(w as u32, h as u32, px) {
                    let _ = img.save(&pfad);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.dienst.lock().unwrap().stoppen();
    }
}
