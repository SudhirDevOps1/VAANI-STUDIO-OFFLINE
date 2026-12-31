use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use thiserror::Error;
use tracing::{info, warn};

use crate::asr::types::{RecognitionEvent, RecognizedWord};

#[derive(Debug, Error)]
pub enum AsrError {
    #[error("Required model not installed: {0}")]
    ModelNotInstalled(String),

    #[error("Failed to load TinyASR model: {0}")]
    LoadFailed(String),

    #[error("Language '{0}' is not supported by the loaded TinyASR pack (available: {1})")]
    UnsupportedLanguage(String, String),

    #[error("TinyASR session error: {0}")]
    SessionError(String),

    #[error("I/O error: {0}")]
    Io(String),
}

/// Wrapper around `tinyasr::Models` (read-only after load, shareable across sessions).
pub struct TinyAsrEngine {
    models: Arc<tinyasr::Models>,
    pack_id: String,
    threads: usize,
    beam: usize,
    low_cpu: bool,
}

impl TinyAsrEngine {
    /// Report the compiled TinyASR API version (expected: 10).
    pub fn api_version() -> u32 {
        tinyasr::version()
    }

    /// Load an uncompressed `.tzf` model and `silero_vad.onnx` via streaming disk loader
    /// (`tinyasr::Models::load_file`), plus optional `tinypar.tpar` paragraphing model.
    pub fn load_from_files(
        pack_id: impl Into<String>,
        asr_tzf_path: &Path,
        vad_onnx_path: &Path,
        tinypar_path: Option<&Path>,
        threads: usize,
        beam: usize,
        low_cpu: bool,
    ) -> Result<Self, AsrError> {
        if !asr_tzf_path.exists() {
            return Err(AsrError::ModelNotInstalled(format!(
                "ASR pack missing: {}",
                asr_tzf_path.display()
            )));
        }
        if !vad_onnx_path.exists() {
            return Err(AsrError::ModelNotInstalled(format!(
                "Silero VAD missing: {}",
                vad_onnx_path.display()
            )));
        }

        let mut models = tinyasr::Models::load_file(asr_tzf_path, vad_onnx_path)
            .map_err(|e| AsrError::LoadFailed(e.to_string()))?;

        if let Some(para) = tinypar_path {
            if para.exists() {
                if let Err(e) = models.set_para_file(Some(para)) {
                    warn!("Optional TinyPar paragraph model failed to load: {e}");
                }
            }
        }

        let clamped_threads = threads.clamp(1, 16);
        models.set_threads(clamped_threads);

        let pack_id = pack_id.into();
        info!(
            pack_id = %pack_id,
            langs = ?models.langs(),
            chunk_ms = models.chunk_ms(),
            threads = clamped_threads,
            "Loaded TinyASR model pack"
        );

        Ok(Self {
            models: Arc::new(models),
            pack_id,
            threads: clamped_threads,
            beam: if beam == 0 { tinyasr::DEFAULT_BEAM } else { beam },
            low_cpu,
        })
    }

    pub fn pack_id(&self) -> &str {
        &self.pack_id
    }

    pub fn languages(&self) -> Vec<String> {
        self.models.langs().into_iter().map(str::to_string).collect()
    }

    pub fn chunk_ms(&self) -> u32 {
        self.models.chunk_ms()
    }

    pub fn threads(&self) -> usize {
        self.threads
    }

    /// Create a live streaming recognition session for **exactly one** language code
    /// (enforced by TinyASR API v10).
    pub fn start_live_session(&self, lang_code: &str) -> Result<LiveSessionHandle<'_>, AsrError> {
        let start = Instant::now();
        let opts = tinyasr::Options {
            clock: Some(Box::new(move || start.elapsed().as_secs_f64())),
            decode_rtf: 0.1,
            beam: self.beam,
            low_cpu: self.low_cpu,
        };

        let session = tinyasr::Session::new(&self.models, lang_code, opts).map_err(|e| {
            let available = self.languages().join(", ");
            if e.contains("does not have") {
                AsrError::UnsupportedLanguage(lang_code.to_string(), available)
            } else {
                AsrError::SessionError(e)
            }
        })?;

        Ok(LiveSessionHandle { session })
    }

    /// Transcribe a recorded 16 kHz mono f32 buffer in bounded chunks using `tinyasr::Session`
    /// full-context second-pass decoding, reporting progress in `[0.0, 1.0]`.
    pub fn transcribe_pcm_file<F, C>(
        &self,
        lang_code: &str,
        pcm_16khz: &[f32],
        mut on_progress: F,
        is_cancelled: C,
    ) -> Result<Vec<RecognizedWord>, AsrError>
    where
        F: FnMut(f32),
        C: Fn() -> bool,
    {
        if pcm_16khz.is_empty() {
            return Ok(Vec::new());
        }

        let mut handle = self.start_live_session(lang_code)?;
        let chunk_samples = (tinyasr::SAMPLE_RATE as usize) / 4; // 250ms chunks for responsive cancellation
        let total = pcm_16khz.len();
        let mut committed: Vec<RecognizedWord> = Vec::new();
        let mut processed = 0usize;

        for chunk in pcm_16khz.chunks(chunk_samples) {
            if is_cancelled() {
                return Err(AsrError::SessionError("Transcription cancelled by user".into()));
            }
            for ev in handle.push(chunk) {
                match ev {
                    RecognitionEvent::Commit(words) => committed.extend(words),
                    RecognitionEvent::Replace(words) => committed = words,
                    _ => {}
                }
            }
            processed += chunk.len();
            on_progress((processed as f32 / total as f32).min(0.98));
        }

        for ev in handle.finish() {
            match ev {
                RecognitionEvent::Commit(words) => committed.extend(words),
                RecognitionEvent::Replace(words) => committed = words,
                _ => {}
            }
        }
        on_progress(1.0);
        Ok(committed)
    }
}

/// Active live streaming session handle.
pub struct LiveSessionHandle<'a> {
    session: tinyasr::Session<'a>,
}

impl<'a> LiveSessionHandle<'a> {
    /// Feed 16 kHz mono f32 PCM samples and return any emitted recognition events.
    pub fn push(&mut self, pcm_16khz: &[f32]) -> Vec<RecognitionEvent> {
        self.session
            .push(pcm_16khz)
            .into_iter()
            .map(convert_event)
            .collect()
    }

    /// Flush remaining buffered speech and finalize the utterance.
    pub fn finish(mut self) -> Vec<RecognitionEvent> {
        self.session
            .finish()
            .into_iter()
            .map(convert_event)
            .collect()
    }
}

fn convert_event(ev: tinyasr::Event) -> RecognitionEvent {
    match ev {
        tinyasr::Event::Commit(words) => {
            RecognitionEvent::Commit(words.into_iter().map(RecognizedWord::from).collect())
        }
        tinyasr::Event::Replace(words) => {
            RecognitionEvent::Replace(words.into_iter().map(RecognizedWord::from).collect())
        }
        tinyasr::Event::Partial { open, tail } => RecognitionEvent::Partial {
            open: open.into_iter().map(RecognizedWord::from).collect(),
            tail: tail.into_iter().map(RecognizedWord::from).collect(),
        },
        tinyasr::Event::Eou { at, p } => RecognitionEvent::EndOfUtterance {
            at_secs: at,
            probability: p,
        },
    }
}
