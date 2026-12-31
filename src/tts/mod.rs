use futures_util::StreamExt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const PIPER_WINDOWS_ZIP_URL: &str =
    "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip";

/// Curated free Microsoft Edge Neural voices (Hindi, Indian English & Indian regional languages).
pub const EDGE_NEURAL_VOICES: &[(&str, &str)] = &[
    ("hi-IN-SwaraNeural", "Hindi Female (Swara Neural)"),
    ("hi-IN-MadhurNeural", "Hindi Male (Madhur Neural)"),
    ("en-IN-NeerjaNeural", "Indian English Female (Neerja)"),
    ("en-IN-PrabhatNeural", "Indian English Male (Prabhat)"),
    ("bn-IN-TanishaaNeural", "Bengali Female (Tanishaa)"),
    ("mr-IN-AarohiNeural", "Marathi Female (Aarohi)"),
    ("ta-IN-PallaviNeural", "Tamil Female (Pallavi)"),
    ("te-IN-ShrutiNeural", "Telugu Female (Shruti)"),
    ("gu-IN-DhwaniNeural", "Gujarati Female (Dhwani)"),
    ("ur-IN-GulNeural", "Urdu Female (Gul)"),
];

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
    if Command::new("piper").arg("--help").output().map(|o| o.status.success()).unwrap_or(false) {
        return Some(PathBuf::from("piper"));
    }
    None
}

/// 1-Click download & extract official Windows `piper_windows_amd64.zip` into `AppData\Local\VaaniStudio\engines\`.
pub async fn install_piper_windows_engine(data_dir: &Path) -> anyhow::Result<PathBuf> {
    let engines_dir = data_dir.join("engines");
    std::fs::create_dir_all(&engines_dir)?;
    let zip_path = engines_dir.join("piper_windows_amd64.zip");

    let client = reqwest::Client::builder()
        .user_agent("VaaniStudio/0.8.0")
        .timeout(std::time::Duration::from_secs(180))
        .build()?;
    let resp = client.get(PIPER_WINDOWS_ZIP_URL).send().await?.error_for_status()?;
    let mut f = std::fs::File::create(&zip_path)?;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        f.write_all(&chunk?)?;
    }
    f.flush()?;
    drop(f);

    crate::models::manager::extract_zip(&zip_path, &engines_dir)?;
    let _ = std::fs::remove_file(&zip_path);

    let exe = engines_dir.join("piper").join("piper.exe");
    if !exe.exists() {
        anyhow::bail!("Extracted piper_windows_amd64.zip but piper.exe was not found");
    }
    Ok(exe)
}

