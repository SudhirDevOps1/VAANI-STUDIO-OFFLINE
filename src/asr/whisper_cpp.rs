use futures_util::StreamExt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const WHISPER_RELEASES_LIST_API: &str =
    "https://api.github.com/repos/ggml-org/whisper.cpp/releases?per_page=10";
const WHISPER_VERIFIED_FALLBACK_URL: &str =
    "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip";

fn hide_window(cmd: &mut Command) -> &mut Command {
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Find `whisper-cli.exe` either in managed `engines/whisper/` (including nested Release/) or system PATH.
pub fn find_whisper_executable(data_dir: &Path) -> Option<PathBuf> {
    let dir = data_dir.join("engines").join("whisper");
    for candidate in [
        dir.join("whisper-cli.exe"),
        dir.join("Release").join("whisper-cli.exe"),
        dir.join("bin").join("whisper-cli.exe"),
        dir.join("main.exe"),
        dir.join("whisper-cli"),
    ] {
        if candidate.exists() {
            return Some(candidate);
        }
    }
    let mut cmd = Command::new("whisper-cli");
    hide_window(&mut cmd);
    if cmd.arg("--help").output().map(|o| o.status.success()).unwrap_or(false) {
        return Some(PathBuf::from("whisper-cli"));
    }
    None
}

pub fn is_whisper_cli_available(data_dir: &Path) -> bool {
    find_whisper_executable(data_dir).is_some()
}

/// 1-Click download & extract official Windows `whisper-bin-x64.zip` from `ggml-org/whisper.cpp`.
/// Scans the latest 10 releases (skipping source-only tags like v1.9.6) and falls back to verified `b5907`.
pub async fn install_whisper_windows_engine<F>(data_dir: &Path, mut on_progress: F) -> anyhow::Result<PathBuf>
where
    F: FnMut(f32),
{
    let engines_dir = data_dir.join("engines").join("whisper");
    std::fs::create_dir_all(&engines_dir)?;

    let client = reqwest::Client::builder()
        .user_agent("VaaniStudio/0.12.0")
        .timeout(std::time::Duration::from_secs(180))
        .build()?;

    let mut download_url = WHISPER_VERIFIED_FALLBACK_URL.to_string();
    if let Ok(resp) = client.get(WHISPER_RELEASES_LIST_API).send().await {
        if let Ok(releases) = resp.json::<Vec<serde_json::Value>>().await {
            'outer: for rel in releases {
                if let Some(assets) = rel["assets"].as_array() {
                    for a in assets {
                        if let (Some(name), Some(url)) = (a["name"].as_str(), a["browser_download_url"].as_str()) {
                            if name.eq_ignore_ascii_case("whisper-bin-x64.zip") {
                                download_url = url.to_string();
                                break 'outer;
                            }
                        }
                    }
                }
            }
        }
    }

    let zip_path = engines_dir.join("whisper-bin-x64.zip");
    let resp = client.get(&download_url).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);
    let mut f = std::fs::File::create(&zip_path)?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;

    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        f.write_all(&bytes)?;
        downloaded += bytes.len() as u64;
        if total > 0 {
            on_progress((downloaded as f32 / total as f32).min(0.92));
        }
    }
    f.flush()?;
    drop(f);

    on_progress(0.95);
    crate::models::manager::extract_zip(&zip_path, &engines_dir)?;
    let _ = std::fs::remove_file(&zip_path);
    on_progress(1.0);

    find_whisper_executable(data_dir)
        .ok_or_else(|| anyhow::anyhow!("Extracted whisper-bin-x64.zip but whisper-cli.exe was not found"))
}

/// Optional offline transcription using a downloaded Whisper.cpp GGML model (`ggml-*.bin`).
/// Automatically converts MP3/FLAC/OGG/M4A to 16 kHz mono WAV via Symphonia before running whisper-cli.
pub fn transcribe_with_whisper_cpp(
    data_dir: &Path,
    model_path: &Path,
    audio_path: &Path,
    lang_code: &str,
) -> anyhow::Result<String> {
    if !model_path.exists() {
        anyhow::bail!("Whisper.cpp model not installed. Download a Whisper.cpp pack in Model Manager.");
    }
    let bin = find_whisper_executable(data_dir).ok_or_else(|| {
        anyhow::anyhow!("Whisper.cpp engine not installed yet. Click 'Install Whisper.cpp Engine' first!")
    })?;

    let tmp_wav = data_dir.join("whisper_input_16k.wav");
    let decoded = crate::audio::decode_audio_file(audio_path)?;
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&tmp_wav, spec)?;
    for s in decoded.pcm_16khz {
        writer.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
    }
    writer.finalize()?;

    let mut cmd = Command::new(&bin);
    hide_window(&mut cmd);
    if let Some(parent) = bin.parent() {
        if parent.exists() {
            cmd.current_dir(parent);
        }
    }
    let out = cmd
        .args([
            "-m",
            model_path.to_str().unwrap_or_default(),
            "-f",
            tmp_wav.to_str().unwrap_or_default(),
            "-l",
            if lang_code.trim().is_empty() { "auto" } else { lang_code.trim() },
            "--no-timestamps",
        ])
        .output()?;

    let _ = std::fs::remove_file(&tmp_wav);

    if !out.status.success() {
        anyhow::bail!(
            "whisper-cli failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
