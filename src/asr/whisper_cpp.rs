use std::path::Path;
use std::process::Command;

/// Check if `whisper-cli` (from ggml-org/whisper.cpp) is available in PATH.
pub fn is_whisper_cli_available() -> bool {
    Command::new("whisper-cli")
        .arg("--help")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Optional offline transcription using a downloaded Whisper.cpp GGML model (`ggml-*.bin`).
pub fn transcribe_with_whisper_cpp(
    model_path: &Path,
    audio_path: &Path,
    lang_code: &str,
) -> anyhow::Result<String> {
    if !model_path.exists() {
        anyhow::bail!("Whisper.cpp model not installed. Download a Whisper.cpp pack in Model Manager.");
    }
    if !is_whisper_cli_available() {
        anyhow::bail!(
            "whisper-cli.exe not found in PATH. Download Windows binary from https://github.com/ggml-org/whisper.cpp/releases"
        );
    }

    let out = Command::new("whisper-cli")
        .args([
            "-m",
            model_path.to_str().unwrap_or_default(),
            "-f",
            audio_path.to_str().unwrap_or_default(),
            "-l",
            if lang_code.trim().is_empty() { "auto" } else { lang_code.trim() },
            "--no-timestamps",
        ])
        .output()?;

    if !out.status.success() {
        anyhow::bail!(
            "whisper-cli failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
