# Vaani Studio

**Native Offline AI Speech Recognition & Voice Workspace for Windows 10 & 11**

Built in **Rust** with **Slint** native desktop UI, local **SQLite** storage, **CPAL** microphone capture, **Symphonia** audio decoding, and genuine **TinyASR (API v10)** + **TinyLID** + **Silero VAD** offline inference.

- Official TinyASR Engine: https://github.com/dkaraush/tinyasr (Apache-2.0)
- Official TinyASR Models: https://huggingface.co/TelegramMessenger/TinyASR

## Key Capabilities

- **100% Offline Inference**: Zero cloud speech APIs, zero mandatory accounts, zero telemetry.
- **11-Screen Native Desktop UI**: Dashboard, Live Voice Typing, Audio Transcription Studio, Transcript Editor, Transcription History, Model Library, Language Management, Audio Settings, Performance Monitor, Application Settings, and About.
- **Verified Multilingual Support**: Hindi (`hi`), English (`en`), Punjabi (`pa`), Bengali (`bn`), Marathi (`mr`), Gujarati (`gu`), Tamil (`ta`), Telugu (`te`), Kannada (`kn`), Malayalam (`ml`), and Urdu (`ur`) mapped to official `TelegramMessenger/TinyASR` `.tzf.gz` packs. Unverified dialects (such as Bhojpuri) are not advertised or enabled.
- **Explicit Model Management**: Models are never bundled in the installer or downloaded automatically without user consent. Download `silero_vad.onnx.gz` + your desired INT4 language packs (~31–39 MB each) inside **Model Manager**; Vaani Studio decompresses `.gz` to uncompressed `.tzf`/`.onnx`/`.bin` and verifies integrity locally.
- **SQLite Persistence**: 6 indexed tables (`transcription_history`, `audio_files`, `installed_models`, `language_preferences`, `application_settings`, `processing_sessions`) with WAL mode, backup, restore, and full-text search.

## Building on Windows 10 / 11

### Prerequisites
1. **Rust Toolchain** (`>= 1.95`, Edition 2024) with `x86_64-pc-windows-msvc` target (`rustup.rs`)
2. **Visual Studio Build Tools** (Desktop development with C++)
3. *(Optional)* **Inno Setup 6** to build the Windows `.exe` installer
4. *(Optional)* **FFmpeg** in `PATH` as a fallback for uncommon audio containers beyond Symphonia's built-in WAV/MP3/FLAC/OGG/M4A support

### Build, Test & Benchmark
```powershell
# Run automated tests
cargo test --all-targets

# Run Criterion audio pipeline benchmarks
cargo bench

# Build optimized Windows release executable
cargo build --release --target x86_64-pc-windows-msvc
# Output: target\x86_64-pc-windows-msvc\release\vaani-studio.exe

# Build Windows Installer (Inno Setup 6)
iscc installer\vaani-studio.iss
# Output: dist\VaaniStudio-Setup-0.1.0-x64.exe
```

## Windows CI
Push to `main` or open a Pull Request to trigger `.github/workflows/windows-ci.yml`, which runs `cargo fmt`, `cargo clippy`, `cargo test`, builds the `x86_64-pc-windows-msvc` release `.exe`, and packages the Inno Setup installer as a downloadable GitHub Actions artifact.

## Documented Limitations & Unsupported Features
- **Single-language per recognition pass**: TinyASR API v10 requires exactly one language code per `Session` or file pass; mixed code-switched multi-language decoding within a single pass is not supported by upstream TinyASR. Enable **TinyLID Auto-Detect** to identify the primary spoken language prior to decoding.
- **No fabricated benchmarks**: Real-time factor (RTF) and memory usage vary by CPU SIMD level (`AVX-512 VNNI`, `AVX2`, `AVX`). Run `cargo bench` and observe the live **Performance Monitor** page on your target Windows laptop.
- **Audio playback scrubbing**: Basic local PCM playback is implemented in `src/audio/playback.rs`; frame-accurate waveform click-to-seek synchronization in the Slint editor is planned for v0.2.
