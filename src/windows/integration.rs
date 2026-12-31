use tracing::info;

/// Enable Per-Monitor V2 DPI awareness on Windows 10/11 for crisp Slint rendering.
pub fn enable_dpi_awareness() {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
        };
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        info!("Enabled Windows Per-Monitor V2 DPI awareness");
    }
}

/// Toggle Vaani Studio launch on Windows login via HKCU\Software\Microsoft\Windows\CurrentVersion\Run.
pub fn set_windows_startup(enabled: bool) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
            RegOpenKeyExW, RegSetValueExW,
        };
        use windows::core::PCWSTR;

        let subkey: Vec<u16> = OsStr::new("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let value_name: Vec<u16> = OsStr::new("VaaniStudio")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let mut hkey = HKEY::default();
        unsafe {
            let status = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                KEY_SET_VALUE,
                &mut hkey,
            );
            if status.is_err() {
                anyhow::bail!("Failed to open HKCU Run registry key: {status:?}");
            }

            if enabled {
                let exe = std::env::current_exe()?;
                let cmd = format!("\"{}\" --minimized", exe.display());
                let wide: Vec<u16> = OsStr::new(&cmd)
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect();
                let bytes = std::slice::from_raw_parts(
                    wide.as_ptr() as *const u8,
                    wide.len() * std::mem::size_of::<u16>(),
                );
                let _ = RegSetValueExW(hkey, PCWSTR(value_name.as_ptr()), Some(0), REG_SZ, Some(bytes));
            } else {
                let _ = RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr()));
            }
            let _ = RegCloseKey(hkey);
        }
        info!(enabled, "Updated Windows startup registry preference");
    }
    #[cfg(not(target_os = "windows"))]
    {
        info!(enabled, "Windows startup registry toggle is a no-op on non-Windows hosts");
    }
    Ok(())
}
