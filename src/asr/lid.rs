use std::path::Path;
use crate::asr::AsrError;

/// Spoken Language Identification powered by TinyLID (`tinyasr::lid::Model`)
/// with Silero VAD filtering so music, silence, and background noise are ignored.
pub struct LanguageDetector {
    model: tinyasr::lid::Model,
}

impl LanguageDetector {
    /// Load uncompressed `tinylid.bin` and attach uncompressed `silero_vad.onnx`.
    pub fn load(tinylid_path: &Path, vad_path: &Path) -> Result<Self, AsrError> {
        if !tinylid_path.exists() {
            return Err(AsrError::ModelNotInstalled(format!(
                "TinyLID model not found at {}",
                tinylid_path.display()
            )));
        }
        if !vad_path.exists() {
            return Err(AsrError::ModelNotInstalled(format!(
                "Silero VAD model not found at {}",
                vad_path.display()
            )));
        }

        let lid_bytes = std::fs::read(tinylid_path)
            .map_err(|e| AsrError::Io(format!("Failed to read tinylid.bin: {e}")))?;
        let vad_bytes = std::fs::read(vad_path)
            .map_err(|e| AsrError::Io(format!("Failed to read silero_vad.onnx: {e}")))?;

        let mut model = tinyasr::lid::Model::from_bytes(&lid_bytes)
            .map_err(|e| AsrError::LoadFailed(format!("TinyLID parse error: {e}")))?;
        model
            .set_vad(&vad_bytes)
            .map_err(|e| AsrError::LoadFailed(format!("TinyLID VAD attach error: {e}")))?;

        Ok(Self { model })
    }

    /// Detect the spoken language from 16 kHz mono f32 PCM restricted to `candidate_langs`.
    /// Returns `Some((language_code, probability))` when speech is detected.
    pub fn detect(&mut self, pcm_16khz: &[f32], candidate_langs: &[&str]) -> Option<(String, f32)> {
        if pcm_16khz.is_empty() || candidate_langs.is_empty() {
            return None;
        }
        self.model.detect(pcm_16khz, candidate_langs)
    }
}
