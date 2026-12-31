use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::SampleFormat;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Local PCM audio playback supporting F32, I16, and U16 Windows WASAPI output devices + instant stop.
pub struct AudioPlayer {
    _stream: cpal::Stream,
    cursor: Arc<AtomicUsize>,
    stopped: Arc<AtomicBool>,
    total_samples: usize,
    sample_rate: u32,
}

impl AudioPlayer {
    pub fn play_pcm(pcm_16khz: Vec<f32>) -> anyhow::Result<Self> {
        Self::play_pcm_with_stop(pcm_16khz, Arc::new(AtomicBool::new(false)))
    }

    pub fn play_pcm_with_stop(
        pcm_16khz: Vec<f32>,
        stop_flag: Arc<AtomicBool>,
    ) -> anyhow::Result<Self> {
        if pcm_16khz.is_empty() {
            anyhow::bail!("Synthesized audio buffer was empty");
        }

        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| anyhow::anyhow!("No audio output device available"))?;
        let config = device.default_output_config()?;
        let out_rate = config.sample_rate().0;
        let out_channels = config.channels() as usize;
        let sample_format = config.sample_format();

        // Linear-interpolated upsampling from 16 kHz mono to output device sample rate
        let ratio = 16_000.0_f64 / out_rate as f64;
        let out_len = ((pcm_16khz.len() as f64) / ratio) as usize;
        let mut upsampled = Vec::with_capacity(out_len);
        let max_idx = pcm_16khz.len().saturating_sub(1);
        for i in 0..out_len {
            let pos = (i as f64) * ratio;
            let idx = (pos.floor() as usize).min(max_idx);
            let next = (idx + 1).min(max_idx);
            let frac = (pos - idx as f64) as f32;
            let s = pcm_16khz[idx] * (1.0 - frac) + pcm_16khz[next] * frac;
            upsampled.push(s.clamp(-1.0, 1.0));
        }

        let total_samples = upsampled.len();
        let cursor = Arc::new(AtomicUsize::new(0));
        let cursor_cb = Arc::clone(&cursor);
        let stop_cb = Arc::clone(&stop_flag);
        let samples = Arc::new(upsampled);
        let stream_cfg: cpal::StreamConfig = config.into();

        let stream = match sample_format {
            SampleFormat::F32 => device.build_output_stream(
                &stream_cfg,
                move |data: &mut [f32], _| {
                    if stop_cb.load(Ordering::Relaxed) {
                        data.fill(0.0);
                        cursor_cb.store(samples.len(), Ordering::Relaxed);
                        return;
                    }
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
                |err| tracing::warn!("Audio playback error (f32): {err}"),
                None,
            )?,
            SampleFormat::I16 => device.build_output_stream(
                &stream_cfg,
                move |data: &mut [i16], _| {
                    if stop_cb.load(Ordering::Relaxed) {
                        data.fill(0);
                        cursor_cb.store(samples.len(), Ordering::Relaxed);
                        return;
                    }
                    let mut idx = cursor_cb.load(Ordering::Relaxed);
                    for frame in data.chunks_mut(out_channels) {
                        let s = if idx < samples.len() {
                            idx += 1;
                            (samples[idx - 1] * i16::MAX as f32) as i16
                        } else {
                            0
                        };
                        for ch in frame.iter_mut() {
                            *ch = s;
                        }
                    }
                    cursor_cb.store(idx, Ordering::Relaxed);
                },
                |err| tracing::warn!("Audio playback error (i16): {err}"),
                None,
            )?,
            SampleFormat::U16 => device.build_output_stream(
                &stream_cfg,
                move |data: &mut [u16], _| {
                    if stop_cb.load(Ordering::Relaxed) {
                        data.fill(u16::MAX / 2);
                        cursor_cb.store(samples.len(), Ordering::Relaxed);
                        return;
                    }
                    let mut idx = cursor_cb.load(Ordering::Relaxed);
                    for frame in data.chunks_mut(out_channels) {
                        let s = if idx < samples.len() {
                            idx += 1;
                            (((samples[idx - 1] + 1.0) * 0.5) * u16::MAX as f32) as u16
                        } else {
                            u16::MAX / 2
                        };
                        for ch in frame.iter_mut() {
                            *ch = s;
                        }
                    }
                    cursor_cb.store(idx, Ordering::Relaxed);
                },
                |err| tracing::warn!("Audio playback error (u16): {err}"),
                None,
            )?,
            other => anyhow::bail!("Unsupported audio output sample format: {other:?}"),
        };

        stream.play()?;
        Ok(Self {
            _stream: stream,
            cursor,
            stopped: stop_flag,
            total_samples,
            sample_rate: out_rate,
        })
    }

    pub fn position_secs(&self) -> f32 {
        self.cursor.load(Ordering::Relaxed) as f32 / self.sample_rate as f32
    }

    pub fn is_finished(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
            || self.cursor.load(Ordering::Relaxed) >= self.total_samples
    }
}
