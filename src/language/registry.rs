use serde::{Deserialize, Serialize};

/// A verified language supported by an official TinyASR INT4 model pack
/// published at https://huggingface.co/TelegramMessenger/TinyASR/tree/main/models
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LanguageSpec {
    /// Exact TinyASR language code passed to `tinyasr::Session::new` / `Transcription`.
    pub code: &'static str,
    /// Display name in English.
    pub name: &'static str,
    /// Native script display name.
    pub native_name: &'static str,
    /// Official TinyASR pack identifier (maps to `models/<pack_id>.tzf.gz`).
    pub pack_id: &'static str,
    /// Published FLEURS WER/CER note from TinyASR README (for transparency only).
    pub published_benchmark_note: &'static str,
}

/// Prioritized verified TinyASR languages for Vaani Studio.
///
/// NOTE: Only languages with verified official `.tzf.gz` packs in
/// `TelegramMessenger/TinyASR` are listed here. Unverified languages/dialects
/// (such as Bhojpuri) are intentionally omitted until independently benchmarked.
const VERIFIED_LANGUAGES: &[LanguageSpec] = &[
    LanguageSpec {
        code: "hi",
        name: "Hindi",
        native_name: "हिन्दी",
        pack_id: "hi-mr-ur",
        published_benchmark_note: "FLEURS WER 10.4% (hi-mr-ur.tzf.gz)",
    },
    LanguageSpec {
        code: "en",
        name: "English",
        native_name: "English",
        pack_id: "en-ru-uk",
        published_benchmark_note: "FLEURS WER 7.8% (en-ru-uk.tzf.gz)",
    },
    LanguageSpec {
        code: "pa",
        name: "Punjabi",
        native_name: "ਪੰਜਾਬੀ",
        pack_id: "gu-bn-pa-si-or-as",
        published_benchmark_note: "FLEURS WER 16.6% (gu-bn-pa-si-or-as.tzf.gz)",
    },
    LanguageSpec {
        code: "bn",
        name: "Bengali",
        native_name: "বাংলা",
        pack_id: "bn",
        published_benchmark_note: "FLEURS WER 14.4% (bn.tzf.gz)",
    },
    LanguageSpec {
        code: "mr",
        name: "Marathi",
        native_name: "मराठी",
        pack_id: "hi-mr-ur",
        published_benchmark_note: "FLEURS WER 18.2% (hi-mr-ur.tzf.gz)",
    },
    LanguageSpec {
        code: "gu",
        name: "Gujarati",
        native_name: "ગુજરાતી",
        pack_id: "gu-bn-pa-si-or-as",
        published_benchmark_note: "FLEURS WER 17.6% (gu-bn-pa-si-or-as.tzf.gz)",
    },
    LanguageSpec {
        code: "ta",
        name: "Tamil",
        native_name: "தமிழ்",
        pack_id: "ta-te-kn-ml",
        published_benchmark_note: "FLEURS WER 25.0% (ta-te-kn-ml.tzf.gz)",
    },
    LanguageSpec {
        code: "te",
        name: "Telugu",
        native_name: "తెలుగు",
        pack_id: "ta-te-kn-ml",
        published_benchmark_note: "FLEURS WER 21.2% (ta-te-kn-ml.tzf.gz)",
    },
    LanguageSpec {
        code: "kn",
        name: "Kannada",
        native_name: "ಕನ್ನಡ",
        pack_id: "ta-te-kn-ml",
        published_benchmark_note: "FLEURS WER 19.0% (ta-te-kn-ml.tzf.gz)",
    },
    LanguageSpec {
        code: "ml",
        name: "Malayalam",
        native_name: "മലയാളം",
        pack_id: "ta-te-kn-ml",
        published_benchmark_note: "FLEURS WER 18.7% (ta-te-kn-ml.tzf.gz)",
    },
    LanguageSpec {
        code: "ur",
        name: "Urdu",
        native_name: "اردو",
        pack_id: "hi-mr-ur",
        published_benchmark_note: "FLEURS WER 13.1% (hi-mr-ur.tzf.gz)",
    },
];

pub fn verified_languages() -> &'static [LanguageSpec] {
    VERIFIED_LANGUAGES
}

pub fn find_language(code: &str) -> Option<&'static LanguageSpec> {
    let norm = code.trim().to_ascii_lowercase();
    VERIFIED_LANGUAGES.iter().find(|l| l.code == norm)
}

pub fn pack_for_language(code: &str) -> Option<&'static str> {
    find_language(code).map(|l| l.pack_id)
}

pub fn is_language_supported(code: &str) -> bool {
    find_language(code).is_some()
}
