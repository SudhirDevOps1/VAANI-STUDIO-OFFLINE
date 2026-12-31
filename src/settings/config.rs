use serde::{Deserialize, Serialize};
use crate::database::Database;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub active_language_code: String,
    pub auto_detect_language: bool,
    pub preferred_mic_name: Option<String>,
    pub worker_threads: usize,
    pub beam_width: usize,
    pub low_cpu_mode: bool,
    pub start_with_windows: bool,
    pub minimize_to_tray: bool,
    pub enable_paragraphing: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        Self {
            active_language_code: "hi".to_string(),
            auto_detect_language: false,
            preferred_mic_name: None,
            worker_threads: cores.clamp(1, 4),
            beam_width: tinyasr::DEFAULT_BEAM,
            low_cpu_mode: false,
            start_with_windows: false,
            minimize_to_tray: true,
            enable_paragraphing: true,
        }
    }
}

impl AppSettings {
    pub fn load(db: &Database) -> Self {
        if let Ok(Some(json)) = db.get_setting("app_settings_v1") {
            if let Ok(parsed) = serde_json::from_str::<Self>(&json) {
                return parsed;
            }
        }
        Self::default()
    }

    pub fn save(&self, db: &Database) -> anyhow::Result<()> {
        let json = serde_json::to_string(self)?;
        db.set_setting("app_settings_v1", &json)
    }
}
