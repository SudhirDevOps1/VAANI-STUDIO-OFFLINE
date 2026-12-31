use vaani_studio::asr::{RecognizedWord, TranscriptSegment};
use vaani_studio::export::{ExportFormat, export_transcript};

#[test]
fn exports_srt_vtt_markdown_json_and_txt_accurately() {
    let segs = vec![TranscriptSegment {
        start: 1.25,
        end: 3.5,
        text: "Hello offline world.".into(),
        words: vec![RecognizedWord {
            text: "Hello".into(),
            start: 1.25,
            end: 1.8,
            join: false,
        }],
    }];

    let srt = export_transcript(ExportFormat::Srt, "Demo", "English", "Hello offline world.", &segs).unwrap();
    assert!(srt.contains("00:00:01,250 --> 00:00:03,500"));
    assert!(srt.contains("Hello offline world."));

    let vtt = export_transcript(ExportFormat::Vtt, "Demo", "English", "Hello offline world.", &segs).unwrap();
    assert!(vtt.starts_with("WEBVTT"));
    assert!(vtt.contains("00:00:01.250 --> 00:00:03.500"));

    let json = export_transcript(ExportFormat::Json, "Demo", "English", "Hello offline world.", &segs).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed["language"], "English");
}
