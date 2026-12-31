use std::path::Path;
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Supported translation languages (code, English name, Hindi name).
pub const TRANSLATE_LANGS: &[(&str, &str, &str)] = &[
    ("en", "English", "अंग्रेज़ी (English)"),
    ("hi", "Hindi", "हिंदी (Hindi)"),
    ("bn", "Bengali", "बंगाली (Bengali)"),
    ("mr", "Marathi", "मराठी (Marathi)"),
    ("gu", "Gujarati", "गुजराती (Gujarati)"),
    ("pa", "Punjabi", "पंजाबी (Punjabi)"),
    ("ta", "Tamil", "तमिल (Tamil)"),
    ("te", "Telugu", "तेलुगु (Telugu)"),
    ("kn", "Kannada", "कन्नड़ (Kannada)"),
    ("ml", "Malayalam", "मलयालम (Malayalam)"),
    ("ur", "Urdu", "उर्दू (Urdu)"),
];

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

/// Split long translation text into clean chunks (<= 450 chars) so both local & online engines stay fast and safe.
pub fn chunk_translate_text(text: &str, max_chars: usize) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let limit = max_chars.max(100);
    let mut out = Vec::new();
    let mut cur = String::new();
    for line in trimmed.lines() {
        let l = line.trim();
        if l.is_empty() {
            continue;
        }
        if !cur.is_empty() && cur.chars().count() + l.chars().count() + 1 > limit {
            out.push(cur.trim().to_string());
            cur.clear();
        }
        if !cur.is_empty() {
            cur.push('\n');
        }
        cur.push_str(l);
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// Engine 0: Offline local translation via cloned/imported `sulabhkatiyar/indic-translate-mini`.
pub fn translate_offline_indic_mini(
    models_dir: &Path,
    text: &str,
    src_lang: &str,
    tgt_lang: &str,
) -> anyhow::Result<String> {
    if text.trim().is_empty() {
        anyhow::bail!("Enter text to translate.");
    }
    let model_dir = models_dir.join("indic-translate-mini");
    if !model_dir.is_dir() {
        anyhow::bail!(
            "Offline model 'indic-translate-mini' not found in {}. Clone `huggingface.co/sulabhkatiyar/indic-translate-mini` into that folder (or use Free Instant Online mode).",
            model_dir.display()
        );
    }
    let py = find_python().ok_or_else(|| {
        anyhow::anyhow!("Python 3 required to run local indic-translate-mini (or use Free Instant Online mode).")
    })?;
    let mut cmd = Command::new(py);
    hide_window(&mut cmd);
    let code_dir = model_dir.join("code");
    let mut child = cmd
        .env("PYTHONPATH", code_dir.to_string_lossy().to_string()).env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8")
        .args([
            "-m",
            "itm.infer",
            "--model",
            model_dir.to_str().unwrap_or_default(),
            "--src",
            src_lang,
            "--tgt",
            tgt_lang,
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        stdin.write_all(text.as_bytes())?;
        stdin.write_all(b"\n")?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        let err_s = String::from_utf8_lossy(&out.stderr).to_string();
        if err_s.contains("ModuleNotFoundError") {
            // Auto-install required lightweight Python runtime deps once and retry seamlessly!
            let req_txt = code_dir.join("requirements.txt");
            let mut pip = Command::new(py);
            hide_window(&mut pip);
            pip.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
            if req_txt.exists() {
                let _ = pip.args(["-m", "pip", "install", "--user", "--quiet", "-r", req_txt.to_str().unwrap_or_default()]).output();
            } else {
                let _ = pip.args(["-m", "pip", "install", "--user", "--quiet", "sentencepiece", "onnxruntime", "numpy"]).output();
            }
            // Retry translation immediately
            let mut retry_cmd = Command::new(py);
            hide_window(&mut retry_cmd);
            let mut rchild = retry_cmd
                .env("PYTHONPATH", code_dir.to_string_lossy().to_string())
                .env("PYTHONUTF8", "1")
                .env("PYTHONIOENCODING", "utf-8")
                .args([
                    "-m", "itm.infer",
                    "--model", model_dir.to_str().unwrap_or_default(),
                    "--src", src_lang,
                    "--tgt", tgt_lang,
                ])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()?;
            if let Some(mut stdin) = rchild.stdin.take() {
                use std::io::Write;
                stdin.write_all(text.as_bytes())?;
                stdin.write_all(b"
")?;
            }
            let rout = rchild.wait_with_output()?;
            if rout.status.success() {
                return Ok(String::from_utf8_lossy(&rout.stdout).trim().to_string());
            }
            anyhow::bail!("indic-translate-mini error after auto-install: {}", String::from_utf8_lossy(&rout.stderr).trim());
        }
        anyhow::bail!("indic-translate-mini error: {}", err_s.trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Engine 1: Offline Hinglish / Romanized Indic -> English via `altslate/indic-chat-mt-small` (Apache-2.0).
pub fn translate_offline_altslate_hinglish(models_dir: &Path, text: &str) -> anyhow::Result<String> {
    if text.trim().is_empty() {
        anyhow::bail!("Enter Hinglish or Hindi text to translate to English.");
    }
    let local_dir = models_dir.join("indic-chat-mt-small");
    let model_ref = if local_dir.is_dir() {
        local_dir.to_string_lossy().to_string()
    } else {
        "altslate/indic-chat-mt-small".to_string()
    };
    let py = find_python().ok_or_else(|| {
        anyhow::anyhow!("Python 3 + transformers required for local altslate/indic-chat-mt-small (or use Free Instant Online mode).")
    })?;
    let script = r#"
import sys
sys.stdout.reconfigure(encoding="utf-8", errors="replace")
from transformers import AutoTokenizer, AutoModelForSeq2SeqLM
tok = AutoTokenizer.from_pretrained(sys.argv[1])
mod = AutoModelForSeq2SeqLM.from_pretrained(sys.argv[1])
inp = tok(sys.argv[2], return_tensors="pt", truncation=True)
out = mod.generate(**inp, max_new_tokens=256)
print(tok.decode(out[0], skip_special_tokens=True))
"#;
    let mut cmd = Command::new(py);
    hide_window(&mut cmd);
    cmd.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
    let out = cmd.args(["-c", script, &model_ref, text]).output()?;
    if !out.status.success() {
        anyhow::bail!(
            "altslate/indic-chat-mt-small requires `pip install transformers torch` (or switch to Free Instant Online mode). Details: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Engine 2: Free Instant Online Translation (clearly marked Online — requires internet, zero API key needed).
pub async fn translate_online_free(
    text: &str,
    src_lang: &str,
    tgt_lang: &str,
) -> anyhow::Result<String> {
    let chunks = chunk_translate_text(text, 450);
    if chunks.is_empty() {
        anyhow::bail!("Enter text to translate.");
    }
    if src_lang == tgt_lang {
        return Ok(text.trim().to_string());
    }

    let client = reqwest::Client::builder()
        .user_agent("VaaniStudio/0.13.0")
        .timeout(std::time::Duration::from_secs(20))
        .build()?;

    let mut results = Vec::new();
    for chunk in chunks {
        let resp = client
            .get("https://api.mymemory.translated.net/get")
            .query(&[
                ("q", chunk.as_str()),
                ("langpair", &format!("{src_lang}|{tgt_lang}")),
            ])
            .send()
            .await?
            .error_for_status()?
            .json::<serde_json::Value>()
            .await?;

        let translated = resp["responseData"]["translatedText"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_string();
        if translated.is_empty() {
            anyhow::bail!("Online translator returned an empty response.");
        }
        results.push(translated);
    }

    Ok(results.join("\n"))
}
