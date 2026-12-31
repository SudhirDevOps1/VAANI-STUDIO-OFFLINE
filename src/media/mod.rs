use std::path::Path;
use std::process::Command;
use crate::audio::{decode_audio_file, is_ffmpeg_available};

/// Pure-Rust audio clip cutter & optional normalizer (works 100% offline WITHOUT FFmpeg!).
/// Decodes WAV/MP3/FLAC/OGG/M4A via Symphonia, trims `[start_secs, end_secs]`, applies gain/normalization,
/// and writes a clean 16 kHz mono 16-bit WAV ready for TinyASR or sharing.
pub fn cut_audio_clip(
    input_path: &Path,
    output_wav: &Path,
    start_secs: f32,
    end_secs: f32,
    normalize: bool,
) -> anyhow::Result<f32> {
    let decoded = decode_audio_file(input_path)?;
    let sr = 16_000usize;
    let total = decoded.pcm_16khz.len();
    if total == 0 {
        anyhow::bail!("Input audio is empty");
    }

    let s_idx = ((start_secs.max(0.0) * sr as f32).round() as usize).min(total);
    let e_idx = if end_secs <= start_secs {
        total
    } else {
        ((end_secs * sr as f32).round() as usize).min(total)
    };
    if e_idx <= s_idx {
        anyhow::bail!("Invalid clip range: end time must be greater than start time");
    }

    let mut clip = decoded.pcm_16khz[s_idx..e_idx].to_vec();

    if normalize {
        let peak = clip.iter().fold(0.0_f32, |m, &v| m.max(v.abs()));
        if peak > 1e-4 {
            let gain = (0.95 / peak).min(6.0);
            for s in &mut clip {
                *s = (*s * gain).clamp(-1.0, 1.0);
            }
        }
    }

    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: sr as u32,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(output_wav, spec)?;
    for &s in &clip {
        writer.write_sample((s.clamp(-1.0, 1.0) * 32767.0) as i16)?;
    }
    writer.finalize()?;

    Ok(clip.len() as f32 / sr as f32)
}

/// Extract audio track from any video file (MP4, MKV, MOV, WEBM, AVI) to 16 kHz mono WAV or MP3 via FFmpeg.
pub fn extract_audio_from_video(
    video_path: &Path,
    output_audio: &Path,
    start_secs: Option<f32>,
    end_secs: Option<f32>,
) -> anyhow::Result<()> {
    if !is_ffmpeg_available() {
        anyhow::bail!(
            "FFmpeg is required for video extraction (MP4/MKV/MOV). Install FFmpeg (`winget install Gyan.FFmpeg`) and restart Vaani Studio."
        );
    }

    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-y", "-v", "error"]);
    if let Some(s) = start_secs {
        if s > 0.0 {
            cmd.args(["-ss", &format!("{s:.2}")]);
        }
    }
    cmd.args(["-i", video_path.to_str().unwrap_or_default()]);
    if let (Some(s), Some(e)) = (start_secs, end_secs) {
        if e > s {
            cmd.args(["-t", &format!("{:.2}", e - s)]);
        }
    }
    cmd.args(["-vn"]); // strip video stream

    let ext = output_audio
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("wav")
        .to_ascii_lowercase();
    if ext == "wav" {
        cmd.args(["-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"]);
    }
    cmd.arg(output_audio);

    let out = cmd.output()?;
    if !out.status.success() {
        anyhow::bail!(
            "FFmpeg video-to-audio extraction failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(())
}
