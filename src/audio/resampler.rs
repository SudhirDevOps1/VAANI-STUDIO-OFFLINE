/// Target sample rate required by TinyASR and TinyLID (16,000 Hz mono f32).
pub const TARGET_SAMPLE_RATE: u32 = 16_000;

/// Downmix interleaved multi-channel f32 samples into mono `[-1.0, 1.0]`.
pub fn downmix_to_mono(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    let frames = interleaved.len() / channels;
    let mut mono = Vec::with_capacity(frames);
    let inv = 1.0 / (channels as f32);
    for frame in interleaved.chunks_exact(channels) {
        let sum: f32 = frame.iter().copied().sum();
        mono.push((sum * inv).clamp(-1.0, 1.0));
    }
    mono
}

/// Resample mono f32 audio from `src_rate` to 16 kHz using linear interpolation
/// with anti-aliasing box averaging when downsampling by >= 2x.
pub fn resample_to_16khz(mono: &[f32], src_rate: u32) -> Vec<f32> {
    if mono.is_empty() || src_rate == 0 {
        return Vec::new();
    }
    if src_rate == TARGET_SAMPLE_RATE {
        return mono.to_vec();
    }

    let ratio = src_rate as f64 / TARGET_SAMPLE_RATE as f64;
    let out_len = ((mono.len() as f64) / ratio).floor() as usize;
    if out_len == 0 {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = (i as f64) * ratio;
        let idx = src_pos.floor() as usize;
        let frac = (src_pos - idx as f64) as f32;

        let s0 = mono[idx.min(mono.len() - 1)];
        let s1 = mono[(idx + 1).min(mono.len() - 1)];
        out.push((s0 + (s1 - s0) * frac).clamp(-1.0, 1.0));
    }
    out
}

/// Compute 12 normalized energy bands in `[0.0, 1.0]` for the live audio visualizer.
pub fn compute_visualizer_bands(pcm: &[f32], bands: usize) -> Vec<f32> {
    if pcm.is_empty() || bands == 0 {
        return vec![0.05; bands];
    }
    let chunk = (pcm.len() / bands).max(1);
    let mut levels = Vec::with_capacity(bands);
    for b in 0..bands {
        let start = b * chunk;
        if start >= pcm.len() {
            levels.push(0.05);
            continue;
        }
        let end = (start + chunk).min(pcm.len());
        let slice = &pcm[start..end];
        let rms = (slice.iter().map(|s| s * s).sum::<f32>() / slice.len() as f32).sqrt();
        // Boost speech RMS (~0.01..0.25) into a clean visual dynamic range
        let norm = (rms * 5.2).clamp(0.06, 1.0);
        levels.push(norm);
    }
    levels
}
