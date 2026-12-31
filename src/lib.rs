//! Vaani Studio core library.
//!
//! All speech recognition, language identification, audio capture/decoding,
//! SQLite persistence, model management, hardware compatibility, and export logic
//! live here so both the native Slint desktop executable (`src/main.rs`) and
//! automated tests / Criterion benchmarks share the exact same implementation.

pub mod app;
pub mod asr;
pub mod audio;
pub mod database;
pub mod export;
pub mod hardware;
pub mod language;
pub mod media;
pub mod models;
pub mod performance;
pub mod settings;
pub mod transcription;
pub mod translate;
pub mod tts;
pub mod updater;
pub mod windows;
