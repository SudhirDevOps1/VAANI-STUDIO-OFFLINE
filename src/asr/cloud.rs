use std::path::Path;

/// Optional Cloud / Custom OpenAI-compatible STT (`/v1/audio/transcriptions`).
/// Works with OpenAI Whisper, Groq Whisper, or local/LAN whisper.cpp HTTP servers.
/// Never used automatically — only when explicitly invoked by the user.
pub async fn transcribe_via_cloud_api(
    audio_path: &Path,
    api_base_url: &str,
    api_key: &str,
    model_name: &str,
    language_code: Option<&str>,
) -> anyhow::Result<String> {
    let base = api_base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        anyhow::bail!("Cloud STT API Base URL is empty. Configure it in App Settings.");
    }
    let bytes = tokio::fs::read(audio_path).await?;
    let file_name = audio_path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "audio.wav".to_string());

    let part = reqwest::multipart::Part::bytes(bytes).file_name(file_name);
    let mut form = reqwest::multipart::Form::new()
        .part("file", part)
        .text(
            "model",
            if model_name.trim().is_empty() {
                "whisper-1".to_string()
            } else {
                model_name.trim().to_string()
            },
        );
    if let Some(lang) = language_code {
        if !lang.trim().is_empty() {
            form = form.text("language", lang.trim().to_string());
        }
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .build()?;
    let mut req = client
        .post(format!("{base}/audio/transcriptions"))
        .multipart(form);
    if !api_key.trim().is_empty() {
        req = req.bearer_auth(api_key.trim());
    }

    let json: serde_json::Value = req.send().await?.error_for_status()?.json().await?;
    let text = json
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    Ok(text)
}
