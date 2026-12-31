use futures_util::StreamExt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const PIPER_WINDOWS_ZIP_URL: &str =
    "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip";

/// Curated free Microsoft Edge Neural voices (short_name, locale, display_label).
pub const EDGE_NEURAL_VOICES: &[(&str, &str, &str)] = &[
    ("hi-IN-SwaraNeural", "hi-IN", "Hindi Female (Swara Neural)"),
    ("hi-IN-MadhurNeural", "hi-IN", "Hindi Male (Madhur Neural)"),
    ("en-IN-NeerjaNeural", "en-IN", "Indian English Female (Neerja)"),
    ("en-IN-PrabhatNeural", "en-IN", "Indian English Male (Prabhat)"),
    ("en-US-AvaMultilingualNeural", "en-US", "Hinglish Female (Ava Multi)"),
    ("en-US-AndrewMultilingualNeural", "en-US", "Hinglish Male (Andrew Multi)"),
    ("bn-IN-TanishaaNeural", "bn-IN", "Bengali Female (Tanishaa)"),
    ("mr-IN-AarohiNeural", "mr-IN", "Marathi Female (Aarohi)"),
    ("ta-IN-PallaviNeural", "ta-IN", "Tamil Female (Pallavi)"),
    ("te-IN-ShrutiNeural", "te-IN", "Telugu Female (Shruti)"),
    ("gu-IN-DhwaniNeural", "gu-IN", "Gujarati Female (Dhwani)"),
    ("ur-IN-GulNeural", "ur-IN", "Urdu Female (Gul)"),
];

/// Curated Piper Neural Offline Hindi voices (catalog_id, display_label).
pub const PIPER_VOICE_OPTIONS: &[(&str, &str)] = &[
    ("piper-hi-priyamvada", "Priyamvada (Hindi Female)"),
    ("piper-hi-pratham", "Pratham (Hindi Male)"),
    ("piper-en-amy", "Amy (English Female)"),
    ("piper-en-ryan", "Ryan (English Male)"),
];

static EDGE_TLS_INIT: Once = Once::new();

#[derive(Debug, Clone)]
pub struct TtsRequest {
    pub text: String,
    pub use_cloud_api: bool,
    pub local_voice: String,
    pub rate: i32,
    pub volume: i32,
    pub api_base_url: String,
    pub api_key: String,
    pub api_model: String,
    pub api_voice: String,
}

