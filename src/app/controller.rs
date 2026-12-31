use chrono::Utc;
use directories::ProjectDirs;
use parking_lot::Mutex;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

use crate::asr::{LanguageDetector, RecognizedWord, TinyAsrEngine, types::words_to_segments};
use crate::audio::{AudioCapture, is_ffmpeg_available};
use crate::database::{Database, ProcessingSessionRecord, TranscriptionRecord};
use crate::export::{ExportFormat, write_export_file};
use crate::language::{find_language, pack_for_language, verified_languages};
use crate::models::{ModelManager, official_model_catalog};
use crate::settings::AppSettings;
use crate::transcription::LiveVoiceWorker;

/// Shared application backend state accessed safely from Slint UI callbacks and Tokio tasks.
pub struct AppBackend {
    pub data_dir: PathBuf,
    pub db: Arc<Database>,
    pub model_manager: Arc<ModelManager>,
    pub settings: Mutex<AppSettings>,
    pub active_engine: Mutex<Option<Arc<TinyAsrEngine>>>,
    pub live_worker: Mutex<Option<LiveVoiceWorker>>,
    pub live_words: Mutex<Vec<RecognizedWord>>,
    pub live_duration_secs: Mutex<f64>,
    pub batch_cancel: Arc<AtomicBool>,
    pub active_editor_id: Mutex<Option<String>>,
    pub editor_history: Mutex<crate::app::EditorHistory>,
}

impl AppBackend {
    pub fn initialize() -> anyhow::Result<Arc<Self>> {
        let proj = ProjectDirs::from("com", "VaaniStudio", "VaaniStudio")
            .ok_or_else(|| anyhow::anyhow!("Could not resolve Windows AppData directory"))?;
        let data_dir = proj.data_local_dir().to_path_buf();
        std::fs::create_dir_all(&data_dir)?;

        let db = Arc::new(Database::open(&data_dir.join("vaani_studio.db"))?);
        let model_manager = Arc::new(ModelManager::new(data_dir.join("models"))?);
        let settings = AppSettings::load(&db);

        let backend = Arc::new(Self {
            data_dir,
            db,
            model_manager,
            settings: Mutex::new(settings),
            active_engine: Mutex::new(None),
            live_worker: Mutex::new(None),
            live_words: Mutex::new(Vec::new()),
            live_duration_secs: Mutex::new(0.0),
            batch_cancel: Arc::new(AtomicBool::new(false)),
            active_editor_id: Mutex::new(None),
            editor_history: Mutex::new(crate::app::EditorHistory::new(50)),
        });

        // Attempt to load the active language's pack if already installed locally (never auto-downloads!)
        let lang = backend.settings.lock().active_language_code.clone();
        let _ = backend.ensure_engine_for_language(&lang);

        Ok(backend)
    }

    pub fn ensure_engine_for_language(&self, lang_code: &str) -> anyhow::Result<Arc<TinyAsrEngine>> {
        let pack_id = pack_for_language(lang_code)
            .ok_or_else(|| anyhow::anyhow!("Language '{lang_code}' is not in verified TinyASR registry"))?;

        if let Some(existing) = self.active_engine.lock().as_ref() {
            if existing.pack_id() == pack_id {
                return Ok(Arc::clone(existing));
            }
        }

        let item = crate::models::find_catalog_item(pack_id)
            .ok_or_else(|| anyhow::anyhow!("Model pack '{pack_id}' missing from catalog"))?;
        let asr_path = self.model_manager.local_path(item);
        let vad_path = self.model_manager.vad_path();
        let cfg = self.settings.lock().clone();
        let para_path = if cfg.enable_paragraphing && self.model_manager.tinypar_path().exists() {
            Some(self.model_manager.tinypar_path())
        } else {
            None
        };

        let engine = Arc::new(TinyAsrEngine::load_from_files(
            pack_id,
            &asr_path,
            &vad_path,
            para_path.as_deref(),
            cfg.worker_threads,
            cfg.beam_width,
            cfg.low_cpu_mode,
        )?);

        *self.active_engine.lock() = Some(Arc::clone(&engine));
        Ok(engine)
    }

