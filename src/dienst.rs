//! Startet den llama.cpp-RPC-Dienst auf 127.0.0.1 und reicht erlaubte Verbindungen von außen
//! an ihn weiter.
//!
//! Der RPC-Dienst bedient nur eine Gegenstelle gleichzeitig. Bricht eine Verbindung ab, ohne
//! sauber geschlossen zu werden, hängt er sonst bis zum Neustart. Spreadr ersetzt deshalb eine
//! alte Verbindung, sobald eine neue erlaubte hereinkommt.

use crate::einstellungen::{Einstellungen, daten_ordner};
use crate::llama::{self, Fortschritt};
use crate::wach::Wach;
use crate::zugang::Zugang;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::watch;

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Gestoppt,
    Vorbereitung,
    Laeuft,
    Fehler(String),
}

#[derive(Clone, Debug)]
pub struct Geraet {
    pub name: String,
    pub beschreibung: String,
}

#[derive(Debug)]
pub struct Zustand {
    pub phase: Phase,
    pub schritt: String,
    pub fortschritt: Option<(u64, u64)>,
    pub protokoll: VecDeque<String>,
    pub geraete: Vec<Geraet>,
    pub build: Option<String>,
    pub rpc_version: Option<String>,
    /// Laufende Verbindungen: Nummer, Gegenstelle, Beginn.
    pub aktiv: Vec<(u64, SocketAddr, Instant)>,
    pub verbindungen: u64,
    pub abgewiesen: u64,
    pub port: u16,
    naechste_nr: u64,
    pub ausgabe_konsole: bool,
}

impl Default for Zustand {
    fn default() -> Self {
        Self {
            phase: Phase::Gestoppt,
            schritt: String::new(),
            fortschritt: None,
            protokoll: VecDeque::new(),
            geraete: Vec::new(),
            build: None,
            rpc_version: None,
            aktiv: Vec::new(),
            verbindungen: 0,
            abgewiesen: 0,
            port: 0,
            naechste_nr: 0,
            ausgabe_konsole: false,
        }
    }
}

pub type Geteilt = Arc<Mutex<Zustand>>;