fn hide_window(cmd: &mut Command) -> &mut Command {
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Convert UI speech-rate slider (-4..+4) into Piper `--length_scale` (smaller = faster, larger = slower).
pub fn piper_length_scale_from_rate(rate: i32) -> f32 {
    match rate.clamp(-4, 4) {
        r if r <= -4 => 1.35,
        -3..=-1 => 1.15,
        0 => 1.0,
        1..=3 => 0.85,
        _ => 0.72,
    }
}

/// Split long Hindi/English TTS scripts into safe sentence chunks (<= max_chars) so Edge TTS never drops long inputs.
pub fn chunk_tts_text(text: &str, max_chars: usize) -> Vec<String> {
    let cleaned = text.trim();
    if cleaned.is_empty() {
        return Vec::new();
    }
    let limit = max_chars.max(80);
    let mut chunks = Vec::new();
    let mut current = String::new();

    // Split by sentence terminators (including Devanagari danda '।') and newlines
    let mut sentence = String::new();
    for ch in cleaned.chars() {
        sentence.push(ch);
        if matches!(ch, '।' | '.' | '?' | '!' | '\n') {
            let trimmed = sentence.trim();
            if !trimmed.is_empty() {
                if !current.is_empty() && current.chars().count() + trimmed.chars().count() + 1 > limit {
                    chunks.push(current.trim().to_string());
                    current.clear();
                }
                if trimmed.chars().count() > limit {
                    // Hard-wrap very long punctuation-free sentence on whitespace
                    for word in trimmed.split_whitespace() {
                        if !current.is_empty() && current.chars().count() + word.chars().count() + 1 > limit {
                            chunks.push(current.trim().to_string());
                            current.clear();
                        }
                        if !current.is_empty() {
                            current.push(' ');
                        }
                        current.push_str(word);
                    }
                } else {
                    if !current.is_empty() {
                        current.push(' ');
                    }
                    current.push_str(trimmed);
                }
            }
            sentence.clear();
        }
    }
    let rem = sentence.trim();
    if !rem.is_empty() {
        if !current.is_empty() && current.chars().count() + rem.chars().count() + 1 > limit {
            chunks.push(current.trim().to_string());
            current.clear();
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(rem);
    }
    if !current.trim().is_empty() {
        chunks.push(current.trim().to_string());
    }
    chunks
}

/// Resolve `piper.exe` either from Vaani Studio's managed `engines/piper/piper.exe` or system PATH.
pub fn find_piper_executable(data_dir: &Path) -> Option<PathBuf> {
    let managed = data_dir.join("engines").join("piper").join("piper.exe");
    if managed.exists() {
        return Some(managed);
    }
    let managed_unix = data_dir.join("engines").join("piper").join("piper");
    if managed_unix.exists() {
        return Some(managed_unix);
    }
    let mut cmd = Command::new("piper");
    hide_window(&mut cmd);
    if cmd.arg("--help").output().map(|o| o.status.success()).unwrap_or(false) {
        return Some(PathBuf::from("piper"));
    }
    None
}

/// 1-Click download & extract official Windows `piper_windows_amd64.zip` with live progress callback.
pub async fn install_piper_windows_engine<F>(data_dir: &Path, mut on_progress: F) -> anyhow::Result<PathBuf>
where
    F: FnMut(f32),
{
    let engines_dir = data_dir.join("engines");
    std::fs::create_dir_all(&engines_dir)?;
    let zip_path = engines_dir.join("piper_windows_amd64.zip");

    let client = reqwest::Client::builder()
        .user_agent("VaaniStudio/0.9.0")
        .timeout(std::time::Duration::from_secs(180))
        .build()?;
    let resp = client.get(PIPER_WINDOWS_ZIP_URL).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);
    let mut f = std::fs::File::create(&zip_path)?;
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;

    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        f.write_all(&bytes)?;
        downloaded += bytes.len() as u64;
        if total > 0 {
            on_progress((downloaded as f32 / total as f32).min(0.92));
        }
    }
    f.flush()?;
    drop(f);

    on_progress(0.95);
    crate::models::manager::extract_zip(&zip_path, &engines_dir)?;
    let _ = std::fs::remove_file(&zip_path);
    on_progress(1.0);

    let exe = engines_dir.join("piper").join("piper.exe");
    if !exe.exists() {
        anyhow::bail!("Extracted piper_windows_amd64.zip but piper.exe was not found");
    }
    Ok(exe)
}