    pub fn try_load_lid(&self) -> Option<LanguageDetector> {
        let lid = self.model_manager.tinylid_path();
        let vad = self.model_manager.vad_path();
        LanguageDetector::load(&lid, &vad).ok()
    }

    pub fn save_live_record(
        &self,
        text: &str,
        words: &[RecognizedWord],
        duration_secs: f64,
        lang_code: &str,
    ) -> anyhow::Result<TranscriptionRecord> {
        let lang_name = find_language(lang_code)
            .map(|l| l.name)
            .unwrap_or("Unknown")
            .to_string();
        let word_count = text.split_whitespace().count() as i64;
        let wpm = if duration_secs > 1.0 {
            (word_count as f64) / (duration_secs / 60.0)
        } else {
            0.0
        };
        let segments = words_to_segments(words, 6.0);
        let now = Utc::now().to_rfc3339();
        let pack_id = pack_for_language(lang_code).unwrap_or("").to_string();

        let rec = TranscriptionRecord {
            id: Uuid::new_v4().to_string(),
            title: format!("Live Dictation ({})", Utc::now().format("%Y-%m-%d %H:%M")),
            transcript_text: text.to_string(),
            segments_json: serde_json::to_string(&segments)?,
            language_code: lang_code.to_string(),
            language_name: lang_name,
            source_type: "live".to_string(),
            duration_secs,
            audio_bytes: (duration_secs * 16_000.0 * 4.0) as i64,
            word_count,
            wpm,
            model_pack_id: pack_id.clone(),
            created_at: now.clone(),
            updated_at: now.clone(),
        };

        self.db.insert_transcription(&rec)?;
        let _ = self.db.record_processing_session(&ProcessingSessionRecord {
            id: Uuid::new_v4().to_string(),
            session_type: "live".to_string(),
            language_code: lang_code.to_string(),
            model_pack_id: pack_id,
            audio_secs: duration_secs,
            compute_ms: 0,
            status: "completed".to_string(),
            error_message: None,
            started_at: now.clone(),
            finished_at: Some(now),
        });
        Ok(rec)
    }

    pub fn export_record_to_path(
        &self,
        title: &str,
        lang: &str,
        text: &str,
        segments_json: &str,
        ext: &str,
        dest: &std::path::Path,
    ) -> anyhow::Result<()> {
        let fmt = ExportFormat::from_ext(ext)
            .ok_or_else(|| anyhow::anyhow!("Unsupported export format: {ext}"))?;
        let segments: Vec<crate::asr::TranscriptSegment> =
            serde_json::from_str(segments_json).unwrap_or_default();
        write_export_file(dest, fmt, title, lang, text, &segments)
    }

    pub fn format_bytes(bytes: u64) -> String {
        const MIB: f64 = 1024.0 * 1024.0;
        const GIB: f64 = MIB * 1024.0;
        if bytes as f64 >= GIB {
            format!("{:.2} GB", bytes as f64 / GIB)
        } else if bytes as f64 >= MIB {
            format!("{:.1} MB", bytes as f64 / MIB)
        } else if bytes >= 1024 {
            format!("{:.1} KB", bytes as f64 / 1024.0)
        } else {
            format!("{bytes} B")
        }
    }

    pub fn format_duration_hms(secs: u64) -> String {
        format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
    }

    pub fn format_duration_short(secs: f64) -> String {
        let total = secs.max(0.0).round() as u64;
        if total >= 60 {
            format!("{} min", (total + 30) / 60)
        } else {
            format!("{total} sec")
        }
    }

    pub fn catalog_count() -> usize {
        official_model_catalog().len()
    }

    pub fn supported_language_count() -> usize {
        verified_languages().len()
    }

    pub fn list_devices() -> Vec<crate::audio::AudioDeviceInfo> {
        AudioCapture::list_input_devices()
    }

    pub fn ffmpeg_detected() -> bool {
        is_ffmpeg_available()
    }
}
