pub mod separator;

use std::path::{Path, PathBuf};
use std::process::Command;
use crate::audio::{decode_audio_file, is_ffmpeg_available};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn hide_window(cmd: &mut Command) -> &mut Command {
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Debug, Clone)]
pub struct MediaMetadata {
    pub file_name: String,
    pub is_video: bool,
    pub duration_secs: f32,
    pub duration_label: String,
    pub size_label: String,
    pub format_label: String,
    pub thumbnail_path: Option<PathBuf>,
}

pub fn format_mm_ss(secs: f32) -> String {
    let total = secs.max(0.0).round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn is_video_file(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str(),
        "mp4" | "mkv" | "mov" | "webm" | "avi" | "flv" | "wmv" | "m4v"
    )
}

/// Probe real duration, size, format, and (for video) extract a crisp 320px thumbnail PNG via FFmpeg.
pub fn probe_media_and_thumbnail(path: &Path, data_dir: &Path) -> MediaMetadata {
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "media".to_string());
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("MEDIA")
        .to_ascii_uppercase();
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let size_label = if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    };
    let is_video = is_video_file(path);

    let mut duration_secs = 0.0_f32;
    let mut thumbnail_path = None;

    if is_video && is_ffmpeg_available() {
        // Probe exact duration with ffprobe
        let mut fp = Command::new("ffprobe");
        hide_window(&mut fp);
        if let Ok(out) = fp
            .args([
                "-v", "error",
                "-show_entries", "format=duration",
                "-of", "default=noprint_wrappers=1:nokey=1",
                path.to_str().unwrap_or_default(),
            ])
            .output()
        {
            if out.status.success() {
                if let Ok(d) = String::from_utf8_lossy(&out.stdout).trim().parse::<f32>() {
                    duration_secs = d.max(0.0);
                }
            }
        }

        // Extract crisp 320px preview thumbnail PNG
        let thumb = data_dir.join("video_preview_thumb.png");
        let seek = if duration_secs > 3.0 { "00:00:02" } else { "00:00:00" };
        let mut cmd = Command::new("ffmpeg");
        hide_window(&mut cmd);
        let ok = cmd
            .args([
                "-y", "-v", "error",
                "-ss", seek,
                "-i", path.to_str().unwrap_or_default(),
                "-vframes", "1",
                "-vf", "scale=320:-1",
                thumb.to_str().unwrap_or_default(),
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok && thumb.exists() {
            thumbnail_path = Some(thumb);
        }
    } else if !is_video {
        if let Ok(dec) = decode_audio_file(path) {
            duration_secs = dec.duration_secs;
        }
    }

    let duration_label = if duration_secs > 0.0 {
        format_mm_ss(duration_secs)
    } else {
        "Unknown".to_string()
    };

    MediaMetadata {
        file_name,
        is_video,
        duration_secs,
        duration_label,
        size_label,
        format_label: ext,
        thumbnail_path,
    }
}

/// Pure-Rust audio clip cutter & optional normalizer (works 100% offline WITHOUT FFmpeg!).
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
    let e_idx = if end_secs <= 0.0 || end_secs <= start_secs {
        total
    } else {
        ((end_secs * sr as f32).round() as usize).min(total)
    };
    if e_idx <= s_idx {
        anyhow::bail!("Invalid clip range: end time must be greater than start time (or 0 for full audio)");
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

/// Extract FULL (or optionally trimmed) audio track from any video file (MP4, MKV, MOV, WEBM, AVI) via FFmpeg.
/// Never truncates unless `end_secs` is explicitly > `start_secs` and > 0.0.
pub fn extract_audio_from_video(
    video_path: &Path,
    output_audio: &Path,
    start_secs: Option<f32>,
    end_secs: Option<f32>,
) -> anyhow::Result<f32> {
    if !is_ffmpeg_available() {
        anyhow::bail!(
            "FFmpeg is required for video extraction (MP4/MKV/MOV). Install FFmpeg (`winget install Gyan.FFmpeg`) and restart Vaani Studio."
        );
    }

    let t0 = std::time::Instant::now();
    let mut cmd = Command::new("ffmpeg");
    hide_window(&mut cmd);
    cmd.args(["-y", "-v", "error"]);
    let s_val = start_secs.unwrap_or(0.0).max(0.0);
    if s_val > 0.0 {
        cmd.args(["-ss", &format!("{s_val:.2}")]);
    }
    cmd.args(["-i", video_path.to_str().unwrap_or_default()]);
    if let Some(e_val) = end_secs {
        if e_val > 0.0 && e_val > s_val {
            cmd.args(["-t", &format!("{:.2}", e_val - s_val)]);
        }
    }
    cmd.args(["-vn"]);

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
    Ok(t0.elapsed().as_secs_f32())
}

/// Open a video or audio file in the user's native Windows media player for full video playback.
pub fn open_in_system_player(path: &Path) {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("cmd");
        hide_window(&mut cmd);
        let _ = cmd
            .args(["/C", "start", "", path.to_str().unwrap_or_default()])
            .spawn();
    }
}
