use std::path::Path;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn hide_window(cmd: &mut Command) -> &mut Command {
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn find_python_executable() -> Option<&'static str> {
    for py in ["python", "py", "python3"] {
        let mut cmd = Command::new(py);
        hide_window(&mut cmd);
        cmd.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
        if cmd.arg("--version").output().map(|o| o.status.success()).unwrap_or(false) {
            return Some(py);
        }
    }
    None
}

/// Check if Vosk is usable via either `vosk-transcriber` CLI or Python `import vosk`.
pub fn is_vosk_available() -> bool {
    let mut cli = Command::new("vosk-transcriber");
    hide_window(&mut cli);
    if cli.arg("--help").output().map(|o| o.status.success()).unwrap_or(false) {
        return true;
    }
    if let Some(py) = find_python_executable() {
        let mut cmd = Command::new(py);
        hide_window(&mut cmd);
        cmd.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
        if cmd
            .args(["-c", "import vosk"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return true;
        }
    }
    false
}

/// 1-Click Vosk Engine installer using Python's `pip install --user vosk` (zero manual terminal needed).
pub fn install_vosk_via_pip() -> anyhow::Result<String> {
    let py = find_python_executable().ok_or_else(|| {
        anyhow::anyhow!("Python 3 not found on this PC. Install Python 3 from python.org or use TinyASR / Whisper.cpp (no Python needed!).")
    })?;
    let mut cmd = Command::new(py);
    hide_window(&mut cmd);
    let out = cmd
        .args(["-m", "pip", "install", "--user", "--quiet", "vosk"])
        .output()?;
    if !out.status.success() {
        anyhow::bail!("pip install vosk failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok("Vosk engine installed successfully via Python! You can now transcribe with Vosk Hindi / Indian English.".to_string())
}

/// Optional offline transcription using a downloaded Vosk Hindi/Indian-English model folder.
/// Uses `vosk-transcriber` if in PATH, otherwise runs directly via Python `import vosk` (no PATH issues!).
pub fn transcribe_with_vosk(data_dir: &Path, model_dir: &Path, audio_path: &Path) -> anyhow::Result<String> {
    if !model_dir.is_dir() {
        anyhow::bail!("Vosk model not installed. Download Vosk Hindi or Indian English in Model Manager.");
    }

    let tmp_wav = data_dir.join("vosk_input_16k.wav");
    let decoded = crate::audio::decode_audio_file(audio_path)?;
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&tmp_wav, spec)?;
    for s in decoded.pcm_16khz {
        writer.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)?;
    }
    writer.finalize()?;

    // Path 1: Try `vosk-transcriber` if available in PATH
    let mut cli = Command::new("vosk-transcriber");
    hide_window(&mut cli);
    if let Ok(out) = cli
        .args([
            "-m",
            model_dir.to_str().unwrap_or_default(),
            "-i",
            tmp_wav.to_str().unwrap_or_default(),
        ])
        .output()
    {
        if out.status.success() {
            let _ = std::fs::remove_file(&tmp_wav);
            return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
        }
    }

    // Path 2: Run directly via Python `import vosk` (works even when user Scripts/ isn't in Windows PATH!)
    if let Some(py) = find_python_executable() {
        let py_script = r#"
import sys, wave, json
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
sys.stderr.reconfigure(encoding="utf-8", errors="replace")
from vosk import Model, KaldiRecognizer, SetLogLevel
SetLogLevel(-1)
model = Model(sys.argv[1])
wf = wave.open(sys.argv[2], "rb")
rec = KaldiRecognizer(model, wf.getframerate())
parts = []
while True:
    data = wf.readframes(4000)
    if len(data) == 0:
        break
    if rec.AcceptWaveform(data):
        t = json.loads(rec.Result()).get("text", "")
        if t:
            parts.append(t)
ft = json.loads(rec.FinalResult()).get("text", "")
if ft:
    parts.append(ft)
print(" ".join(parts))
"#;
        let mut cmd = Command::new(py);
        hide_window(&mut cmd);
        cmd.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
        let out = cmd
            .args([
                "-c",
                py_script,
                model_dir.to_str().unwrap_or_default(),
                tmp_wav.to_str().unwrap_or_default(),
            ])
            .output()?;
        let _ = std::fs::remove_file(&tmp_wav);
        if out.status.success() {
            return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
        }
        anyhow::bail!(
            "Vosk engine not installed yet. Click 'Install Vosk Engine' button (or run `pip install vosk`). Details: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }

    let _ = std::fs::remove_file(&tmp_wav);
    anyhow::bail!("Vosk engine not installed. Click 'Install Vosk Engine' (requires Python 3) or use TinyASR / Whisper.cpp.")
}