/// Play any synthesized WAV or MP3 file aloud through Windows speakers using Symphonia + CPAL.
pub fn play_audio_file_blocking(path: &Path) -> anyhow::Result<()> {
    let decoded = crate::audio::decode_audio_file(path)?;
    let player = crate::audio::playback::AudioPlayer::play_pcm(decoded.pcm_16khz)?;
    while !player.is_finished() {
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
    Ok(())
}

/// List installed offline Windows SAPI voices.
pub fn list_local_windows_voices() -> Vec<String> {
    #[cfg(target_os = "windows")]
    {
        let script = "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).GetInstalledVoices() | ForEach-Object { $_.VoiceInfo.Name }";
        if let Ok(out) = Command::new("powershell")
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

/// Speak text aloud offline via Windows SAPI (`System.Speech.Synthesis`).
pub fn speak_local_windows(text: &str, voice: &str, rate: i32, volume: i32) -> anyhow::Result<()> {
    if text.trim().is_empty() {
        anyhow::bail!("Enter text to speak");
    }
    #[cfg(target_os = "windows")]
    {
        let safe_text = text.replace('\'', "''");
        let safe_voice = voice.replace('\'', "''");
        let clamped_rate = rate.clamp(-10, 10);
        let clamped_vol = volume.clamp(0, 100);
        let voice_cmd = if !voice.is_empty() && voice != "System Default Voice" {
            format!("try {{ $s.SelectVoice('{safe_voice}') }} catch {{}}; ")
        } else {
            String::new()
        };
        let script = format!(
            "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; {voice_cmd}$s.Rate = {clamped_rate}; $s.Volume = {clamped_vol}; $s.Speak('{safe_text}');"
        );
        let status = Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .status()?;
        if !status.success() {
            anyhow::bail!("Windows local TTS exited with status {status}");
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (voice, rate, volume);
        anyhow::bail!("Local Windows SAPI TTS is available on Windows 10/11")
    }
}

/// Synthesize offline WAV via Windows SAPI.
pub fn synthesize_local_wav(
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
        let safe_text = text.replace('\'', "''");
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
            "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; {voice_cmd}$s.Rate = {clamped_rate}; $s.Volume = {clamped_vol}; $s.SetOutputToWaveFile('{safe_path}'); $s.Speak('{safe_text}'); $s.Dispose();"
        );
        let status = Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .status()?;
        if !status.success() {
            anyhow::bail!("Windows SAPI WAV export failed with status {status}");
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (voice, rate, volume, output_wav);
        anyhow::bail!("Local Windows SAPI WAV synthesis is available on Windows 10/11")
    }
}

/// Synthesize offline neural Hindi/English WAV using managed `piper.exe` + downloaded `.onnx` model.
pub fn synthesize_piper_wav(
    data_dir: &Path,
    text: &str,
    model_onnx_path: &Path,
    output_wav: &Path,
) -> anyhow::Result<()> {
    if text.trim().is_empty() {
        anyhow::bail!("Enter text to synthesize");
    }
    if !model_onnx_path.exists() {
        anyhow::bail!("Piper voice model not installed. Download Piper Hindi Female/Male in Model Manager.");
    }
    let piper_bin = find_piper_executable(data_dir).ok_or_else(|| {
        anyhow::anyhow!("Piper engine not installed yet. Click 'Install Piper Engine (22 MB)' above!")
    })?;

    let mut cmd = Command::new(&piper_bin);
    if let Some(parent) = piper_bin.parent() {
        if parent.exists() {
            cmd.current_dir(parent);
        }
    }
    let mut child = cmd
        .args([
            "--model",
            model_onnx_path.to_str().unwrap_or_default(),
            "--output_file",
            output_wav.to_str().unwrap_or_default(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        anyhow::bail!("Piper TTS failed: {}", String::from_utf8_lossy(&out.stderr));
    }
    Ok(())
}

/// Synthesize ultra-natural free Microsoft Edge Neural TTS (Hindi, Indian English, etc.) via pure-Rust `msedge-tts`!
pub fn synthesize_edge_tts_mp3(
    text: &str,
    voice_short_name: &str,
    rate: i32,
    output_mp3: &Path,
) -> anyhow::Result<()> {
    if text.trim().is_empty() {
        anyhow::bail!("Enter text to synthesize");
    }
    let voices = msedge_tts::voice::get_voices_list()
        .map_err(|e| anyhow::anyhow!("Edge TTS voice fetch failed (internet required): {e:?}"))?;
    let selected = voices
        .iter()
        .find(|v| v.name.contains(voice_short_name) || v.short_name.as_deref() == Some(voice_short_name))
        .or_else(|| voices.first())
        .ok_or_else(|| anyhow::anyhow!("No Edge TTS voices returned"))?;

    let mut config = msedge_tts::tts::SpeechConfig::from(selected);
    config.rate = rate * 10; // e.g. +2 -> +20%
    let mut client = msedge_tts::tts::client::connect()
        .map_err(|e| anyhow::anyhow!("Edge TTS connect failed: {e:?}"))?;
    let audio = client
        .synthesize(text, &config)
        .map_err(|e| anyhow::anyhow!("Edge TTS synthesis failed: {e:?}"))?;
    std::fs::write(output_mp3, &audio.audio_bytes)?;
    Ok(())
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
