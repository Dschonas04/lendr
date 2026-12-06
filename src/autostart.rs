//! Start beim Anmelden: Windows über den Run-Schlüssel des Benutzers, macOS über einen
//! LaunchAgent. Beides ohne Administratorrechte und jederzeit in der App abschaltbar.
//!
//! Unter Windows zusätzlich „schon beim Hochfahren“: eine Aufgabe der Aufgabenplanung startet
//! Spreadr als Agent ohne Fenster, auch wenn sich niemand anmeldet (und nach dem Abmelden
//! wieder). Meldet sich jemand an, macht der Agent dem Fenster Platz. Einrichten braucht
//! einmal Administratorrechte (Windows fragt nach).

const SCHALTER: &str = "--hintergrund";

#[cfg(windows)]
pub fn setzen(an: bool) -> Result<(), String> {
    use winreg::RegKey;
    use winreg::enums::*;
    let run = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Run",
            KEY_SET_VALUE,
        )
        .map_err(|e| e.to_string())?;
    if an {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        run.set_value("Spreadr", &format!("\"{}\" {SCHALTER}", exe.display()))
            .map_err(|e| e.to_string())
    } else {
        match run.delete_value("Spreadr") {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

#[cfg(target_os = "macos")]
pub fn setzen(an: bool) -> Result<(), String> {
    let datei = dirs::home_dir()
        .ok_or("Kein Benutzerordner")?
        .join("Library/LaunchAgents/io.github.dschonas04.spreadr.plist");
    if !an {
        let _ = std::fs::remove_file(&datei);
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>io.github.dschonas04.spreadr</string>
  <key>ProgramArguments</key>
  <array><string>{}</string><string>{SCHALTER}</string></array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#,
        exe.display()
    );
    std::fs::create_dir_all(datei.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&datei, plist).map_err(|e| e.to_string())
}

/// Linux: XDG-Autostart der Desktop-Sitzung.
#[cfg(target_os = "linux")]
pub fn setzen(an: bool) -> Result<(), String> {
    let datei = dirs::config_dir()
        .ok_or("Kein Konfigurationsordner")?
        .join("autostart/spreadr.desktop");
    if !an {
        let _ = std::fs::remove_file(&datei);
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(datei.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(
        &datei,
        format!(
            "[Desktop Entry]\nType=Application\nName=Spreadr\nExec=\"{}\" {SCHALTER}\nX-GNOME-Autostart-enabled=true\n",
            exe.display()
        ),
    )
    .map_err(|e| e.to_string())
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn setzen(_an: bool) -> Result<(), String> {
    Err("Autostart gibt es nur unter Windows, macOS und Linux".into())
}

pub fn ist_hintergrund_start() -> bool {
    std::env::args().any(|a| a == SCHALTER)
}

/// Schalter für den Agenten, den die Aufgabenplanung startet.
pub const AGENT: &str = "--agent";
#[cfg(windows)]
const AUFGABE: &str = "Spreadr-Agent";

/// Richtet die Aufgabe ein oder entfernt sie. Muss mit Administratorrechten laufen.
#[cfg(windows)]
pub fn hochfahren_einrichten(an: bool, benutzer: &str) -> Result<(), String> {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    let benutzer_ok = !benutzer.is_empty()
        && benutzer.len() <= 120
        && benutzer
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-\\$".contains(c));
    if an && !benutzer_ok {
        return Err("Benutzername ungültig".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let q = |t: &str| t.replace('\'', "''");
    let skript = if an {
        format!(
            r#"$ErrorActionPreference = 'Stop'
$a = New-ScheduledTaskAction -Execute '{exe}' -Argument '{AGENT}'
$start = New-ScheduledTaskTrigger -AtStartup
$k = Get-CimClass -Namespace Root/Microsoft/Windows/TaskScheduler -ClassName MSFT_TaskEventTrigger
$ab = New-CimInstance -CimClass $k -ClientOnly
$ab.Enabled = $true
$ab.Subscription = '<QueryList><Query Id="0" Path="System"><Select Path="System">*[System[Provider[@Name=''Microsoft-Windows-Winlogon''] and EventID=7002]]</Select></Query></QueryList>'
$p = New-ScheduledTaskPrincipal -UserId '{benutzer}' -LogonType S4U -RunLevel Limited
$s = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable -MultipleInstances IgnoreNew
Register-ScheduledTask -TaskName '{AUFGABE}' -Description 'Spreadr: Grafikkarte ohne Anmeldung freigeben' -Action $a -Trigger $start,$ab -Principal $p -Settings $s -Force | Out-Null
# Der Benutzer darf die Aufgabe selbst starten (der Installer macht das nach einem Update).
$sid = (New-Object System.Security.Principal.NTAccount('{benutzer}')).Translate([System.Security.Principal.SecurityIdentifier]).Value
$dienst = New-Object -ComObject Schedule.Service; $dienst.Connect()
$aufgabe = $dienst.GetFolder('\').GetTask('{AUFGABE}')
$sd = $aufgabe.GetSecurityDescriptor(4) -replace "\(A;;[A-Za-z0-9]+;;;$sid\)", ''
$aufgabe.SetSecurityDescriptor($sd + "(A;;FRFX;;;$sid)", 0)
Start-ScheduledTask -TaskName '{AUFGABE}'
"#,
            exe = q(&exe.display().to_string()),
            benutzer = q(benutzer),
        )
    } else {
        format!(
            "$ErrorActionPreference = 'Stop'\nif (Get-ScheduledTask -TaskName '{AUFGABE}' -ErrorAction SilentlyContinue) {{ Stop-ScheduledTask -TaskName '{AUFGABE}'; Unregister-ScheduledTask -TaskName '{AUFGABE}' -Confirm:$false }}\n"
        )
    };
    let mut kind = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| e.to_string())?;
    kind.stdin
        .take()
        .unwrap()
        .write_all(skript.as_bytes())
        .map_err(|e| e.to_string())?;
    let aus = kind.wait_with_output().map_err(|e| e.to_string())?;
    if aus.status.success() {
        Ok(())
    } else {
        let f = String::from_utf8_lossy(&aus.stderr);
        Err(f
            .lines()
            .next()
            .unwrap_or("Aufgabenplanung lehnt ab")
            .trim()
            .to_string())
    }
}

/// Angemeldeter Benutzer als „rechner\\name“ (USERDOMAIN stimmt etwa per SSH nicht).
#[cfg(windows)]
pub fn eigener_benutzer() -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let aus = std::process::Command::new("whoami")
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    let n = String::from_utf8_lossy(&aus.stdout).trim().to_string();
    if n.is_empty() {
        Err("Benutzer unbekannt".into())
    } else {
        Ok(n)
    }
}

/// Aus der App: startet Spreadr mit Administratorrechten (Windows fragt nach), das die
/// Aufgabe einrichtet, und wartet auf das Ergebnis.
#[cfg(windows)]
pub fn hochfahren_setzen(an: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let benutzer = eigener_benutzer()?;
    let q = |t: &str| t.replace('\'', "''");
    let befehl = format!(
        "try {{ $p = Start-Process -FilePath '{}' -ArgumentList '--hochfahren {}','\"{}\"' -Verb RunAs -Wait -PassThru -WindowStyle Hidden; exit $p.ExitCode }} catch {{ exit 5 }}",
        q(&exe.display().to_string()),
        if an { "an" } else { "aus" },
        q(&benutzer)
    );
    let st = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &befehl])
        .creation_flags(0x0800_0000)
        .status()
        .map_err(|e| e.to_string())?;
    match st.code() {
        Some(0) => Ok(()),
        Some(5) => Err("Administratorrechte abgelehnt".into()),
        _ => Err("Aufgabe ließ sich nicht einrichten".into()),
    }
}

/// Linux: systemd-Benutzerdienst mit „linger“, läuft also ab dem Hochfahren ohne Anmeldung.
/// Die Programmdatei wird dazu nach ~/.local/bin/spreadr kopiert. Braucht kein root.
#[cfg(target_os = "linux")]
pub fn hochfahren_einrichten(an: bool, _benutzer: &str) -> Result<(), String> {
    let lauf = |args: &[&str]| -> Result<(), String> {
        let st = std::process::Command::new(args[0])
            .args(&args[1..])
            .status()
            .map_err(|e| format!("{}: {e}", args[0]))?;
        if st.success() {
            Ok(())
        } else {
            Err(format!("{} schlug fehl", args.join(" ")))
        }
    };
    let unit = dirs::config_dir()
        .ok_or("Kein Konfigurationsordner")?
        .join("systemd/user/spreadr-agent.service");
    if !an {
        let _ = lauf(&[
            "systemctl",
            "--user",
            "disable",
            "--now",
            "spreadr-agent.service",
        ]);
        let _ = std::fs::remove_file(&unit);
        return Ok(());
    }
    let ziel = dirs::home_dir()
        .ok_or("Kein Benutzerordner")?
        .join(".local/bin/spreadr");
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if exe != ziel {
        std::fs::create_dir_all(ziel.parent().unwrap()).map_err(|e| e.to_string())?;
        let tmp = ziel.with_extension("neu");
        std::fs::copy(&exe, &tmp).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &ziel).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(unit.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(
        &unit,
        format!(
            "[Unit]\nDescription=Spreadr-Agent (Grafikkarte für die Spreadr-Zentrale)\nAfter=network-online.target\n\n[Service]\nExecStart=\"{}\" {AGENT}\nRestart=on-failure\nRestartSec=10\n\n[Install]\nWantedBy=default.target\n",
            ziel.display()
        ),
    )
    .map_err(|e| e.to_string())?;
    lauf(&["systemctl", "--user", "daemon-reload"])?;
    lauf(&[
        "systemctl",
        "--user",
        "enable",
        "--now",
        "spreadr-agent.service",
    ])?;
    // Ohne linger läuft der Benutzerdienst erst nach dem Anmelden.
    let _ = lauf(&["loginctl", "enable-linger"]);
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn eigener_benutzer() -> Result<String, String> {
    Ok(std::env::var("USER").unwrap_or_default())
}

#[cfg(target_os = "linux")]
pub fn hochfahren_setzen(an: bool) -> Result<(), String> {
    hochfahren_einrichten(an, "")
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn hochfahren_setzen(_an: bool) -> Result<(), String> {
    Err("Start beim Hochfahren gibt es nur unter Windows und Linux".into())
}

/// Autostart und Agent-Dienst von Lendr (so hieß Spreadr bis 1.5) entfernen. `true`, wenn
/// es einen alten Autostart gab; der Dienst beim Hochfahren wird gleich neu eingerichtet.
pub fn alte_entfernen() -> bool {
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS};
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(
                r"Software\Microsoft\Windows\CurrentVersion\Run",
                KEY_ALL_ACCESS,
            )
            .and_then(|run| run.delete_value("Lendr"))
            .is_ok()
    }
    #[cfg(target_os = "macos")]
    {
        let Some(h) = dirs::home_dir() else {
            return false;
        };
        std::fs::remove_file(h.join("Library/LaunchAgents/io.github.dschonas04.lendr.plist"))
            .is_ok()
    }
    #[cfg(target_os = "linux")]
    {
        let (Some(k), Some(h)) = (dirs::config_dir(), dirs::home_dir()) else {
            return false;
        };
        let alt = std::fs::remove_file(k.join("autostart/lendr.desktop")).is_ok();
        let dienst = k.join("systemd/user/lendr-agent.service");
        if dienst.exists() {
            let _ = std::process::Command::new("systemctl")
                .args(["--user", "disable", "--now", "lendr-agent.service"])
                .status();
            let _ = std::fs::remove_file(&dienst);
            let _ = std::fs::remove_file(h.join(".local/bin/lendr"));
            let _ = hochfahren_einrichten(true, "");
        }
        alt
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    false
}
