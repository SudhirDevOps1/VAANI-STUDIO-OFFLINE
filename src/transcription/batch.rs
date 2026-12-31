use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::asr::{LanguageDetector, RecognizedWord, TinyAsrEngine, TranscriptSegment, format_words};
use crate::asr::types::words_to_segments;
use crate::audio::decode_audio_file;

#[derive(Debug, Clone)]
pub struct BatchFileOutcome {
    pub file_name: String,
    pub format: String,
    pub language_code: String,
    pub duration_secs: f32,
    pub file_size_bytes: u64,
    pub original_sample_rate: u32,
    pub original_channels: usize,
    pub compute_ms: i64,
    pub transcript_text: String,
    pub words: Vec<RecognizedWord>,
    pub segments: Vec<TranscriptSegment>,
}

/// Decode an audio file locally and transcribe it offline via TinyASR.
pub fn transcribe_audio_file_job<F>(
    path: &Path,
    engine: &TinyAsrEngine,
    mut lid: Option<&mut LanguageDetector>,
    fallback_lang: &str,
    auto_detect: bool,
    cancel_flag: &Arc<AtomicBool>,
    mut on_progress: F,
) -> anyhow::Result<BatchFileOutcome>
where
    F: FnMut(f32),
{
    let t0 = Instant::now();
    on_progress(0.05);
    let decoded = decode_audio_file(path)?;
    on_progress(0.15);

    let mut chosen_lang = fallback_lang.to_string();
    if auto_detect {
        if let Some(ref mut detector) = lid {
            let langs = engine.languages();
            let refs: Vec<&str> = langs.iter().map(String::as_str).collect();
            if let Some((detected, _p)) = detector.detect(&decoded.pcm_16khz, &refs) {
                chosen_lang = detected;
            }
        }
    }

    let words = engine.transcribe_pcm_file(
        &chosen_lang,
        &decoded.pcm_16khz,
        |p| on_progress(0.15 + p * 0.85),
        || cancel_flag.load(Ordering::Relaxed),
    )?;

    let transcript_text = format_words(&words);
    let segments = words_to_segments(&words, 6.0);
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "audio".to_string());
    let format = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_uppercase())
        .unwrap_or_else(|| "AUDIO".to_string());

    Ok(BatchFileOutcome {
        file_name,
        format,
        language_code: chosen_lang,
        duration_secs: decoded.duration_secs,
        file_size_bytes: decoded.file_size_bytes,
        original_sample_rate: decoded.original_sample_rate,
        original_channels: decoded.original_channels,
        compute_ms: t0.elapsed().as_millis() as i64,
        transcript_text,
        words,
        segments,
    })
}