/// Play any synthesized WAV or MP3 file aloud through Windows speakers with instant stop cancellation.
pub fn play_audio_file_cancellable(path: &Path, stop_flag: Arc<AtomicBool>) -> anyhow::Result<bool> {
    if stop_flag.load(Ordering::Relaxed) {
        return Ok(false);
    }
    let decoded = crate::audio::decode_audio_file(path)?;
    let player = crate::audio::playback::AudioPlayer::play_pcm_with_stop(
        decoded.pcm_16khz,
        Arc::clone(&stop_flag),
    )?;
    while !player.is_finished() {
        if stop_flag.load(Ordering::Relaxed) {
            return Ok(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    Ok(!stop_flag.load(Ordering::Relaxed))
}

/// List installed offline Windows SAPI voices (no console window flash).
pub fn list_local_windows_voices() -> Vec<String> {
    #[cfg(target_os = "windows")]
    {
        let script = "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).GetInstalledVoices() | ForEach-Object { $_.VoiceInfo.Name }";
        let mut cmd = Command::new("powershell");
        hide_window(&mut cmd);
        if let Ok(out) = cmd
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
            .output()
        {
            if out.status.success() {
                let names: Vec<String> = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();
                if !names.is_empty() {
                    return names;
                }
            }
        }
    }
    vec!["System Default Voice".to_string()]
}

/// Speak text aloud offline via Windows SAPI using a UTF-8 file (safe for multi-line Hindi & quotes) + Stop support.
pub fn speak_local_windows_cancellable(
    data_dir: &Path,
    text: &str,
    voice: &str,
    rate: i32,
    volume: i32,
    stop_flag: Arc<AtomicBool>,
) -> anyhow::Result<bool> {
    if text.trim().is_empty() {
        anyhow::bail!("Enter text to speak");
    }
    #[cfg(target_os = "windows")]
    {
        let txt_file = data_dir.join("sapi_speak_input.txt");
        std::fs::write(&txt_file, text.as_bytes())?;
        let safe_file = txt_file.to_string_lossy().replace('\'', "''");
        let safe_voice = voice.replace('\'', "''");
        let clamped_rate = rate.clamp(-10, 10);
        let clamped_vol = volume.clamp(0, 100);
        let voice_cmd = if !voice.is_empty() && voice != "System Default Voice" {
            format!("try {{ $s.SelectVoice('{safe_voice}') }} catch {{}}; ")
        } else {
            String::new()
        };
        let script = format!(
            "Add-Type -AssemblyName System.Speech; $t = [System.IO.File]::ReadAllText('{safe_file}', [System.Text.Encoding]::UTF8); $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; {voice_cmd}$s.Rate = {clamped_rate}; $s.Volume = {clamped_vol}; $s.Speak($t); $s.Dispose();"
        );
        let mut cmd = Command::new("powershell");
        hide_window(&mut cmd);
        let mut child = cmd
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;

        loop {
            if stop_flag.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(false);
            }
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    anyhow::bail!("Windows local TTS exited with status {status}");
                }
                return Ok(true);
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (data_dir, voice, rate, volume, stop_flag);
        anyhow::bail!("Local Windows SAPI TTS is available on Windows 10/11")
    }
}

/// Synthesize offline WAV via Windows SAPI using UTF-8 file input.
pub fn synthesize_local_wav(
    data_dir: &Path,
    text: &str,
    voice: &str,
    rate: i32,
    volume: i32,
    output_wav: &Path,
) -> anyhow::Result<()> {
    if text.trim().is_empty() {
        anyhow::bail!("Enter text to synthesize");
    }
    #[cfg(target_os = "windows")]
    {
        let txt_file = data_dir.join("sapi_export_input.txt");
        std::fs::write(&txt_file, text.as_bytes())?;
        let safe_file = txt_file.to_string_lossy().replace('\'', "''");
        let safe_voice = voice.replace('\'', "''");
        let safe_path = output_wav.to_string_lossy().replace('\'', "''");
        let clamped_rate = rate.clamp(-10, 10);
        let clamped_vol = volume.clamp(0, 100);
        let voice_cmd = if !voice.is_empty() && voice != "System Default Voice" {
            format!("try {{ $s.SelectVoice('{safe_voice}') }} catch {{}}; ")
        } else {
            String::new()
        };
        let script = format!(
            "Add-Type -AssemblyName System.Speech; $t = [System.IO.File]::ReadAllText('{safe_file}', [System.Text.Encoding]::UTF8); $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; {voice_cmd}$s.Rate = {clamped_rate}; $s.Volume = {clamped_vol}; $s.SetOutputToWaveFile('{safe_path}'); $s.Speak($t); $s.Dispose();"
        );
        let mut cmd = Command::new("powershell");
        hide_window(&mut cmd);
        let status = cmd
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .status()?;
        if !status.success() {
            anyhow::bail!("Windows SAPI WAV export failed with status {status}");
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (data_dir, voice, rate, volume, output_wav);
        anyhow::bail!("Local Windows SAPI WAV synthesis is available on Windows 10/11")
    }
}

/// Synthesize offline neural Hindi/English WAV using managed `piper.exe` + downloaded `.onnx` model + speech rate.
pub fn synthesize_piper_wav(
    data_dir: &Path,
    text: &str,
    model_onnx_path: &Path,
    rate: i32,
    output_wav: &Path,
    stop_flag: &AtomicBool,
) -> anyhow::Result<bool> {
    if text.trim().is_empty() {
        anyhow::bail!("Enter text to synthesize");
    }
    if !model_onnx_path.exists() {
        anyhow::bail!("Selected Piper voice is not downloaded yet. Click 'Get Hindi Voices →' to download it.");
    }
    let piper_bin = find_piper_executable(data_dir).ok_or_else(|| {
        anyhow::anyhow!("Piper engine not installed yet. Click 'Install Piper Engine (22 MB)' above!")
    })?;

    let mut args = vec![
        "--model".to_string(),
        model_onnx_path.to_string_lossy().to_string(),
        "--output_file".to_string(),
        output_wav.to_string_lossy().to_string(),
        "--length_scale".to_string(),
        format!("{:.2}", piper_length_scale_from_rate(rate)),
    ];

    let json_cfg = PathBuf::from(format!("{}.json", model_onnx_path.display()));
    if json_cfg.exists() {
        args.push("--config".to_string());
        args.push(json_cfg.to_string_lossy().to_string());
    }

    let mut cmd = Command::new(&piper_bin);
    hide_window(&mut cmd);
    if let Some(parent) = piper_bin.parent() {
        if parent.exists() {
            cmd.current_dir(parent);
        }
    }
    let mut child = cmd
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
        stdin.write_all(b"\n")?;
    }

    loop {
        if stop_flag.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(false);
        }
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                let mut err_buf = String::new();
                if let Some(mut se) = child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut se, &mut err_buf);
                }
                anyhow::bail!("Piper TTS failed: {}", err_buf.trim());
            }
            return Ok(true);
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
}

