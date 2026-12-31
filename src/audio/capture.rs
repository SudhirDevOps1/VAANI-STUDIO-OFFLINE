use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender, bounded};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::{error, info, warn};

use crate::audio::resampler::{compute_visualizer_bands, downmix_to_mono, resample_to_16khz};

/// Metadata for an available input microphone device.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub is_default: bool,
}

/// A bounded chunk of 16 kHz mono f32 audio + precomputed equalizer levels.
#[derive(Debug, Clone)]
pub struct AudioFrame {
    pub pcm_16khz: Vec<f32>,
    pub levels: Vec<f32>,
}

/// Live microphone capture backed by CPAL (WASAPI on Windows).
///
/// Uses a bounded channel (`capacity = 64`) so slow inference can never cause
/// unbounded RAM growth, and surfaces device disconnection errors cleanly.
pub struct AudioCapture {
    stream: cpal::Stream,
    paused: Arc<AtomicBool>,
    disconnected: Arc<AtomicBool>,
}

impl AudioCapture {
    /// Enumerate all available input audio devices on the host.
    pub fn list_input_devices() -> Vec<AudioDeviceInfo> {
        let host = cpal::default_host();
        let default_name = host
            .default_input_device()
            .and_then(|d| d.name().ok())
            .unwrap_or_default();

        let mut list = Vec::new();
        if let Ok(devices) = host.input_devices() {
            for (idx, dev) in devices.enumerate() {
                let name = dev.name().unwrap_or_else(|_| format!("Microphone {}", idx + 1));
                let cfg = dev.default_input_config().ok();
                let sample_rate = cfg.as_ref().map(|c| c.sample_rate().0).unwrap_or(48_000);
                let channels = cfg.as_ref().map(|c| c.channels()).unwrap_or(1);
                let is_default = !default_name.is_empty() && name == default_name;
                list.push(AudioDeviceInfo {
                    id: format!("mic-{idx}"),
                    name,
                    sample_rate,
                    channels,
                    is_default,
                });
            }
        }
        list
    }

    /// Start capturing audio from the requested device name (or system default if `None`).
    pub fn start(
        preferred_device_name: Option<&str>,
    ) -> anyhow::Result<(Self, Receiver<AudioFrame>, String)> {
        let host = cpal::default_host();
        let device = if let Some(target) = preferred_device_name {
            host.input_devices()?
                .find(|d| d.name().map(|n| n == target).unwrap_or(false))
                .or_else(|| host.default_input_device())
        } else {
            host.default_input_device()
        }
        .ok_or_else(|| anyhow::anyhow!("No input microphone detected on this system"))?;

        let device_name = device
            .name()
            .unwrap_or_else(|_| "Default Microphone".to_string());
        let supported_config = device.default_input_config()?;
        let sample_rate = supported_config.sample_rate().0;
        let channels = supported_config.channels() as usize;
        let sample_format = supported_config.sample_format();
        let config: cpal::StreamConfig = supported_config.into();

        // Bounded queue prevents memory blowup on slow CPU-only laptops
        let (tx, rx): (Sender<AudioFrame>, Receiver<AudioFrame>) = bounded(64);
        let paused = Arc::new(AtomicBool::new(false));
        let disconnected = Arc::new(AtomicBool::new(false));

        let paused_cb = Arc::clone(&paused);
        let disc_cb = Arc::clone(&disconnected);

        let err_fn = move |err: cpal::StreamError| {
            error!("Microphone stream error (device may have disconnected): {err}");
            disc_cb.store(true, Ordering::SeqCst);
        };

        let stream = match sample_format {
            cpal::SampleFormat::F32 => device.build_input_stream(
                &config,
                move |data: &[f32], _| {
                    if paused_cb.load(Ordering::Relaxed) {
                        return;
                    }
                    push_samples(&tx, data, channels, sample_rate);
                },
                err_fn,
                None,
            )?,
            cpal::SampleFormat::I16 => device.build_input_stream(
                &config,
                move |data: &[i16], _| {
                    if paused_cb.load(Ordering::Relaxed) {
                        return;
                    }
                    let floats: Vec<f32> = data.iter().map(|&s| s as f32 / 32768.0).collect();
                    push_samples(&tx, &floats, channels, sample_rate);
                },
                err_fn,
                None,
            )?,
            cpal::SampleFormat::U16 => device.build_input_stream(
                &config,
                move |data: &[u16], _| {
                    if paused_cb.load(Ordering::Relaxed) {
                        return;
                    }
                    let floats: Vec<f32> = data
                        .iter()
                        .map(|&s| (s as f32 - 32768.0) / 32768.0)
                        .collect();
                    push_samples(&tx, &floats, channels, sample_rate);
                },
                err_fn,
                None,
            )?,
            other => anyhow::bail!("Unsupported microphone sample format: {other:?}"),
        };

        stream.play()?;
        info!(device = %device_name, sample_rate, channels, "Started CPAL microphone capture");

        Ok((
            Self {
                stream,
                paused,
                disconnected,
            },
            rx,
            device_name,
        ))
    }

    pub fn set_paused(&self, is_paused: bool) {
        self.paused.store(is_paused, Ordering::SeqCst);
    }

    pub fn is_disconnected(&self) -> bool {
        self.disconnected.load(Ordering::SeqCst)
    }

    pub fn stop(self) {
        drop(self.stream);
    }
}

fn push_samples(tx: &Sender<AudioFrame>, interleaved: &[f32], channels: usize, sample_rate: u32) {
    let mono = downmix_to_mono(interleaved, channels);
    let pcm_16khz = resample_to_16khz(&mono, sample_rate);
    let levels = compute_visualizer_bands(&pcm_16khz, 12);
    if tx.try_send(AudioFrame { pcm_16khz, levels }).is_err() {
        warn!("Audio ring channel full; dropping frame to protect bounded memory");
    }
}
