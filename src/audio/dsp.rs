use std::path::Path;

/// Pure-Rust offline Studio Vocal Mastering presets (zero external dependencies).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VocalPreset {
    /// Raw unmodified audio.
    Natural = 0,
    /// Warm podcast / YouTube voiceover: 80Hz rumble removal, warm low-mid body, gentle vocal compression, -1 dBFS normalization.
    PodcastWarm = 1,
    /// Crisp Reels / Shorts voiceover: de-muddy + vocal presence brilliance + punchy broadcast loudness.
    StudioCrisp = 2,
    /// Deep radio announcer voice: rich bass boost + broadcast dynamics + peak limiter.
    RadioDeep = 3,
}

impl VocalPreset {
    pub fn from_id(id: i32) -> Self {
        match id {
            1 => Self::PodcastWarm,
            2 => Self::StudioCrisp,
            3 => Self::RadioDeep,
            _ => Self::Natural,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Natural => "Natural (Off)",
            Self::PodcastWarm => "Podcast / YouTube Warm",
            Self::StudioCrisp => "Studio Crisp / Reels",
            Self::RadioDeep => "Radio Deep Voice",
        }
    }
}

/// Simple 2nd-order biquad IIR filter for studio EQ (high-pass, low-shelf, high-shelf, peaking).
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    fn high_pass(sample_rate: f32, freq: f32, q: f32) -> Self {
        let w0 = 2.0 * std::f32::consts::PI * freq / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 + cos_w0) * 0.5) / a0,
            b1: (-(1.0 + cos_w0)) / a0,
            b2: ((1.0 + cos_w0) * 0.5) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    fn peaking(sample_rate: f32, freq: f32, q: f32, gain_db: f32) -> Self {
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * freq / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q);
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cos_w0) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha / a) / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Remove leading and trailing dead silence while preserving 80ms natural breathing padding.
pub fn trim_silence(pcm: &[f32], sample_rate: u32, threshold: f32) -> Vec<f32> {
    if pcm.is_empty() {
        return Vec::new();
    }
    let pad = (sample_rate as f32 * 0.08) as usize;
    let first = pcm.iter().position(|s| s.abs() > threshold);
    let last = pcm.iter().rposition(|s| s.abs() > threshold);
    match (first, last) {
        (Some(f), Some(l)) if f <= l => {
            let start = f.saturating_sub(pad);
            let end = (l + pad).min(pcm.len());
            pcm[start..end].to_vec()
        }
        _ => pcm.to_vec(),
    }
}

/// Apply pure-Rust Studio Vocal Mastering chain (EQ + Soft Compressor + Peak Normalization & Limiter).
pub fn apply_vocal_mastering(pcm: &mut [f32], sample_rate: u32, preset: VocalPreset) {
    if pcm.is_empty() || preset == VocalPreset::Natural {
        return;
    }
    let sr = sample_rate as f32;

    // 1. High-pass filter to kill fan/AC/mic rumble below 80-95 Hz
    let hp_freq = match preset {
        VocalPreset::PodcastWarm => 80.0,
        VocalPreset::StudioCrisp => 100.0,
        VocalPreset::RadioDeep => 65.0,
        VocalPreset::Natural => 80.0,
    };
    let mut hp = Biquad::high_pass(sr, hp_freq, 0.707);

    // 2. Sculpted vocal EQ (warmth + presence brilliance)
    let (low_freq, low_gain, pres_freq, pres_gain) = match preset {
        VocalPreset::PodcastWarm => (180.0, 2.8, 3200.0, 2.4),
        VocalPreset::StudioCrisp => (240.0, -1.8, 3800.0, 4.2),
        VocalPreset::RadioDeep => (140.0, 5.2, 2600.0, 2.0),
        VocalPreset::Natural => (200.0, 0.0, 3000.0, 0.0),
    };
    let mut eq_low = Biquad::peaking(sr, low_freq, 0.9, low_gain);
    let mut eq_pres = Biquad::peaking(sr, pres_freq, 1.1, pres_gain);

    // 3. Soft-knee RMS envelope compressor for broadcast-consistent vocal loudness
    let (threshold, ratio, makeup) = match preset {
        VocalPreset::PodcastWarm => (0.22_f32, 2.6_f32, 1.35_f32),
        VocalPreset::StudioCrisp => (0.18_f32, 3.2_f32, 1.55_f32),
        VocalPreset::RadioDeep => (0.16_f32, 3.8_f32, 1.65_f32),
        VocalPreset::Natural => (1.0, 1.0, 1.0),
    };
    let mut env = 0.0_f32;
    let attack = (-1.0 / (0.008 * sr)).exp();
    let release = (-1.0 / (0.120 * sr)).exp();

    for sample in pcm.iter_mut() {
        let mut s = hp.process(*sample);
        s = eq_low.process(s);
        s = eq_pres.process(s);

        let level = s.abs();
        env = if level > env {
            attack * env + (1.0 - attack) * level
        } else {
            release * env + (1.0 - release) * level
        };

        let gain = if env > threshold {
            let over = env / threshold;
            let compressed = over.powf(1.0 / ratio - 1.0);
            compressed * makeup
        } else {
            makeup
        };

        // Soft tanh limiter prevents digital clipping while keeping analog warmth
        *sample = (s * gain).tanh();
    }

    // 4. Peak-normalize cleanly to -0.8 dBFS (0.91)
    let peak = pcm.iter().fold(0.0_f32, |acc, &x| acc.max(x.abs()));
    if peak > 1e-4 {
        let norm = 0.91 / peak;
        for sample in pcm.iter_mut() {
            *sample = (*sample * norm).clamp(-0.98, 0.98);
        }
    }
}

/// Master any audio file (WAV/MP3/FLAC/OGG/M4A) offline using pure-Rust Studio DSP and write 16-bit WAV.
pub fn master_audio_file_to_wav(
    input_path: &Path,
    output_wav: &Path,
    preset: VocalPreset,
    do_trim_silence: bool,
) -> anyhow::Result<f32> {
    let decoded = crate::audio::decode_audio_file(input_path)?;
    let mut pcm = if do_trim_silence {
        trim_silence(&decoded.pcm_16khz, 16_000, 0.012)
    } else {
        decoded.pcm_16khz
    };
    apply_vocal_mastering(&mut pcm, 16_000, preset);

    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(output_wav, spec)?;
    for &s in &pcm {
        writer.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
    }
    writer.finalize()?;
    Ok(pcm.len() as f32 / 16_000.0)
}
