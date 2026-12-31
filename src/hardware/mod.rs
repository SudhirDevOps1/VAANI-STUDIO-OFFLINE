use std::process::Command;
use sysinfo::System;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareProfile {
    UltraLowEnd,
    LowEnd,
    MidRange,
    HighEnd,
    GpuWorkstation,
}

impl HardwareProfile {
    pub fn label(self) -> &'static str {
        match self {
            Self::UltraLowEnd => "Ultra Low-End (<= 4 GB RAM, CPU-only)",
            Self::LowEnd => "Low-End (8 GB RAM, CPU-only)",
            Self::MidRange => "Mid-Range (16 GB RAM, Multi-core CPU)",
            Self::HighEnd => "High-End (32 GB+ RAM, Workstation CPU)",
            Self::GpuWorkstation => "GPU Workstation (Dedicated NVIDIA VRAM)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompatibilityStatus {
    Compatible,
    CompatibleWithLimitations,
    NotRecommended,
}

impl CompatibilityStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Compatible => "Compatible ✓",
            Self::CompatibleWithLimitations => "Limited (Slow/Batch)",
            Self::NotRecommended => "Not Recommended",
        }
    }

    pub fn code(self) -> i32 {
        match self {
            Self::Compatible => 2,
            Self::CompatibleWithLimitations => 1,
            Self::NotRecommended => 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HardwareSpec {
    pub cpu_brand: String,
    pub logical_cores: usize,
    pub total_ram_mb: u64,
    pub available_ram_mb: u64,
    pub gpu_name: String,
    pub has_nvidia_gpu: bool,
    pub os_name: String,
    pub profile: HardwareProfile,
}

impl HardwareSpec {
    /// Detect real local Windows / host hardware without fabricating values.
    pub fn detect() -> Self {
        let mut sys = System::new_all();
        sys.refresh_all();

        let cpu_brand = sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unknown x86_64 CPU".to_string());
        let logical_cores = sys.cpus().len().max(1);
        let total_ram_mb = sys.total_memory() / (1024 * 1024);
        let available_ram_mb = sys.available_memory() / (1024 * 1024);
        let os_name = System::long_os_version().unwrap_or_else(|| std::env::consts::OS.to_string());
        let gpu_name = detect_gpu_name();
        let has_nvidia_gpu = gpu_name.to_ascii_lowercase().contains("nvidia");

        let profile = classify_profile(total_ram_mb, has_nvidia_gpu);

        Self {
            cpu_brand,
            logical_cores,
            total_ram_mb,
            available_ram_mb,
            gpu_name,
            has_nvidia_gpu,
            os_name,
            profile,
        }
    }

    pub fn summary_banner(&self) -> String {
        let total_gb = self.total_ram_mb as f64 / 1024.0;
        let avail_gb = self.available_ram_mb as f64 / 1024.0;
        format!(
            "Detected PC: {} ({} threads) • {:.1} GB RAM ({:.1} GB free) • GPU: {} • Profile: {}",
            self.cpu_brand,
            self.logical_cores,
            total_gb,
            avail_gb,
            self.gpu_name,
            self.profile.label()
        )
    }

    /// Evaluate a model against this machine using a conservative OS RAM safety margin.
    pub fn evaluate_model(&self, model_id: &str) -> CompatibilityStatus {
        let est_peak_mb = estimated_peak_ram_mb(model_id);
        // Reserve ~45% of RAM for Windows OS + Slint UI + audio buffers
        let safe_budget_mb = (self.total_ram_mb as f64 * 0.55) as u64;

        if est_peak_mb <= safe_budget_mb.saturating_sub(256) {
            // Even if RAM fits, large Whisper models on <=4-thread CPU without NVIDIA GPU run slowly in batch
            if matches!(model_id, "whisper-large-v3-turbo-q5" | "whisper-medium")
                && !self.has_nvidia_gpu
                && self.logical_cores <= 4
            {
                return CompatibilityStatus::CompatibleWithLimitations;
            }
            CompatibilityStatus::Compatible
        } else if est_peak_mb <= (self.total_ram_mb as f64 * 0.72) as u64 {
            CompatibilityStatus::CompatibleWithLimitations
        } else {
            CompatibilityStatus::NotRecommended
        }
    }
}

pub fn classify_profile(total_ram_mb: u64, has_nvidia_gpu: bool) -> HardwareProfile {
    if has_nvidia_gpu && total_ram_mb >= 12_000 {
        HardwareProfile::GpuWorkstation
    } else if total_ram_mb <= 5_000 {
        HardwareProfile::UltraLowEnd
    } else if total_ram_mb <= 10_000 {
        HardwareProfile::LowEnd
    } else if total_ram_mb <= 20_000 {
        HardwareProfile::MidRange
    } else {
        HardwareProfile::HighEnd
    }
}

/// Conservative peak RAM estimate (MB) including runtime + audio buffers.
pub fn estimated_peak_ram_mb(model_id: &str) -> u64 {
    match model_id {
        "silero_vad" | "tinypar" => 40,
        "tinylid" => 60,
        "hi-mr-ur" | "en-ru-uk" | "bn" | "gu-bn-pa-si-or-as" | "ta-te-kn-ml" => 180,
        "piper-hi-priyamvada" | "piper-hi-pratham" | "piper-en-amy" | "piper-en-ryan" => 220,
        "vosk-hi-small" | "vosk-en-in-small" => 320,
        "whisper-tiny" => 450,
        "whisper-base" => 600,
        "whisper-small" => 1_200,
        "whisper-large-v3-turbo-q5" => 1_800,
        "whisper-medium" => 3_200,
        "vachik-spanda-hindi-5m" => 120,
        "vachik-bhava-indic-82m" => 480,
        "mithi-v1-edge" => 420,
        "mithi-tiny" => 280,
        "koyal-hi-120m-onnx" => 900,
        "indic-translate-mini" => 280,
        "indic-chat-mt-small" => 1_100,
        "uvr-kim-vocal-2" | "uvr-mdx-inst-hq3" | "uvr-mdx-kara-2" | "uvr-de-echo" => 1_500,
        _ => 1_000,
    }
}

fn detect_gpu_name() -> String {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("powershell");
        cmd.creation_flags(CREATE_NO_WINDOW);
        if let Ok(out) = cmd
            .args([
                "-NoProfile",
                "-WindowStyle",
                "Hidden",
                "-Command",
                "(Get-CimInstance Win32_VideoController | Select-Object -ExpandProperty Name) -join ' + '",
            ])
            .output()
        {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !s.is_empty() {
                    return s;
                }
            }
        }
    }
    "Integrated / Standard Display".to_string()
}
