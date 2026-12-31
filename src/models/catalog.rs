use serde::{Deserialize, Serialize};

pub const HF_TINYASR_MODELS_BASE: &str =
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models";
pub const HF_WHISPER_CPP_BASE: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";
pub const HF_PIPER_VOICES_BASE: &str =
    "https://huggingface.co/rhasspy/piper-voices/resolve/main";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ModelKind {
    Vad,
    Lid,
    Paragraph,
    AsrPack,
    WhisperCpp,
    PiperTts,
}

/// An official downloadable artifact from HuggingFace (TinyASR, Whisper.cpp, or Piper Hindi TTS).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCatalogItem {
    pub id: &'static str,
    pub display_name: &'static str,
    pub kind: ModelKind,
    pub remote_filename: &'static str,
    pub local_filename: &'static str,
    pub languages_label: &'static str,
    pub approx_size_label: &'static str,
    pub required_core: bool,
    pub is_gzipped: bool,
    pub direct_download_url: &'static str,
    pub companion_json_url: Option<&'static str>,
    pub source_url: &'static str,
}

impl ModelCatalogItem {
    pub fn download_url(&self) -> String {
        self.direct_download_url.to_string()
    }
}

const CATALOG: &[ModelCatalogItem] = &[
    ModelCatalogItem {
        id: "silero_vad",
        display_name: "Silero VAD (Voice Activity Detection)",
        kind: ModelKind::Vad,
        remote_filename: "silero_vad.onnx.gz",
        local_filename: "silero_vad.onnx",
        languages_label: "Detects speech vs silence so TinyASR ignores background noise (Required)",
        approx_size_label: "1.94 MB",
        required_core: true,
        is_gzipped: true,
        direct_download_url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/silero_vad.onnx.gz",
        companion_json_url: None,
        source_url: "https://github.com/snakers4/silero-vad",
    },
    ModelCatalogItem {
        id: "tinylid",
        display_name: "TinyLID (78-Language Auto-Detector)",
        kind: ModelKind::Lid,
        remote_filename: "tinylid.bin.gz",
        local_filename: "tinylid.bin",
        languages_label: "Optional: Automatically identifies which of 78 languages you speak",
        approx_size_label: "3.88 MB",
        required_core: false,
        is_gzipped: true,
        direct_download_url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/tinylid.bin.gz",
        companion_json_url: None,
        source_url: "https://github.com/dkaraush/tinyasr",
    },
    ModelCatalogItem {
        id: "tinypar",
        display_name: "TinyPar (Automatic Paragraphing)",
        kind: ModelKind::Paragraph,
        remote_filename: "tinypar.tpar.gz",
        local_filename: "tinypar.tpar",
        languages_label: "Optional: Inserts line & paragraph breaks for long recordings (>300 chars)",
        approx_size_label: "715 kB",
        required_core: false,
        is_gzipped: true,
        direct_download_url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/tinypar.tpar.gz",
        companion_json_url: None,
        source_url: "https://huggingface.co/TelegramMessenger/TinyASR",
    },
    ModelCatalogItem {
        id: "hi-mr-ur",
        display_name: "TinyASR Indo-Aryan Core (HI / MR / UR)",
        kind: ModelKind::AsrPack,
        remote_filename: "hi-mr-ur.tzf.gz",
        local_filename: "hi-mr-ur.tzf",
        languages_label: "Offline STT: Hindi (10.4% WER), Marathi, Urdu",
        approx_size_label: "31.8 MB",
        required_core: false,
        is_gzipped: true,
        direct_download_url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/hi-mr-ur.tzf.gz",
        companion_json_url: None,
        source_url: "https://huggingface.co/TelegramMessenger/TinyASR",
    },
    ModelCatalogItem {
        id: "en-ru-uk",
        display_name: "TinyASR English Pack (EN / RU / UK)",
        kind: ModelKind::AsrPack,
        remote_filename: "en-ru-uk.tzf.gz",
        local_filename: "en-ru-uk.tzf",
        languages_label: "Offline STT: English (7.8% WER), Russian, Ukrainian",
        approx_size_label: "33.4 MB",
        required_core: false,
        is_gzipped: true,
        direct_download_url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/en-ru-uk.tzf.gz",
        companion_json_url: None,
        source_url: "https://huggingface.co/TelegramMessenger/TinyASR",
    },
    ModelCatalogItem {
        id: "bn",
        display_name: "TinyASR Bengali Dedicated Pack (BN)",
        kind: ModelKind::AsrPack,
        remote_filename: "bn.tzf.gz",
        local_filename: "bn.tzf",
        languages_label: "Offline STT: Bengali (14.4% WER)",
        approx_size_label: "35.8 MB",
        required_core: false,
        is_gzipped: true,
        direct_download_url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/bn.tzf.gz",
        companion_json_url: None,
        source_url: "https://huggingface.co/TelegramMessenger/TinyASR",
    },
    ModelCatalogItem {
        id: "gu-bn-pa-si-or-as",
        display_name: "TinyASR South Asian Multi (PA / GU / OR / AS)",
        kind: ModelKind::AsrPack,
        remote_filename: "gu-bn-pa-si-or-as.tzf.gz",
        local_filename: "gu-bn-pa-si-or-as.tzf",
        languages_label: "Offline STT: Punjabi, Gujarati, Bengali, Odia, Assamese, Sinhala",
        approx_size_label: "38.3 MB",
        required_core: false,
        is_gzipped: true,
        direct_download_url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/gu-bn-pa-si-or-as.tzf.gz",
        companion_json_url: None,
        source_url: "https://huggingface.co/TelegramMessenger/TinyASR",
    },
    ModelCatalogItem {
        id: "ta-te-kn-ml",
        display_name: "TinyASR Dravidian Pack (TA / TE / KN / ML)",
        kind: ModelKind::AsrPack,
        remote_filename: "ta-te-kn-ml.tzf.gz",
        local_filename: "ta-te-kn-ml.tzf",
        languages_label: "Offline STT: Tamil, Telugu, Kannada, Malayalam",
        approx_size_label: "38.7 MB",
        required_core: false,
        is_gzipped: true,
        direct_download_url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/ta-te-kn-ml.tzf.gz",
        companion_json_url: None,
        source_url: "https://huggingface.co/TelegramMessenger/TinyASR",
    },
    // Optional Whisper.cpp GGUF Multilingual Models (Hindi + 99 Languages)
    ModelCatalogItem {
        id: "whisper-tiny",
        display_name: "Whisper.cpp Tiny (Multilingual + Hindi)",
        kind: ModelKind::WhisperCpp,
        remote_filename: "ggml-tiny.bin",
        local_filename: "ggml-tiny.bin",
        languages_label: "Optional Whisper.cpp STT: 99 languages incl. Hindi & English (Fastest)",
        approx_size_label: "77.7 MB",
        required_core: false,
        is_gzipped: false,
        direct_download_url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin",
        companion_json_url: None,
        source_url: "https://huggingface.co/ggerganov/whisper.cpp",
    },
    ModelCatalogItem {
        id: "whisper-base",
        display_name: "Whisper.cpp Base (Multilingual + Hindi)",
        kind: ModelKind::WhisperCpp,
        remote_filename: "ggml-base.bin",
        local_filename: "ggml-base.bin",
        languages_label: "Optional Whisper.cpp STT: Balanced speed & Hindi/English accuracy",
        approx_size_label: "148 MB",
        required_core: false,
        is_gzipped: false,
        direct_download_url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin",
        companion_json_url: None,
        source_url: "https://huggingface.co/ggerganov/whisper.cpp",
    },
    ModelCatalogItem {
        id: "whisper-small",
        display_name: "Whisper.cpp Small (High-Accuracy Hindi)",
        kind: ModelKind::WhisperCpp,
        remote_filename: "ggml-small.bin",
        local_filename: "ggml-small.bin",
        languages_label: "Optional Whisper.cpp STT: Strong Hindi & Indian English accuracy",
        approx_size_label: "488 MB",
        required_core: false,
        is_gzipped: false,
        direct_download_url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin",
        companion_json_url: None,
        source_url: "https://huggingface.co/ggerganov/whisper.cpp",
    },
    // Optional Piper Neural Offline Hindi TTS Voices
    ModelCatalogItem {
        id: "piper-hi-priyamvada",
        display_name: "Piper Neural TTS — Hindi Female (Priyamvada)",
        kind: ModelKind::PiperTts,
        remote_filename: "hi_IN-priyamvada-medium.onnx",
        local_filename: "hi_IN-priyamvada-medium.onnx",
        languages_label: "Offline Neural Hindi TTS voice (requires piper CLI in PATH)",
        approx_size_label: "63.5 MB",
        required_core: false,
        is_gzipped: false,
        direct_download_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/hi/hi_IN/priyamvada/medium/hi_IN-priyamvada-medium.onnx",
        companion_json_url: Some("https://huggingface.co/rhasspy/piper-voices/resolve/main/hi/hi_IN/priyamvada/medium/hi_IN-priyamvada-medium.onnx.json"),
        source_url: "https://huggingface.co/rhasspy/piper-voices/tree/main/hi/hi_IN/priyamvada/medium",
    },
    ModelCatalogItem {
        id: "piper-hi-pratham",
        display_name: "Piper Neural TTS — Hindi Male (Pratham)",
        kind: ModelKind::PiperTts,
        remote_filename: "hi_IN-pratham-medium.onnx",
        local_filename: "hi_IN-pratham-medium.onnx",
        languages_label: "Offline Neural Hindi TTS voice (requires piper CLI in PATH)",
        approx_size_label: "63.5 MB",
        required_core: false,
        is_gzipped: false,
        direct_download_url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/hi/hi_IN/pratham/medium/hi_IN-pratham-medium.onnx",
        companion_json_url: Some("https://huggingface.co/rhasspy/piper-voices/resolve/main/hi/hi_IN/pratham/medium/hi_IN-pratham-medium.onnx.json"),
        source_url: "https://huggingface.co/rhasspy/piper-voices/tree/main/hi/hi_IN/pratham/medium",
    },
];

pub fn official_model_catalog() -> &'static [ModelCatalogItem] {
    CATALOG
}

pub fn find_catalog_item(id: &str) -> Option<&'static ModelCatalogItem> {
    CATALOG.iter().find(|c| c.id == id)
}
