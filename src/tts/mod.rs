use std::path::Path;
use std::process::Command;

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

/// List installed offline Windows SAPI voices (zero external dependencies on Windows 10/11).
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

/// Synthesize offline WAV audio via Windows SAPI (`SetOutputToWaveFile`).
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

/// Optional Cloud / Custom OpenAI-compatible TTS (`/v1/audio/speech` — works with OpenAI, Kokoro-FastAPI, Piper HTTP, etc.).
pub async fn synthesize_cloud_api(req: &TtsRequest, output_file: &Path) -> anyhow::Result<()> {
    if req.text.trim().is_empty() {
        anyhow::bail!("Enter text to synthesize");
    }
    let base = req.api_base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        anyhow::bail!("Configure API Base URL (e.g. https://api.openai.com/v1) in App Settings or TTS Studio");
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

/// Optional offline neural Hindi/English TTS using `piper` CLI + downloaded `.onnx` voice.
pub fn synthesize_piper_wav(
    text: &str,
    model_onnx_path: &Path,
    output_wav: &Path,
) -> anyhow::Result<()> {
    use std::io::Write;
    use std::process::Stdio;
    if text.trim().is_empty() {
        anyhow::bail!("Enter text to synthesize");
    }
    if !model_onnx_path.exists() {
        anyhow::bail!("Piper voice model not installed. Download a Piper Hindi voice in Model Manager.");
    }
    let mut child = Command::new("piper")
        .args([
            "--model",
            model_onnx_path.to_str().unwrap_or_default(),
            "--output_file",
            output_wav.to_str().unwrap_or_default(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| anyhow::anyhow!("piper.exe not found in PATH. Install from https://github.com/rhasspy/piper/releases"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        anyhow::bail!("Piper TTS failed: {}", String::from_utf8_lossy(&out.stderr));
    }
    Ok(())
}
