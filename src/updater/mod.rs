use serde::Deserialize;

pub const GITHUB_LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/SudhirDevOps1/VAANI-STUDIO-OFFLINE/releases/latest";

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

/// Compare two semver strings like "0.3.0" and "v0.4.0". Returns true if `latest > current`.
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
        .user_agent("VaaniStudio-Updater/0.4.0")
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