/// Synthesize ultra-natural free Microsoft Edge Neural TTS (Hindi, Indian English, etc.)
/// using async `kothok-edge-tts` (Sec-MS-GEC + clock-skew retry + sentence chunking + 25s timeout)
/// with automatic fallback to `msedge-tts`.
pub async fn synthesize_edge_tts_mp3_async(
    text: &str,
    voice_short_name: &str,
    locale: &str,
    rate: i32,
    output_mp3: &Path,
    stop_flag: Arc<AtomicBool>,
) -> anyhow::Result<bool> {
    let chunks = chunk_tts_text(text, 450);
    if chunks.is_empty() {
        anyhow::bail!("Enter text to synthesize");
    }

    EDGE_TLS_INIT.call_once(|| {
        kothok_edge_tts::init_tls();
    });

    let rate_pct = rate * 10;
    let rate_str = if rate_pct >= 0 {
        format!("+{rate_pct}%")
    } else {
        format!("{rate_pct}%")
    };

    let mut combined_mp3: Vec<u8> = Vec::new();
    for chunk in chunks {
        if stop_flag.load(Ordering::Relaxed) {
            return Ok(false);
        }
        // Sanitize XML-unsafe chars for SSML safety
        let safe_chunk = chunk
            .replace('&', " and ")
            .replace('<', " ")
            .replace('>', " ");

        let primary = tokio::time::timeout(
            std::time::Duration::from_secs(25),
            kothok_edge_tts::Engine::synthesize(
                &kothok_edge_tts::EdgeTts,
                &safe_chunk,
                voice_short_name,
                &rate_str,
                locale,
            ),
        )
        .await;

        let mut chunk_bytes = Vec::new();
        let primary_err = match primary {
            Ok(Ok(events)) => {
                for ev in events {
                    if let kothok_edge_tts::TtsEvent::Audio(b) = ev {
                        chunk_bytes.extend_from_slice(&b);
                    }
                }
                if chunk_bytes.is_empty() {
                    Some("Edge TTS returned empty audio stream".to_string())
                } else {
                    None
                }
            }
            Ok(Err(e)) => Some(format!("{e:?}")),
            Err(_) => Some("Connection timed out after 25s".to_string()),
        };

        if let Some(err_msg) = primary_err {
            // Fallback to msedge-tts with hard 25s timeout
            let v_owned = voice_short_name.to_string();
            let c_owned = safe_chunk.clone();
            let fallback_res = tokio::time::timeout(
                std::time::Duration::from_secs(25),
                tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<u8>> {
                    let voices = msedge_tts::voice::get_voices_list()
                        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
                    let selected = voices
                        .iter()
                        .find(|v| v.name.contains(&v_owned) || v.short_name.as_deref() == Some(v_owned.as_str()))
                        .or_else(|| voices.first())
                        .ok_or_else(|| anyhow::anyhow!("No Edge voices"))?;
                    let mut config = msedge_tts::tts::SpeechConfig::from(selected);
                    config.rate = rate * 10;
                    let mut client = msedge_tts::tts::client::connect()
                        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
                    let audio = client
                        .synthesize(&c_owned, &config)
                        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
                    Ok(audio.audio_bytes)
                }),
            )
            .await;

            match fallback_res {
                Ok(Ok(Ok(bytes))) if !bytes.is_empty() => chunk_bytes.extend_from_slice(&bytes),
                _ => anyhow::bail!(
                    "Edge TTS could not connect ({err_msg}). Check internet or switch to Piper Neural (100% Offline Hindi)!"
                ),
            }
        }

        combined_mp3.extend_from_slice(&chunk_bytes);
    }

    if combined_mp3.is_empty() {
        anyhow::bail!("Edge TTS produced no audio bytes");
    }
    std::fs::write(output_mp3, &combined_mp3)?;
    Ok(true)
}

