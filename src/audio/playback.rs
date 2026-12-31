use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Minimal local PCM audio playback for Audio Transcription Studio & Editor sync.
pub struct AudioPlayer {
    _stream: cpal::Stream,
    cursor: Arc<AtomicUsize>,
    total_samples: usize,
    sample_rate: u32,
}

impl AudioPlayer {
    pub fn play_pcm(pcm_16khz: Vec<f32>) -> anyhow::Result<Self> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| anyhow::anyhow!("No audio output device available"))?;
        let config = device.default_output_config()?;
        let out_rate = config.sample_rate().0;
        let out_channels = config.channels() as usize;

        // Upsample 16 kHz mono to output device rate for clean playback
        let ratio = 16_000.0_f64 / out_rate as f64;
        let out_len = ((pcm_16khz.len() as f64) / ratio) as usize;
        let mut upsampled = Vec::with_capacity(out_len);
        for i in 0..out_len {
            let pos = (i as f64) * ratio;
            let idx = (pos.floor() as usize).min(pcm_16khz.len().saturating_sub(1));
            upsampled.push(pcm_16khz[idx]);
        }

        let total_samples = upsampled.len();
        let cursor = Arc::new(AtomicUsize::new(0));
        let cursor_cb = Arc::clone(&cursor);
        let samples = Arc::new(upsampled);

        let stream_cfg: cpal::StreamConfig = config.into();
        let stream = device.build_output_stream(
            &stream_cfg,
            move |data: &mut [f32], _| {
                let mut idx = cursor_cb.load(Ordering::Relaxed);
                for frame in data.chunks_mut(out_channels) {
                    let s = if idx < samples.len() {
                        idx += 1;
                        samples[idx - 1]
                    } else {
                        0.0
                    };
                    for ch in frame.iter_mut() {
                        *ch = s;
                    }
                }
                cursor_cb.store(idx, Ordering::Relaxed);
            },
            |err| tracing::warn!("Audio playback error: {err}"),
            None,
        )?;

        stream.play()?;
        Ok(Self {
            _stream: stream,
            cursor,
            total_samples,
            sample_rate: out_rate,
        })
    }

    pub fn position_secs(&self) -> f32 {
        self.cursor.load(Ordering::Relaxed) as f32 / self.sample_rate as f32
    }

    pub fn is_finished(&self) -> bool {
        self.cursor.load(Ordering::Relaxed) >= self.total_samples
    }
}