pub fn log(z: &Geteilt, text: impl Into<String>) {
    let text = text.into();
    let zeile = format!("{} {text}", uhrzeit());
    let mut g = z.lock().unwrap();
    if g.ausgabe_konsole {
        println!("{zeile}");
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(daten_ordner().join("spreadr.log"))
    {
        let _ = writeln!(f, "{zeile}");
    }
    g.protokoll.push_back(zeile);
    while g.protokoll.len() > 400 {
        g.protokoll.pop_front();
    }
}

fn uhrzeit() -> String {
    chrono::Local::now().format("%d.%m. %H:%M:%S").to_string()
}

/// Unter Windows kein Konsolenfenster für Hilfsprogramme öffnen.
pub fn ohne_fenster(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

struct Melder(Geteilt);

impl Fortschritt for Melder {
    fn meldung(&self, text: String) {
        self.0.lock().unwrap().schritt = text.clone();
        log(&self.0, text);
    }
    fn anteil(&self, geladen: u64, gesamt: u64) {
        self.0.lock().unwrap().fortschritt = Some((geladen, gesamt));
    }
}

/// Steuert eine laufende Freigabe.
pub struct Dienst {
    pub zustand: Geteilt,
    stopp: Option<watch::Sender<bool>>,
    faden: Option<std::thread::JoinHandle<()>>,
}

impl Dienst {
    pub fn neu() -> Self {
        let _ = std::fs::create_dir_all(daten_ordner());
        Self {
            zustand: Arc::default(),
            stopp: None,
            faden: None,
        }
    }

    pub fn laeuft(&self) -> bool {
        self.faden.as_ref().is_some_and(|f| !f.is_finished())
    }

    pub fn starten(&mut self, e: Einstellungen) {
        if self.laeuft() {
            return;
        }
        let (tx, rx) = watch::channel(false);
        self.stopp = Some(tx);
        let z = self.zustand.clone();
        {
            let mut g = z.lock().unwrap();
            g.phase = Phase::Vorbereitung;
            g.fortschritt = None;
            g.port = e.port;
        }
        self.faden = Some(std::thread::spawn(move || {
            let ergebnis = ausfuehren(&z, &e, rx);
            let mut g = z.lock().unwrap();
            g.aktiv.clear();
            g.fortschritt = None;
            g.phase = match ergebnis {
                Ok(()) => Phase::Gestoppt,
                Err(f) => Phase::Fehler(f),
            };
            drop(g);
            log(&z, "Freigabe beendet");
        }));
    }

    pub fn stoppen(&mut self) {
        if let Some(tx) = self.stopp.take() {
            let _ = tx.send(true);
        }
        if let Some(f) = self.faden.take() {
            let _ = f.join();
        }
    }
}

impl Drop for Dienst {
    fn drop(&mut self) {
        self.stoppen();
    }
}

fn pid_datei() -> std::path::PathBuf {
    daten_ordner().join("rpc.pid")
}

/// Beendet RPC-Dienste, die von einem früheren Spreadr-Lauf übrig sind (Absturz, Abmeldung).
fn reste_beenden(z: &Geteilt) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let basis = daten_ordner().join("llama");
    let Ok(mut sys) = System::new() else {
        return;
    };
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    for (pid, p) in sys.processes() {
        if p.exe().is_some_and(|x| x.starts_with(&basis)) {
            log(z, format!("Beende alten RPC-Dienst (PID {pid})"));
            p.kill();
        }
    }
    let _ = std::fs::remove_file(pid_datei());
}

/// macOS und Linux beenden Kindprozesse nicht mit dem Elternprozess. Ein kleiner Wächter
/// (Spreadr selbst mit `--waechter`) beendet den RPC-Dienst, sobald Spreadr verschwindet, auch
/// nach einem Absturz oder `kill -9`.
#[cfg(unix)]
fn waechter_starten(kind_pid: u32) {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe)
            .args(["--waechter", &kind_pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

/// Läuft als eigener Prozess, Elternprozess ist Spreadr.
#[cfg(unix)]
pub fn waechter(kind_pid: u32) {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let eltern = std::os::unix::process::parent_id();
    let pid = Pid::from_u32(kind_pid);
    let Ok(mut sys) = System::new() else {
        return;
    };
    loop {
        std::thread::sleep(Duration::from_secs(1));
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing(),
        );
        let Some(p) = sys.process(pid) else { return };
        if std::os::unix::process::parent_id() != eltern {
            p.kill();
            return;
        }
    }
}

fn freier_port() -> Result<u16, String> {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| e.to_string())
}

fn ausgabe_lesen(z: Geteilt, quelle: impl std::io::Read + Send + 'static) {
    std::thread::spawn(move || {
        let mut in_geraeten = false;
        for zeile in BufReader::new(quelle).lines().map_while(Result::ok) {
            let t = zeile.trim();
            if t.is_empty()
                || t.starts_with("!!!")
                || t.contains("Never expose")
                || t.contains("not secure")
                || t.starts_with("WARNING: Host")
            {
                continue;
            }
            if let Some(v) = t.strip_prefix("Starting RPC server ") {
                z.lock().unwrap().rpc_version = Some(v.to_string());
            }
            if t == "Devices:" {
                in_geraeten = true;
                z.lock().unwrap().geraete.clear();
            } else if in_geraeten {
                match t.split_once(": ") {
                    // Nur echte Geräte („CUDA0: … (16275 MiB, …)“), keine Metal-Meldungen.
                    Some((name, rest))
                        if name.chars().all(|c| c.is_ascii_alphanumeric())
                            && name.chars().any(|c| c.is_ascii_digit())
                            && rest.contains("MiB") =>
                    {
                        z.lock().unwrap().geraete.push(Geraet {
                            name: name.to_string(),
                            beschreibung: rest.to_string(),
                        });
                    }
                    _ => in_geraeten = false,
                }
            }
            log(&z, format!("rpc: {t}"));
        }
    });
}

fn ausfuehren(
    z: &Geteilt,
    e: &Einstellungen,
    mut stopp: watch::Receiver<bool>,
) -> Result<(), String> {
    let zugang = Zugang::aus_text(&e.erlaubt)?;
    reste_beenden(z);

    let variante = llama::variante_aufloesen(e.variante);
    log(z, format!("Fassung: {}", variante.name()));
    let inst = llama::bereitstellen(e.build.trim(), variante, &Melder(z.clone()))?;
    {
        let mut g = z.lock().unwrap();
        g.build = Some(inst.build.clone());
        g.fortschritt = None;
        g.schritt = "Starte RPC-Dienst".into();
    }

    let intern = freier_port()?;
    let mut cmd = Command::new(&inst.programm);
    cmd.args(["-H", "127.0.0.1", "-p", &intern.to_string(), "-c"]);
    if !e.geraete.trim().is_empty() {
        cmd.args(["-d", e.geraete.trim()]);
    }
    if let Some(d) = inst.programm.parent() {
        cmd.current_dir(d);
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    ohne_fenster(&mut cmd);
    let mut kind: Child = cmd
        .spawn()
        .map_err(|f| format!("RPC-Dienst startet nicht: {f}"))?;
    let _ = std::fs::write(pid_datei(), kind.id().to_string());
    #[cfg(unix)]
    waechter_starten(kind.id());
    ausgabe_lesen(z.clone(), kind.stdout.take().unwrap());
    ausgabe_lesen(z.clone(), kind.stderr.take().unwrap());

    let ergebnis = weiterleiten(
        z,
        e.port,
        intern,
        &zugang,
        &mut kind,
        &mut stopp,
        e.wach_halten,
    );
    let _ = kind.kill();
    let _ = kind.wait();
    let _ = std::fs::remove_file(pid_datei());
    ergebnis
}

fn weiterleiten(
    z: &Geteilt,
    port: u16,
    intern: u16,
    zugang: &Zugang,
    kind: &mut Child,
    stopp: &mut watch::Receiver<bool>,
    wach_halten: bool,
) -> Result<(), String> {
    // Warten, bis der RPC-Dienst lauscht (das Laden der Treiber dauert ein paar Sekunden).
    let ziel: SocketAddr = ([127, 0, 0, 1], intern).into();
    let beginn = Instant::now();
    loop {
        if let Ok(Some(s)) = kind.try_wait() {
            return Err(format!(
                "RPC-Dienst beim Start beendet ({s}), siehe Protokoll"
            ));
        }
        if TcpStream::connect_timeout(&ziel, Duration::from_millis(300)).is_ok() {
            break;
        }
        if beginn.elapsed() > Duration::from_secs(60) {
            return Err("RPC-Dienst antwortet nicht".into());
        }
        if *stopp.borrow() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(300));
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|f| f.to_string())?;
    // Im selben Faden wie die Weiterleitung, Windows bindet die Anforderung an den Faden.
    let _wach = wach_halten.then(Wach::an);
    if wach_halten {
        log(z, "Rechner bleibt wach, solange die Freigabe läuft");
    }
    rt.block_on(async {
        let listener = TcpListener::bind(("0.0.0.0", port))
            .await
            .map_err(|f| format!("Port {port} ist belegt oder gesperrt: {f}"))?;
        {
            let mut g = z.lock().unwrap();
            g.phase = Phase::Laeuft;
            g.schritt.clear();
        }
        log(z, format!("Freigabe läuft auf Port {port}"));
        let mut verbindungen = tokio::task::JoinSet::new();
        let mut takt = tokio::time::interval(Duration::from_secs(1));
        let ergebnis = loop {
            tokio::select! {
                _ = stopp.changed() => break Ok(()),
                _ = takt.tick() => {
                    if let Ok(Some(s)) = kind.try_wait() {
                        break Err(format!("RPC-Dienst unerwartet beendet ({s})"));
                    }
                }
                Some(_) = verbindungen.join_next(), if !verbindungen.is_empty() => {}
                r = listener.accept() => {
                    let Ok((sock, von)) = r else { continue };
                    if !zugang.erlaubt(von.ip()) {
                        z.lock().unwrap().abgewiesen += 1;
                        log(z, format!("Abgewiesen: {}", von.ip()));
                        continue;
                    }
                    let nr = {
                        let mut g = z.lock().unwrap();
                        g.naechste_nr += 1;
                        g.verbindungen += 1;
                        let nr = g.naechste_nr;
                        g.aktiv.push((nr, von, Instant::now()));
                        nr
                    };
                    let z2 = z.clone();
                    verbindungen.spawn(async move {
                        let ergebnis = verbinden(sock, ziel).await;
                        z2.lock().unwrap().aktiv.retain(|(n, _, _)| *n != nr);
                        match ergebnis {
                            // Kurze Abfragen ohne Daten (Geräteliste, Prüfungen) nicht protokollieren.
                            Ok((hin, her)) if hin + her < 1_048_576 => {}
                            Ok((hin, her)) => log(&z2, format!(
                                "Verbindung {von} beendet: {} MB empfangen, {} MB gesendet",
                                hin / 1_048_576, her / 1_048_576)),
                            Err(f) => log(&z2, format!("Verbindung {von} abgebrochen: {f}")),
                        }
                    });
                }
            }
        };
        verbindungen.abort_all();
        ergebnis
    })
}

async fn verbinden(
    mut aussen: tokio::net::TcpStream,
    ziel: SocketAddr,
) -> std::io::Result<(u64, u64)> {
    let mut innen = tokio::net::TcpStream::connect(ziel).await?;
    // Der RPC-Verkehr besteht aus vielen kleinen Nachrichten: ohne NODELAY bremst Nagle stark.
    aussen.set_nodelay(true)?;
    innen.set_nodelay(true)?;
    // Verschwindet der Server ohne Abmeldung (Absturz, Netz weg), bliebe der RPC-Dienst sonst
    // für immer an der toten Verbindung hängen und nähme keine neue an.
    let ka = socket2::TcpKeepalive::new()
        .with_time(Duration::from_secs(20))
        .with_interval(Duration::from_secs(5));
    socket2::SockRef::from(&aussen).set_tcp_keepalive(&ka)?;
    // Große Puffer: beim Einlesen gehen Tensoren mit vielen Megabyte über die Leitung.
    tokio::io::copy_bidirectional_with_sizes(&mut aussen, &mut innen, 1 << 20, 1 << 20).await
}

/// IPv4-Adressen dieses Rechners, die andere im Netz erreichen können.
pub fn eigene_adressen() -> Vec<String> {
    let mut v: Vec<String> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback())
        // Virtuelle Netze von WSL, Hyper-V, Docker und VMs erreicht der Server ohnehin nicht.
        .filter(|i| {
            let n = i.name.to_lowercase();
            ![
                "vethernet",
                "wsl",
                "docker",
                "br-",
                "veth",
                "virtualbox",
                "vmware",
                "vmnet",
                "utun",
                "bridge",
                "tailscale",
            ]
            .iter()
            .any(|v| n.contains(v))
        })
        .filter_map(|i| match i.ip() {
            std::net::IpAddr::V4(a) if !a.is_link_local() => Some(a.to_string()),
            _ => None,
        })
        .collect();
    v.sort();
    v.dedup();
    v
}
