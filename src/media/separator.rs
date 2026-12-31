use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Verified UVR / MDX-Net vocal separation models (catalog_id, model_filename, display_label).
pub const VOCAL_SEP_MODELS: &[(&str, &str, &str)] = &[
    ("uvr-kim-vocal-2", "Kim_Vocal_2.onnx", "Kim Vocal 2 (Best Clean Vocals • 67 MB)"),
    ("uvr-mdx-inst-hq3", "UVR-MDX-NET-Inst_HQ_3.onnx", "MDX-Net Inst HQ 3 (Vocals + Music • 64 MB)"),
    ("uvr-mdx-kara-2", "UVR_MDXNET_KARA_2.onnx", "MDX-Net Karaoke 2 (Lead Vocal Only • 53 MB)"),
    ("uvr-de-echo", "UVR-De-Echo-Normal.pth", "UVR De-Echo Normal (Remove Reverb/Echo • 63 MB)"),
];

#[derive(Debug, Clone)]
pub struct SeparationResult {
    pub vocals_path: Option<PathBuf>,
    pub instrumental_path: Option<PathBuf>,
    pub output_dir: PathBuf,
    pub elapsed_secs: f32,
}

fn hide_window(cmd: &mut Command) -> &mut Command {
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn find_python() -> Option<&'static str> {
    for py in ["python", "py", "python3"] {
        let mut cmd = Command::new(py);
        hide_window(&mut cmd);
        if cmd.arg("--version").output().map(|o| o.status.success()).unwrap_or(false) {
            return Some(py);
        }
    }
    None
}

pub fn is_separator_engine_installed() -> bool {
    if let Some(py) = find_python() {
        let mut cmd = Command::new(py);
        hide_window(&mut cmd);
        if cmd
            .args(["-c", "import audio_separator"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return true;
        }
    }
    false
}

/// 1-Click install `audio-separator[cpu]` via Python pip (MIT, runs ONNX MDX-Net models on 8 GB RAM CPU).
pub fn install_separator_engine() -> anyhow::Result<String> {
    let py = find_python().ok_or_else(|| {
        anyhow::anyhow!("Python 3 not found. Install Python 3.10+ from python.org to use AI Vocal Separation.")
    })?;
    let mut cmd = Command::new(py);
    hide_window(&mut cmd);
    cmd.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
    let out = cmd
        .args(["-m", "pip", "install", "--user", "--quiet", "audio-separator[cpu]"])
        .output()?;
    if !out.status.success() {
        anyhow::bail!(
            "Failed to install audio-separator[cpu]: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok("Vocal Separator engine (`audio-separator[cpu]`) installed! Ready to extract clean vocals.".to_string())
}

/// Separate human vocals from drums/bass/background music offline using a downloaded UVR/MDX-Net model.
/// Auto-installs `audio-separator[cpu]` once if not installed yet.
pub fn separate_vocals_offline(
    data_dir: &Path,
    models_dir: &Path,
    input_media: &Path,
    model_filename: &str,
    vocals_only: bool,
) -> anyhow::Result<SeparationResult> {
    if !input_media.exists() {
        anyhow::bail!("Choose an audio or video file first.");
    }
    let model_file = models_dir.join(model_filename);
    if !model_file.exists() {
        anyhow::bail!(
            "Model '{model_filename}' is not downloaded yet. Click 'Download Selected Model' above first!"
        );
    }
    let py = find_python().ok_or_else(|| {
        anyhow::anyhow!("Python 3 is required for AI Vocal Separation (install Python 3.10+ from python.org).")
    })?;

    let t0 = std::time::Instant::now();

    // If video file, extract full WAV first via FFmpeg
    let actual_input = if crate::media::is_video_file(input_media) {
        let tmp_wav = data_dir.join("sep_video_input.wav");
        crate::media::extract_audio_from_video(input_media, &tmp_wav, None, None)?;
        tmp_wav
    } else {
        input_media.to_path_buf()
    };

    let out_dir = data_dir.join("separated_stems");
    std::fs::create_dir_all(&out_dir)?;

    let py_script = r#"
import sys, os, json
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
sys.stderr.reconfigure(encoding="utf-8", errors="replace")
from audio_separator.separator import Separator

models_dir, out_dir, model_name, in_file, vocals_only = sys.argv[1:6]
sep = Separator(
    model_file_dir=models_dir,
    output_dir=out_dir,
    output_format="WAV",
    output_single_stem="Vocals" if vocals_only == "1" else None,
)
sep.load_model(model_filename=model_name)
files = sep.separate(in_file)
full_paths = [os.path.join(out_dir, f) if not os.path.isabs(f) else f for f in files]
print("VAANI_STEMS:" + json.dumps(full_paths))
"#;

    let run_sep = |py_bin: &str| {
        let mut cmd = Command::new(py_bin);
        hide_window(&mut cmd);
        cmd.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
        cmd.args([
            "-c",
            py_script,
            models_dir.to_str().unwrap_or_default(),
            out_dir.to_str().unwrap_or_default(),
            model_filename,
            actual_input.to_str().unwrap_or_default(),
            if vocals_only { "1" } else { "0" },
        ])
        .output()
    };

    let mut out = run_sep(py)?;
    if !out.status.success() {
        let err_s = String::from_utf8_lossy(&out.stderr);
        if err_s.contains("ModuleNotFoundError") {
            let _ = install_separator_engine()?;
            out = run_sep(py)?;
        }
    }

    if !out.status.success() {
        anyhow::bail!(
            "Vocal separation failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }

    let stdout_s = String::from_utf8_lossy(&out.stdout);
    let mut vocals_path = None;
    let mut instrumental_path = None;
    if let Some(line) = stdout_s.lines().find(|l| l.starts_with("VAANI_STEMS:")) {
        if let Ok(paths) = serde_json::from_str::<Vec<String>>(&line["VAANI_STEMS:".len()..]) {
            for p_str in paths {
                let pb = PathBuf::from(&p_str);
                let lower = p_str.to_ascii_lowercase();
                if lower.contains("vocal") || lower.contains("no echo") || lower.contains("dry") {
                    vocals_path = Some(pb);
                } else {
                    instrumental_path = Some(pb);
                }
            }
        }
    }

    Ok(SeparationResult {
        vocals_path,
        instrumental_path,
        output_dir: out_dir,
        elapsed_secs: t0.elapsed().as_secs_f32(),
    })
}