/// Optional Cloud / Custom OpenAI-compatible TTS (`/v1/audio/speech`).
pub async fn synthesize_cloud_api(req: &TtsRequest, output_file: &Path) -> anyhow::Result<()> {
    if req.text.trim().is_empty() {
        anyhow::bail!("Enter text to synthesize");
    }
    let base = req.api_base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        anyhow::bail!("Configure API Base URL in App Settings first");
    }
    let url = format!("{base}/audio/speech");
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()?;

    let mut builder = client.post(&url).json(&serde_json::json!({
        "model": if req.api_model.trim().is_empty() { "tts-1" } else { req.api_model.trim() },
        "voice": if req.api_voice.trim().is_empty() { "alloy" } else { req.api_voice.trim() },
        "input": req.text,
        "response_format": output_file.extension().and_then(|e| e.to_str()).unwrap_or("mp3"),
    }));
    if !req.api_key.trim().is_empty() {
        builder = builder.bearer_auth(req.api_key.trim());
    }

    let bytes = builder.send().await?.error_for_status()?.bytes().await?;
    std::fs::write(output_file, &bytes)?;
    Ok(())
}


/// Indic Neural TTS model catalog IDs selectable in TTS Voice Studio Tab 4.
pub const INDIC_TTS_MODELS: &[(&str, &str)] = &[
    ("mithi-v1-edge", "Oomni Mithi v1 Edge (39 MB, 10 Voices)"),
    ("mithi-tiny", "Oomni Mithi Tiny (9.9 MB, 2 Voices)"),
    ("vachik-spanda-hindi-5m", "Vachik Spanda Hindi 5M (5.4 MB ONNX)"),
    ("vachik-bhava-indic-82m", "Vachik Bhava Indic 82M (42 MB, 21 Voices)"),
];

pub const MITHI_VOICE_NAMES: &[&str] = &[
    "charvi", "satvik", "ahana", "nakul", "vaidehi", "vasant",
];

fn find_python_tts() -> Option<&'static str> {
    for py in ["python", "py", "python3"] {
        let mut cmd = Command::new(py);
        hide_window(&mut cmd);
        if cmd.arg("--version").output().map(|o| o.status.success()).unwrap_or(false) {
            return Some(py);
        }
    }
    None
}

