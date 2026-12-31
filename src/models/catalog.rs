use serde::{Deserialize, Serialize};

pub const HF_TINYASR_MODELS_BASE: &str =
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ModelKind {
    Vad,
    Lid,
    Paragraph,
    AsrPack,
}

/// An official downloadable artifact from `TelegramMessenger/TinyASR/models/`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelCatalogItem {
    pub id: &'static str,
    pub display_name: &'static str,
    pub kind: ModelKind,
    /// Remote gzipped filename on HuggingFace.
    pub remote_filename: &'static str,
    /// Local uncompressed filename passed to `tinyasr` (TinyASR requires uncompressed files).
    pub local_filename: &'static str,
    pub languages_label: &'static str,
    pub approx_size_label: &'static str,
    pub required_core: bool,
}

impl ModelCatalogItem {
    pub fn download_url(&self) -> String {
        format!("{HF_TINYASR_MODELS_BASE}/{}", self.remote_filename)
    }
}

const CATALOG: &[ModelCatalogItem] = &[
    ModelCatalogItem {
        id: "silero_vad",
        display_name: "Silero VAD (Voice Activity Detection)",
        kind: ModelKind::Vad,
        remote_filename: "silero_vad.onnx.gz",
        local_filename: "silero_vad.onnx",
        languages_label: "Detects speech vs silence so TinyASR ignores background noise (Required for all languages)",
        approx_size_label: "1.94 MB",
        required_core: true,
    },
    ModelCatalogItem {
        id: "tinylid",
        display_name: "TinyLID (78-Language Auto-Detector)",
        kind: ModelKind::Lid,
        remote_filename: "tinylid.bin.gz",
        local_filename: "tinylid.bin",
        languages_label: "Optional: Automatically identifies which of 78 languages you speak before transcribing",
        approx_size_label: "3.88 MB",
        required_core: false,
    },
    ModelCatalogItem {
        id: "tinypar",
        display_name: "TinyPar (Automatic Paragraphing)",
        kind: ModelKind::Paragraph,
        remote_filename: "tinypar.tpar.gz",
        local_filename: "tinypar.tpar",
        languages_label: "Optional: Automatically inserts line and paragraph breaks for long recordings (>300 chars)",
        approx_size_label: "715 kB",
        required_core: false,
    },
    ModelCatalogItem {
        id: "hi-mr-ur",
        display_name: "Indo-Aryan Core Pack (HI / MR / UR)",
        kind: ModelKind::AsrPack,
        remote_filename: "hi-mr-ur.tzf.gz",
        local_filename: "hi-mr-ur.tzf",
        languages_label: "Hindi, Marathi, Urdu",
        approx_size_label: "31.8 MB",
        required_core: false,
    },
    ModelCatalogItem {
        id: "en-ru-uk",
        display_name: "English Pack (EN / RU / UK)",
        kind: ModelKind::AsrPack,
        remote_filename: "en-ru-uk.tzf.gz",
        local_filename: "en-ru-uk.tzf",
        languages_label: "English, Russian, Ukrainian",
        approx_size_label: "33.4 MB",
        required_core: false,
    },
    ModelCatalogItem {
        id: "bn",
        display_name: "Bengali Dedicated Pack (BN)",
        kind: ModelKind::AsrPack,
        remote_filename: "bn.tzf.gz",
        local_filename: "bn.tzf",
        languages_label: "Bengali",
        approx_size_label: "35.8 MB",
        required_core: false,
    },
    ModelCatalogItem {
        id: "gu-bn-pa-si-or-as",
        display_name: "South Asian Multi Pack (PA / GU / BN / OR / AS / SI)",
        kind: ModelKind::AsrPack,
        remote_filename: "gu-bn-pa-si-or-as.tzf.gz",
        local_filename: "gu-bn-pa-si-or-as.tzf",
        languages_label: "Punjabi, Gujarati, Bengali, Odia, Assamese, Sinhala",
        approx_size_label: "38.3 MB",
        required_core: false,
    },
    ModelCatalogItem {
        id: "ta-te-kn-ml",
        display_name: "Dravidian Pack (TA / TE / KN / ML)",
        kind: ModelKind::AsrPack,
        remote_filename: "ta-te-kn-ml.tzf.gz",
        local_filename: "ta-te-kn-ml.tzf",
        languages_label: "Tamil, Telugu, Kannada, Malayalam",
        approx_size_label: "38.7 MB",
        required_core: false,
    },
];

pub fn official_model_catalog() -> &'static [ModelCatalogItem] {
    CATALOG
}

pub fn find_catalog_item(id: &str) -> Option<&'static ModelCatalogItem> {
    CATALOG.iter().find(|c| c.id == id)
}
