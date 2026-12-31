/// System tray handle placeholder for non-Windows targets, backed by `tray-icon` on Windows.
pub struct TrayHandle {
    #[cfg(target_os = "windows")]
    _tray: Option<tray_icon::TrayIcon>,
}

impl TrayHandle {
    pub fn initialize() -> Self {
        #[cfg(target_os = "windows")]
        {
            use tray_icon::TrayIconBuilder;
            let tray = TrayIconBuilder::new()
                .with_tooltip("Vaani Studio — Offline AI Speech Recognition")
                .build()
                .ok();
            Self { _tray: tray }
        }
        #[cfg(not(target_os = "windows"))]
        {
            Self {}
        }
    }
}