/// Synthesize offline Hindi WAV using downloaded Indic Neural TTS models (Mithi v1 Edge / Mithi Tiny / Vachik Spanda 5M / Vachik Bhava 82M).
/// Automatically installs missing Python packages (`vachik` or Mithi deps) once if needed.
pub fn synthesize_indic_tts_wav(
    models_dir: &Path,
    model_id: &str,
    voice_name: &str,
    text: &str,
    output_wav: &Path,
) -> anyhow::Result<()> {
    if text.trim().is_empty() {
        anyhow::bail!("Enter Hindi or English text to synthesize.");
    }
    let py = find_python_tts().ok_or_else(|| {
        anyhow::anyhow!("Python 3 is required to run Mithi/Vachik ONNX models (install Python 3 or use Piper Neural which needs zero Python!).")
    })?;

    if model_id.starts_with("vachik-") {
        let hf_repo = if model_id == "vachik-bhava-indic-82m" {
            "viswamaicoe/vachik-bhava-indic-82M"
        } else {
            "viswamaicoe/vachik-spanda-hindi-5M"
        };
        let script = r#"
import sys
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
import vachik
tts = vachik.from_pretrained(sys.argv[1])
audio = tts(sys.argv[2])
vachik.save_wav(sys.argv[3], audio, tts.sample_rate)
"#;
        let run_once = |py_bin: &str| {
            let mut cmd = Command::new(py_bin);
            hide_window(&mut cmd);
            cmd.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
            cmd.args(["-c", script, hf_repo, text, output_wav.to_str().unwrap_or_default()]).output()
        };
        let out = run_once(py)?;
        if !out.status.success() {
            let err_s = String::from_utf8_lossy(&out.stderr);
            if err_s.contains("ModuleNotFoundError") {
                let pkg = if model_id == "vachik-bhava-indic-82m" { "vachik[bhava]" } else { "vachik" };
                let mut pip = Command::new(py);
                hide_window(&mut pip);
                let _ = pip.args(["-m", "pip", "install", "--user", "--quiet", pkg]).output();
                let out2 = run_once(py)?;
                if out2.status.success() {
                    return Ok(());
                }
                anyhow::bail!("Vachik TTS failed: {}", String::from_utf8_lossy(&out2.stderr).trim());
            }
            anyhow::bail!("Vachik TTS failed: {}", err_s.trim());
        }
        return Ok(());
    }

    // Mithi v1 Edge or Mithi Tiny (runs local `run.py` inside models/<folder>/)
    let folder = if model_id == "mithi-tiny" { "mithi-tiny" } else { "mithi-v1-edge" };
    let model_dir = models_dir.join(folder);
    if !model_dir.is_dir() {
        anyhow::bail!("Model '{folder}' is not downloaded yet. Click Download in Model Manager first!");
    }
    let run_py = model_dir.join("run.py");
    if !run_py.exists() {
        anyhow::bail!("run.py not found in {}. Re-download '{folder}' in Model Manager.", model_dir.display());
    }
    let v_arg = if voice_name.is_empty() { "charvi" } else { voice_name };
    let run_mithi = |py_bin: &str| {
        let mut cmd = Command::new(py_bin);
        hide_window(&mut cmd);
        cmd.current_dir(&model_dir)
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .args([
                "run.py",
                "--lang", "hi",
                "--voice", v_arg,
                "--text", text,
                "--out", output_wav.to_str().unwrap_or_default(),
            ])
            .output()
    };
    let out = run_mithi(py)?;
    if !out.status.success() {
        let err_s = String::from_utf8_lossy(&out.stderr);
        if err_s.contains("ModuleNotFoundError") {
            let mut pip = Command::new(py);
            hide_window(&mut pip);
            let req = model_dir.join("requirements.txt");
            if req.exists() {
                let _ = pip.args(["-m", "pip", "install", "--user", "--quiet", "-r", req.to_str().unwrap_or_default()]).output();
            } else {
                let _ = pip.args(["-m", "pip", "install", "--user", "--quiet", "torch", "transformers", "safetensors", "numpy", "soundfile", "onnxruntime", "espeakng-loader", "phonemizer-fork", "num2words"]).output();
            }
            let out2 = run_mithi(py)?;
            if out2.status.success() {
                return Ok(());
            }
            anyhow::bail!("Mithi TTS error after installing dependencies: {}", String::from_utf8_lossy(&out2.stderr).trim());
        }
        anyhow::bail!("Mithi TTS error: {}", err_s.trim());
    }
    Ok(())
}
