use serde::{Deserialize, Serialize};

/// A single recognized word with timestamps (seconds from start of audio).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RecognizedWord {
    pub text: String,
    pub start: f32,
    pub end: f32,
    pub join: bool,
}

impl From<tinyasr::Word> for RecognizedWord {
    fn from(w: tinyasr::Word) -> Self {
        Self {
            text: w.text,
            start: w.start,
            end: w.end,
            join: w.join,
        }
    }
}

/// A grouped segment (sentence/utterance) with start/end timestamps for exports & editor navigation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TranscriptSegment {
    pub start: f32,
    pub end: f32,
    pub text: String,
    pub words: Vec<RecognizedWord>,
}

/// High-level recognition events emitted by `TinyAsrEngine`.
#[derive(Debug, Clone)]
pub enum RecognitionEvent {
    Commit(Vec<RecognizedWord>),
    Replace(Vec<RecognizedWord>),
    Partial {
        open: Vec<RecognizedWord>,
        tail: Vec<RecognizedWord>,
    },
    EndOfUtterance {
        at_secs: f32,
        probability: f32,
    },
}

/// Format a slice of TinyASR words into natural UTF-8 text, respecting `join` flags
/// (important for punctuation, newlines from TinyPar, and non-space-delimited scripts).
pub fn format_words(words: &[RecognizedWord]) -> String {
    let mut out = String::new();
    for (idx, w) in words.iter().enumerate() {
        if idx > 0 && !w.join && !out.ends_with('\n') && !w.text.starts_with('\n') {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
    out
}

/// Group word-level timestamps into subtitle/editor segments bounded by sentence endings or duration.
pub fn words_to_segments(words: &[RecognizedWord], max_segment_secs: f32) -> Vec<TranscriptSegment> {
    if words.is_empty() {
        return Vec::new();
    }

    let mut segments = Vec::new();
    let mut current: Vec<RecognizedWord> = Vec::new();

    for w in words {
        let seg_start = current.first().map(|x| x.start).unwrap_or(w.start);
        let exceeds_len = !current.is_empty() && (w.end - seg_start) >= max_segment_secs;
        let is_break = w.text.contains('\n');

        if exceeds_len {
            let text = format_words(&current).trim().to_string();
            if !text.is_empty() {
                segments.push(TranscriptSegment {
                    start: current.first().unwrap().start,
                    end: current.last().unwrap().end,
                    text,
                    words: std::mem::take(&mut current),
                });
            }
        }

        current.push(w.clone());

        let ends_sentence = w.text.ends_with('.')
            || w.text.ends_with('?')
            || w.text.ends_with('!')
            || w.text.ends_with('।')
            || is_break;

        if ends_sentence && current.len() >= 3 {
            let text = format_words(&current).trim().to_string();
            if !text.is_empty() {
                segments.push(TranscriptSegment {
                    start: current.first().unwrap().start,
                    end: current.last().unwrap().end,
                    text,
                    words: std::mem::take(&mut current),
                });
            }
        }
    }

    if !current.is_empty() {
        let text = format_words(&current).trim().to_string();
        if !text.is_empty() {
            segments.push(TranscriptSegment {
                start: current.first().unwrap().start,
                end: current.last().unwrap().end,
                text,
                words: current,
            });
        }
    }

    segments
}
