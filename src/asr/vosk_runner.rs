use std::path::Path;
use std::process::Command;

/// Optional offline transcription using a downloaded Vosk Hindi/Indian-English model folder
/// via `vosk-transcriber` CLI (installable via `pip install vosk`).
pub fn transcribe_with_vosk(model_dir: &Path, audio_path: &Path) -> anyhow::Result<String> {
    if !model_dir.is_dir() {
        anyhow::bail!("Vosk model not installed. Download Vosk Hindi or Indian English in Model Manager.");
    }
    let out = Command::new("vosk-transcriber")
        .args([
            "-m",
            model_dir.to_str().unwrap_or_default(),
            "-i",
            audio_path.to_str().unwrap_or_default(),
        ])
        .output()
        .map_err(|_| {
            anyhow::anyhow!(
                "vosk-transcriber not found in PATH. Install via `pip install vosk` (https://alphacephei.com/vosk/)."
            )
        })?;
    if !out.status.success() {
        anyhow::bail!("vosk-transcriber failed: {}", String::from_utf8_lossy(&out.stderr));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
