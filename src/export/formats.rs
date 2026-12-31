use std::path::Path;
use crate::asr::TranscriptSegment;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Txt,
    Srt,
    Vtt,
    Markdown,
    Json,
}

impl ExportFormat {
    pub fn from_ext(ext: &str) -> Option<Self> {
        match ext.trim().to_ascii_lowercase().as_str() {
            "txt" => Some(Self::Txt),
            "srt" => Some(Self::Srt),
            "vtt" => Some(Self::Vtt),
            "md" | "markdown" => Some(Self::Markdown),
            "json" => Some(Self::Json),
            _ => None,
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Txt => "txt",
            Self::Srt => "srt",
            Self::Vtt => "vtt",
            Self::Markdown => "md",
            Self::Json => "json",
        }
    }
}

pub fn export_transcript(
    format: ExportFormat,
    title: &str,
    language_name: &str,
    full_text: &str,
    segments: &[TranscriptSegment],
) -> anyhow::Result<String> {
    match format {
        ExportFormat::Txt => Ok(full_text.to_string()),
        ExportFormat::Markdown => {
            let mut out = format!("# {title}\n\n- **Language:** {language_name}\n\n---\n\n");
            if segments.is_empty() {
                out.push_str(full_text);
                out.push('\n');
            } else {
                for seg in segments {
                    out.push_str(&format!(
                        "**[{} – {}]** {}\n\n",
                        format_mm_ss(seg.start),
                        format_mm_ss(seg.end),
                        seg.text
                    ));
                }
            }
            Ok(out)
        }
        ExportFormat::Srt => {
            let mut out = String::new();
            if segments.is_empty() && !full_text.trim().is_empty() {
                out.push_str(&format!(
                    "1\n00:00:00,000 --> 00:00:10,000\n{}\n\n",
                    full_text.trim()
                ));
            } else {
                for (i, seg) in segments.iter().enumerate() {
                    out.push_str(&format!(
                        "{}\n{} --> {}\n{}\n\n",
                        i + 1,
                        format_srt_ts(seg.start),
                        format_srt_ts(seg.end),
                        seg.text.trim()
                    ));
                }
            }
            Ok(out)
        }
        ExportFormat::Vtt => {
            let mut out = String::from("WEBVTT\n\n");
            if segments.is_empty() && !full_text.trim().is_empty() {
                out.push_str(&format!(
                    "00:00:00.000 --> 00:00:10.000\n{}\n\n",
                    full_text.trim()
                ));
            } else {
                for seg in segments {
                    out.push_str(&format!(
                        "{} --> {}\n{}\n\n",
                        format_vtt_ts(seg.start),
                        format_vtt_ts(seg.end),
                        seg.text.trim()
                    ));
                }
            }
            Ok(out)
        }
        ExportFormat::Json => {
            let payload = serde_json::json!({
                "title": title,
                "language": language_name,
                "text": full_text,
                "segments": segments,
            });
            Ok(serde_json::to_string_pretty(&payload)?)
        }
    }
}

pub fn write_export_file(
    path: &Path,
    format: ExportFormat,
    title: &str,
    language_name: &str,
    full_text: &str,
    segments: &[TranscriptSegment],
) -> anyhow::Result<()> {
    let content = export_transcript(format, title, language_name, full_text, segments)?;
    std::fs::write(path, content)?;
    Ok(())
}

fn format_mm_ss(secs: f32) -> String {
    let total = secs.max(0.0).round() as u32;
    format!("{:02}:{:02}", total / 60, total % 60)
}

fn format_srt_ts(secs: f32) -> String {
    let ms_total = (secs.max(0.0) * 1000.0).round() as u64;
    let hrs = ms_total / 3_600_000;
    let mins = (ms_total % 3_600_000) / 60_000;
    let s = (ms_total % 60_000) / 1_000;
    let ms = ms_total % 1_000;
    format!("{hrs:02}:{mins:02}:{s:02},{ms:03}")
}

fn format_vtt_ts(secs: f32) -> String {
    format_srt_ts(secs).replace(',', ".")
}
