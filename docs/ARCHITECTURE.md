# Vaani Studio — System Architecture

## 1. High-Level Layering

```
Slint Native UI (ui/*.slint)
        │  (non-blocking callbacks + invoke_from_event_loop)
        ▼
AppController & AppBackend (src/app/)
  ├── LiveVoiceWorker (src/transcription/live.rs)
  │     ├── AudioCapture (CPAL WASAPI -> bounded crossbeam channel)
  │     ├── Resampler (16 kHz mono f32 + 12-band RMS visualizer)
  │     ├── LanguageDetector (tinyasr::lid::Model + Silero VAD)
  │     └── TinyAsrEngine (tinyasr::Models + tinyasr::Session, API v10)
  ├── BatchFileWorker (src/transcription/batch.rs)
  │     ├── AudioDecoder (Symphonia WAV/MP3/FLAC/OGG/M4A + optional FFmpeg)
  │     └── TinyAsrEngine (chunked full-context decoding with cancellation)
  ├── ModelManager (src/models/)
  │     └── Explicit HTTPS download from HuggingFace -> flate2 gunzip -> SHA-256 + TinyASR verification
  ├── Database (src/database/)
  │     └── SQLite (WAL, 6 tables, versioned migrations, online Backup API)
  ├── Export Engine (src/export/) -> TXT, SRT, VTT, Markdown, JSON
  ├── SystemMonitor (src/performance/) -> sysinfo CPU/RAM/Disk/Process RSS
  └── Windows Integration (src/windows/) -> Per-Monitor V2 DPI, HKCU Run, TrayIcon
```

## 2. TinyASR API v10 Compliance
- **Uncompressed Runtime Artifacts**: `tinyasr::Models::load_file` streams uncompressed `.tzf` tensors from disk to avoid holding raw file buffers alongside packed INT4 weights in RAM. `ModelManager` decompresses `.tzf.gz`, `silero_vad.onnx.gz`, `tinylid.bin.gz`, and `tinypar.tpar.gz` during installation and rejects raw gzip files during verification.
- **Single-Language Enforcement**: Per `dkaraush/tinyasr` API v10 (`include/tinyasr.h`, `src/lib.rs`), `Session::new` rejects empty or comma-separated language lists. Vaani Studio either passes the user's single selected verified code or buffers ~1.5 s of speech for `tinyasr::lid::Model::detect` before opening the session.

## 3. Threading & Memory Bounds
- **UI Thread**: Strictly reserved for Slint layout/rendering. Zero disk I/O, network I/O, or ASR inference runs on the UI thread.
- **Bounded Audio Ring**: `AudioCapture` uses a bounded `crossbeam_channel::bounded(64)` channel so microphone callbacks never allocate unbounded memory if CPU inference momentarily lags.
- **Worker Threads**: Default TinyASR inference thread pool is capped at `min(available_cores, 4)` and user-configurable in **Performance Monitor** (`tinyasr::Models::set_threads`).
