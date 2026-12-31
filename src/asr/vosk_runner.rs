use std::path::Path;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Optional offline transcription using a downloaded Vosk Hindi/Indian-English model folder
/// via `vosk-transcriber` CLI (installable via `pip install vosk`).
/// Automatically converts MP3/FLAC/OGG/M4A to 16 kHz mono WAV via Symphonia before running Vosk.
pub fn transcribe_with_vosk(data_dir: &Path, model_dir: &Path, audio_path: &Path) -> anyhow::Result<String> {
    if !model_dir.is_dir() {
        anyhow::bail!("Vosk model not installed. Download Vosk Hindi or Indian English in Model Manager.");
    }

    let tmp_wav = data_dir.join("vosk_input_16k.wav");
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

    let mut cmd = Command::new("vosk-transcriber");
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd
        .args([
            "-m",
            model_dir.to_str().unwrap_or_default(),
            "-i",
            tmp_wav.to_str().unwrap_or_default(),
        ])
        .output()
        .map_err(|_| {
            anyhow::anyhow!(
                "vosk-transcriber not found in PATH. Install once via `pip install vosk` (https://alphacephei.com/vosk/)."
            )
        })?;
    let _ = std::fs::remove_file(&tmp_wav);

    if !out.status.success() {
        anyhow::bail!("vosk-transcriber failed: {}", String::from_utf8_lossy(&out.stderr));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
