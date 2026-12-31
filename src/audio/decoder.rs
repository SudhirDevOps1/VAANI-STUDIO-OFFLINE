use std::fs::File;
use std::path::Path;
use std::process::Command;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use tracing::{info, warn};

use crate::audio::resampler::{TARGET_SAMPLE_RATE, downmix_to_mono, resample_to_16khz};

/// Decoded audio ready for TinyASR (16 kHz mono f32) plus waveform overview.
#[derive(Debug, Clone)]
pub struct DecodedAudio {
    pub pcm_16khz: Vec<f32>,
    pub duration_secs: f32,
    pub original_sample_rate: u32,
    pub original_channels: usize,
    pub file_size_bytes: u64,
    pub waveform_peaks: Vec<f32>,
}

/// Check if optional `ffmpeg` CLI is available in PATH for exotic container fallback.
pub fn is_ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Decode WAV, MP3, FLAC, OGG, or M4A locally via pure-Rust Symphonia,
/// falling back to optional FFmpeg CLI if a container/codec is unsupported.
pub fn decode_audio_file(path: &Path) -> anyhow::Result<DecodedAudio> {
    let file_size_bytes = std::fs::metadata(path)?.len();
    match decode_with_symphonia(path, file_size_bytes) {
        Ok(decoded) => Ok(decoded),
        Err(sym_err) => {
            warn!("Symphonia decode failed for {}: {sym_err}. Trying optional FFmpeg fallback.", path.display());
            if is_ffmpeg_available() {
                decode_with_ffmpeg(path, file_size_bytes)
            } else {
                Err(sym_err)
            }
        }
    }
}

fn decode_with_symphonia(path: &Path, file_size_bytes: u64) -> anyhow::Result<DecodedAudio> {
    let file = File::open(path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe().format(
        &hint,
        mss,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    )?;

    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| anyhow::anyhow!("No playable audio track found in file"))?;
    let track_id = track.id;
    let codec_params = track.codec_params.clone();

    let src_rate = codec_params.sample_rate.unwrap_or(TARGET_SAMPLE_RATE);
    let src_channels = codec_params.channels.map(|c| c.count()).unwrap_or(1);

    let mut decoder =
        symphonia::default::get_codecs().make(&codec_params, &DecoderOptions::default())?;

    let mut mono_all: Vec<f32> = Vec::new();
    let mut sample_buf: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => return Err(anyhow::anyhow!("Audio packet read error: {e}")),
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(anyhow::anyhow!("Audio decode error: {e}")),
        };

        let spec = *decoded.spec();
        let ch = spec.channels.count();
        let buf = sample_buf.get_or_insert_with(|| {
            SampleBuffer::<f32>::new(decoded.capacity() as u64, spec)
        });
        buf.copy_interleaved_ref(decoded);
        let mono = downmix_to_mono(buf.samples(), ch);
        mono_all.extend_from_slice(&mono);
    }

    let pcm_16khz = resample_to_16khz(&mono_all, src_rate);
    let duration_secs = pcm_16khz.len() as f32 / TARGET_SAMPLE_RATE as f32;
    let waveform_peaks = compute_waveform_peaks(&pcm_16khz, 96);

    info!(
        file = %path.display(),
        duration_secs,
        src_rate,
        src_channels,
        "Decoded audio file via Symphonia"
    );

    Ok(DecodedAudio {
        pcm_16khz,
        duration_secs,
        original_sample_rate: src_rate,
        original_channels: src_channels,
        file_size_bytes,
        waveform_peaks,
    })
}

fn decode_with_ffmpeg(path: &Path, file_size_bytes: u64) -> anyhow::Result<DecodedAudio> {
    let output = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-i",
            path.to_str().unwrap_or_default(),
            "-ar",
            "16000",
            "-ac",
            "1",
            "-f",
            "f32le",
            "pipe:1",
        ])
        .output()?;

    if !output.status.success() {
        anyhow::bail!(
            "FFmpeg failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let pcm_16khz: Vec<f32> = output
        .stdout
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let duration_secs = pcm_16khz.len() as f32 / TARGET_SAMPLE_RATE as f32;
    let waveform_peaks = compute_waveform_peaks(&pcm_16khz, 96);

    Ok(DecodedAudio {
        pcm_16khz,
        duration_secs,
        original_sample_rate: TARGET_SAMPLE_RATE,
        original_channels: 1,
        file_size_bytes,
        waveform_peaks,
    })
}

fn compute_waveform_peaks(pcm: &[f32], bins: usize) -> Vec<f32> {
    if pcm.is_empty() || bins == 0 {
        return vec![0.0; bins];
    }
    let step = (pcm.len() / bins).max(1);
    (0..bins)
        .map(|i| {
            let start = i * step;
            let end = (start + step).min(pcm.len());
            if start >= end {
                0.0
            } else {
                pcm[start..end]
                    .iter()
                    .fold(0.0_f32, |acc, &v| acc.max(v.abs()))
            }
        })
        .collect()
}
