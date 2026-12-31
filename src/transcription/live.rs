use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tracing::{error, info};

use crate::asr::{LanguageDetector, RecognitionEvent, RecognizedWord, TinyAsrEngine, format_words};
use crate::audio::AudioCapture;

/// Updates streamed from the background live worker to the Slint UI thread.
#[derive(Debug, Clone)]
pub enum LiveUpdate {
    AudioLevels(Vec<f32>),
    DurationSecs(u64),
    LanguageDetected { code: String, probability: f32 },
    Transcript {
        committed: String,
        partial: String,
        words: Vec<RecognizedWord>,
    },
    Status(String),
    DeviceDisconnected(String),
    Finished {
        committed: String,
        words: Vec<RecognizedWord>,
        duration_secs: f64,
        language_code: String,
    },
    Error(String),
}

/// Manages a live microphone + TinyASR streaming session off the UI thread.
pub struct LiveVoiceWorker {
    stop_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    join_handle: Option<JoinHandle<()>>,
}

impl LiveVoiceWorker {
    pub fn start<F>(
        engine: Arc<TinyAsrEngine>,
        mut lid: Option<LanguageDetector>,
        initial_lang: String,
        auto_detect: bool,
        preferred_mic: Option<String>,
        mut on_update: F,
    ) -> anyhow::Result<Self>
    where
        F: FnMut(LiveUpdate) + Send + 'static,
    {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let pause_flag = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop_flag);
        let pause_bg = Arc::clone(&pause_flag);

        let join_handle = thread::Builder::new()
            .name("vaani-live-asr".into())
            .spawn(move || {
                let (capture, rx, mic_name) = match AudioCapture::start(preferred_mic.as_deref()) {
                    Ok(v) => v,
                    Err(e) => {
                        on_update(LiveUpdate::Error(format!("Microphone error: {e}")));
                        return;
                    }
                };

                on_update(LiveUpdate::Status(format!("Listening on {mic_name}...")));

                let mut active_lang = initial_lang.clone();
                let mut lid_buffer: Vec<f32> = Vec::new();
                let mut lid_resolved = !auto_detect || lid.is_none();

                let mut session = if lid_resolved {
                    match engine.start_live_session(&active_lang) {
                        Ok(s) => Some(s),
                        Err(e) => {
                            on_update(LiveUpdate::Error(e.to_string()));
                            capture.stop();
                            return;
                        }
                    }
                } else {
                    on_update(LiveUpdate::Status("Detecting spoken language via TinyLID...".into()));
                    None
                };

                let started_at = Instant::now();
                let mut last_tick = Instant::now();
                let mut committed_words: Vec<RecognizedWord> = Vec::new();

                while !stop_bg.load(Ordering::Relaxed) {
                    let is_paused = pause_bg.load(Ordering::Relaxed);
                    capture.set_paused(is_paused);

                    if capture.is_disconnected() {
                        on_update(LiveUpdate::DeviceDisconnected(
                            "Microphone disconnected. Please reconnect or choose another input in Audio Settings.".into(),
                        ));
                        break;
                    }

                    if last_tick.elapsed() >= Duration::from_millis(250) {
                        on_update(LiveUpdate::DurationSecs(started_at.elapsed().as_secs()));
                        last_tick = Instant::now();
                    }

                    match rx.recv_timeout(Duration::from_millis(50)) {
                        Ok(frame) => {
                            on_update(LiveUpdate::AudioLevels(frame.levels));
                            if is_paused || frame.pcm_16khz.is_empty() {
                                continue;
                            }

                            if !lid_resolved {
                                lid_buffer.extend_from_slice(&frame.pcm_16khz);
                                // Wait for ~1.5s of speech before running TinyLID once
                                if lid_buffer.len() >= 24_000 {
                                    if let Some(ref mut detector) = lid {
                                        let langs = engine.languages();
                                        let lang_refs: Vec<&str> = langs.iter().map(String::as_str).collect();
                                        if let Some((detected, prob)) = detector.detect(&lid_buffer, &lang_refs) {
                                            active_lang = detected.clone();
                                            on_update(LiveUpdate::LanguageDetected {
                                                code: detected,
                                                probability: prob,
                                            });
                                        }
                                    }
                                    match engine.start_live_session(&active_lang) {
                                        Ok(mut s) => {
                                            let evs = s.push(&lid_buffer);
                                            apply_events(evs, &mut committed_words, &mut on_update);
                                            session = Some(s);
                                            lid_buffer.clear();
                                            lid_resolved = true;
                                            on_update(LiveUpdate::Status(format!(
                                                "Transcribing ({active_lang})..."
                                            )));
                                        }
                                        Err(e) => {
                                            error!("Failed to start session after LID: {e}");
                                            on_update(LiveUpdate::Error(e.to_string()));
                                            break;
                                        }
                                    }
                                }
                                continue;
                            }

                            if let Some(ref mut s) = session {
                                let events = s.push(&frame.pcm_16khz);
                                apply_events(events, &mut committed_words, &mut on_update);
                            }
                        }
                        Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                        Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
                    }
                }

                // Graceful flush & finish
                capture.stop();
                if let Some(s) = session {
                    on_update(LiveUpdate::Status("Finalizing transcript...".into()));
                    let final_events = s.finish();
                    apply_events(final_events, &mut committed_words, &mut on_update);
                }

                let final_text = format_words(&committed_words);
                info!(words = committed_words.len(), lang = %active_lang, "Live ASR session finished");
                on_update(LiveUpdate::Finished {
                    committed: final_text,
                    words: committed_words,
                    duration_secs: started_at.elapsed().as_secs_f64(),
                    language_code: active_lang,
                });
            })?;

        Ok(Self {
            stop_flag,
            pause_flag,
            join_handle: Some(join_handle),
        })
    }

    pub fn set_paused(&self, paused: bool) {
        self.pause_flag.store(paused, Ordering::SeqCst);
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(h) = self.join_handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for LiveVoiceWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn apply_events<F: FnMut(LiveUpdate)>(
    events: Vec<RecognitionEvent>,
    committed_words: &mut Vec<RecognizedWord>,
    on_update: &mut F,
) {
    let mut partial_text = String::new();
    let mut changed = false;

    for ev in events {
        match ev {
            RecognitionEvent::Commit(words) => {
                committed_words.extend(words);
                changed = true;
            }
            RecognitionEvent::Replace(words) => {
                *committed_words = words;
                changed = true;
            }
            RecognitionEvent::Partial { open, tail } => {
                let mut combined = open;
                combined.extend(tail);
                partial_text = format_words(&combined);
                changed = true;
            }
            RecognitionEvent::EndOfUtterance { .. } => {}
        }
    }

    if changed {
        on_update(LiveUpdate::Transcript {
            committed: format_words(committed_words),
            partial: partial_text,
            words: committed_words.clone(),
        });
    }
}
