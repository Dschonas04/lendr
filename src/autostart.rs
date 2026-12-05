//! Start beim Anmelden: Windows über den Run-Schlüssel des Benutzers, macOS über einen
//! LaunchAgent. Beides ohne Administratorrechte und jederzeit in der App abschaltbar.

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
        run.set_value("Lendr", &format!("\"{}\" {SCHALTER}", exe.display()))
            .map_err(|e| e.to_string())
    } else {
        match run.delete_value("Lendr") {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

#[cfg(target_os = "macos")]
pub fn setzen(an: bool) -> Result<(), String> {
    let datei = dirs::home_dir()
        .ok_or("Kein Benutzerordner")?
        .join("Library/LaunchAgents/io.github.dschonas04.lendr.plist");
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
  <key>Label</key><string>io.github.dschonas04.lendr</string>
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

#[cfg(not(any(windows, target_os = "macos")))]
pub fn setzen(_an: bool) -> Result<(), String> {
    Err("Autostart gibt es nur unter Windows und macOS".into())
}

pub fn ist_hintergrund_start() -> bool {
    std::env::args().any(|a| a == SCHALTER)
}
