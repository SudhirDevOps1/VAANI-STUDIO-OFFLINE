use futures_util::StreamExt;
use serde::Deserialize;
use std::io::{Read, Write};
use std::path::PathBuf;

pub const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/SudhirDevOps1/VAANI-STUDIO-OFFLINE/releases/latest";
pub const TRUSTED_RELEASE_PREFIX: &str =
    "https://github.com/SudhirDevOps1/VAANI-STUDIO-OFFLINE/releases/download/";

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub release_url: String,
    pub installer_url: Option<String>,
    pub update_available: bool,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

/// Security guard: only auto-download & execute installers from our official GitHub Releases URL.
pub fn is_trusted_release_url(url: &str) -> bool {
    url.starts_with(TRUSTED_RELEASE_PREFIX) && url.ends_with(".exe")
}

/// Compare two semver strings like "0.6.0" and "v0.7.0". Returns true if `latest > current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let parse = |s: &str| -> (u32, u32, u32) {
        let clean = s.trim().trim_start_matches('v').trim_start_matches('V');
        let mut parts = clean.split('.').map(|p| {
            p.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse::<u32>()
                .unwrap_or(0)
        });
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    };
    parse(latest) > parse(current)
}

/// Check GitHub Releases for a newer Vaani Studio release (read-only, zero telemetry).
pub async fn check_for_updates(current_version: &str) -> anyhow::Result<UpdateInfo> {
    let client = reqwest::Client::builder()
        .user_agent("VaaniStudio-Updater/0.7.0")
        .timeout(std::time::Duration::from_secs(12))
        .build()?;

    let rel: GhRelease = client
        .get(GITHUB_LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let installer_url = rel
        .assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().contains("setup") && a.name.ends_with(".exe"))
        .map(|a| a.browser_download_url.clone());

    let latest_clean = rel.tag_name.trim_start_matches('v').to_string();
    let update_available = is_newer_version(current_version, &latest_clean);

    Ok(UpdateInfo {
        current_version: current_version.to_string(),
        latest_version: latest_clean,
        release_url: rel.html_url,
        installer_url,
        update_available,
    })
}

/// Download the official Windows Setup `.exe` directly inside Vaani Studio with live progress,
/// verify its PE `MZ` header, and return its path in `%TEMP%`.
pub async fn download_installer<F>(installer_url: &str, mut on_progress: F) -> anyhow::Result<PathBuf>
where
    F: FnMut(f32),
{
    if !is_trusted_release_url(installer_url) {
        anyhow::bail!("Refused to download untrusted installer URL");
    }

    let client = reqwest::Client::builder()
        .user_agent("VaaniStudio-Updater/0.7.0")
        .timeout(std::time::Duration::from_secs(300))
        .build()?;

    let resp = client.get(installer_url).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);

    let dest = std::env::temp_dir().join("VaaniStudio-Setup-Update.exe");
    let part = std::env::temp_dir().join("VaaniStudio-Setup-Update.exe.part");
    let mut file = std::fs::File::create(&part)?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;

    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        file.write_all(&bytes)?;
        downloaded += bytes.len() as u64;
        if total > 0 {
            on_progress((downloaded as f32 / total as f32).min(0.99));
        }
    }
    file.flush()?;
    drop(file);

    // Verify valid Windows PE executable header ("MZ") & reasonable size (> 1 MB)
    let meta = std::fs::metadata(&part)?;
    if meta.len() < 1_000_000 {
        let _ = std::fs::remove_file(&part);
        anyhow::bail!("Downloaded installer is unexpectedly small ({} bytes)", meta.len());
    }
    let mut magic = [0u8; 2];
    std::fs::File::open(&part)?.read_exact(&mut magic)?;
    if magic != *b"MZ" {
        let _ = std::fs::remove_file(&part);
        anyhow::bail!("Downloaded file is not a valid Windows executable");
    }

    if dest.exists() {
        let _ = std::fs::remove_file(&dest);
    }
    std::fs::rename(&part, &dest)?;
    on_progress(1.0);
    Ok(dest)
}

/// Launch the downloaded Inno Setup installer in quiet in-place upgrade mode.
pub fn launch_installer_silent(installer_path: &std::path::Path) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new(installer_path)
            .args(["/SILENT", "/CLOSEAPPLICATIONS", "/RESTARTAPPLICATIONS"])
            .spawn()?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = installer_path;
        anyhow::bail!("Silent Windows installer launch is only supported on Windows")
    }
}

/// Open a URL safely in the user's default browser on Windows.
pub fn open_url_in_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}
