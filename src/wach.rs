//! Hält den Rechner wach, solange die Freigabe läuft. Der Bildschirm darf trotzdem ausgehen.

pub struct Wach {
    #[cfg(target_os = "macos")]
    kind: Option<std::process::Child>,
}

impl Wach {
    /// Muss im selben Faden erzeugt und freigegeben werden (Windows merkt sich den Faden).
    pub fn an() -> Self {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Power::*;
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
        }
        Self {
            #[cfg(target_os = "macos")]
            kind: std::process::Command::new("/usr/bin/caffeinate")
                .args(["-i", "-w", &std::process::id().to_string()])
                .spawn()
                .ok(),
        }
    }
}

impl Drop for Wach {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Power::*;
            SetThreadExecutionState(ES_CONTINUOUS);
        }
        #[cfg(target_os = "macos")]
        if let Some(mut k) = self.kind.take() {
            let _ = k.kill();
            let _ = k.wait();
        }
    }
}
