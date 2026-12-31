<div align="center">
  <img src="assets/vaani-studio.png" alt="Vaani Studio Logo" width="112" height="112" />
  <h1>Vaani Studio</h1>
  <p><strong>Native Offline AI Speech Recognition &amp; Voice Workspace for Windows 10 &amp; 11</strong></p>
  <p>Powered by <strong>Rust</strong> · <strong>Slint UI</strong> · <strong>TinyASR (API v10)</strong> · <strong>TinyLID</strong> · <strong>Silero VAD</strong> · <strong>SQLite</strong></p>

  <p>
    <a href="https://github.com/SudhirDevOps1/VAANI-STUDIO-OFFLINE/releases/latest">
      <img src="https://img.shields.io/github/v/release/SudhirDevOps1/VAANI-STUDIO-OFFLINE?style=for-the-badge&color=2563EB" alt="Latest Release" />
    </a>
    <a href="https://github.com/SudhirDevOps1/VAANI-STUDIO-OFFLINE/actions/workflows/windows-ci.yml">
      <img src="https://img.shields.io/github/actions/workflow/status/SudhirDevOps1/VAANI-STUDIO-OFFLINE/windows-ci.yml?style=for-the-badge&label=Windows%20CI" alt="Windows CI" />
    </a>
    <a href="https://sudhirdevops1.github.io/VAANI-STUDIO-OFFLINE/">
      <img src="https://img.shields.io/badge/Live%20Showcase-GitHub%20Pages-8B5CF6?style=for-the-badge" alt="Showcase Site" />
    </a>
    <a href="LICENSE">
      <img src="https://img.shields.io/badge/License-Apache--2.0-22C55E?style=for-the-badge" alt="License" />
    </a>
  </p>

  <p>
    <a href="https://github.com/SudhirDevOps1/VAANI-STUDIO-OFFLINE/releases/latest"><strong>⬇ Download Windows Setup (.exe)</strong></a>
    &nbsp;·&nbsp;
    <a href="https://sudhirdevops1.github.io/VAANI-STUDIO-OFFLINE/"><strong>🌐 View Product Showcase</strong></a>
    &nbsp;·&nbsp;
    <a href="docs/ARCHITECTURE.md"><strong>📐 Architecture Docs</strong></a>
  </p>
</div>

---

<div align="center">
  <img src="assets/dashboard-preview.png" alt="Vaani Studio Offline Transcription Dashboard" width="92%" />
</div>

---

## Why Vaani Studio?

- **100% Offline & Private:** Zero cloud APIs, zero API keys, zero mandatory accounts, zero telemetry. Every audio frame is processed locally on your CPU using quantized INT4 SIMD kernels.
- **Native Windows Performance:** Written in Rust + Slint (not Electron), keeping RAM usage compact and CPU inference fast on everyday laptops.
- **11 Verified Indian & English Languages:** Hindi (`hi`), English (`en`), Punjabi (`pa`), Bengali (`bn`), Marathi (`mr`), Gujarati (`gu`), Tamil (`ta`), Telugu (`te`), Kannada (`kn`), Malayalam (`ml`), and Urdu (`ur`) — strictly mapped to verified official `TelegramMessenger/TinyASR` packs.
- **Complete 11-Screen Workspace:** Overview Dashboard, Live Voice Typing, Audio Transcription Studio (WAV/MP3/FLAC/OGG/M4A batch), Transcript Editor (Find/Replace, Undo/Redo, TXT/SRT/VTT/MD/JSON export), Transcription History (SQLite FTS + Backup/Restore), Model Library, Language Settings, Audio Settings, Performance Monitor, App Settings, and About.

---

## Understanding the Models (What to Download)

Vaani Studio **never bundles large models in the installer** and **never downloads anything automatically without your consent**. Inside **Model Manager**, you can click **Quick Setup (VAD + Hindi + English)** or pick individual packs:

| Model | Role | Required? | Download Size | Languages / Purpose |
| :--- | :--- | :---: | :---: | :--- |
| **Silero VAD** (`silero_vad.onnx`) | Speech Detector | **Required** | 1.94 MB | Separates speech from silence & noise (auto-loaded by TinyASR) |
| **TinyLID** (`tinylid.bin`) | Language Auto-Detector | Optional | 3.88 MB | Automatically detects which of 78 languages is spoken |
| **TinyPar** (`tinypar.tpar`) | Smart Paragraphing | Optional | 715 kB | Inserts automatic line & paragraph breaks for long recordings |
| **Indo-Aryan Core** (`hi-mr-ur.tzf`) | ASR Speech Pack | Pick needed | 31.8 MB | **Hindi** (10.4% WER), **Marathi** (18.2% WER), **Urdu** (13.1% WER) |
| **English Pack** (`en-ru-uk.tzf`) | ASR Speech Pack | Pick needed | 33.4 MB | **English** (7.8% WER), Russian, Ukrainian |
| **Bengali Pack** (`bn.tzf`) | ASR Speech Pack | Pick needed | 35.8 MB | **Bengali** (14.4% WER) |
| **South Asian Multi** (`gu-bn-pa-si-or-as.tzf`) | ASR Speech Pack | Pick needed | 38.3 MB | **Punjabi** (16.6%), **Gujarati** (17.6%), Bengali, Odia, Assamese, Sinhala |
| **Dravidian Pack** (`ta-te-kn-ml.tzf`) | ASR Speech Pack | Pick needed | 38.7 MB | **Tamil** (25.0%), **Telugu** (21.2%), **Kannada** (19.0%), **Malayalam** (18.7%) |

> **Accuracy Transparency:** WER figures above are from TinyASR's published FLEURS benchmark table. Unverified dialects (such as Bhojpuri) are intentionally not advertised or enabled without independent evaluation.

---


### Optional Multi-Engine STT & Neural Hindi TTS Models (v0.18.0)
| Model | Engine | Size | Languages | Official Source |
| :--- | :--- | :---: | :--- | :--- |
| **Whisper.cpp Tiny** (`ggml-tiny.bin`) | Whisper.cpp | 77.7 MB | 99 languages incl. Hindi & English | [HuggingFace](https://huggingface.co/ggerganov/whisper.cpp) · [GitHub](https://github.com/ggml-org/whisper.cpp) |
| **Whisper.cpp Base** (`ggml-base.bin`) | Whisper.cpp | 148 MB | 99 languages incl. Hindi & English | [HuggingFace](https://huggingface.co/ggerganov/whisper.cpp) · [GitHub](https://github.com/ggml-org/whisper.cpp) |
| **Whisper.cpp Small** (`ggml-small.bin`) | Whisper.cpp | 488 MB | High-accuracy Hindi & Indian English | [HuggingFace](https://huggingface.co/ggerganov/whisper.cpp) · [GitHub](https://github.com/ggml-org/whisper.cpp) |
| **Piper Hindi Female (Priyamvada)** | Piper Neural TTS | 63.5 MB | Natural Offline Hindi Speech | [HuggingFace](https://huggingface.co/rhasspy/piper-voices/tree/main/hi/hi_IN/priyamvada/medium) · [GitHub](https://github.com/rhasspy/piper) |
| **Piper Hindi Male (Pratham)** | Piper Neural TTS | 63.5 MB | Natural Offline Hindi Speech | [HuggingFace](https://huggingface.co/rhasspy/piper-voices/tree/main/hi/hi_IN/pratham/medium) · [GitHub](https://github.com/rhasspy/piper) |

## Quick Start (Windows 10 / 11)

1. Download **`VaaniStudio-Setup-0.18.0-x64.exe`** from [GitHub Releases](https://github.com/SudhirDevOps1/VAANI-STUDIO-OFFLINE/releases/latest) and run the installer.
2. Open **Vaani Studio** → go to **Model Manager** → click **Quick Setup (VAD + Hindi + English)** (or download your preferred regional pack).
3. Return to **Dashboard** or **Live Voice Typing**, pick your language, and press **Start** — or drop any WAV/MP3/FLAC/OGG/M4A file into **Audio Transcription**.

---

## Building from Source (Windows x86_64 MSVC)

```powershell
# Prerequisites: Rust >= 1.95 (Edition 2024), Visual Studio Build Tools (C++), optional Inno Setup 6
cargo test --all-targets
cargo build --release --target x86_64-pc-windows-msvc
iscc installer\vaani-studio.iss
```

## Open-Source Credits & Licenses
- **TinyASR & TinyLID:** Apache-2.0 ([github.com/dkaraush/tinyasr](https://github.com/dkaraush/tinyasr) · [HuggingFace](https://huggingface.co/TelegramMessenger/TinyASR))
- **Silero VAD:** MIT License
- **Slint UI Toolkit:** GPL-3.0 / Royalty-Free Desktop License
- **Vaani Studio:** Apache-2.0 License

---

## New in v0.4.0 – v0.18.0
- **In-App Update Checker:** Automatically checks GitHub Releases on startup (and on demand) and surfaces a 1-click update pill in the TopBar whenever a new version is published.
- **TTS Voice Studio (Local + Cloud API):** Offline Windows SAPI text-to-speech (Speak Aloud & Save `.wav`) plus optional OpenAI-compatible `/v1/audio/speech` API synthesis (OpenAI, Kokoro-FastAPI, Piper HTTP).
- **Hybrid STT Option:** Offline TinyASR remains the default engine; optionally transcribe audio via any OpenAI-compatible `/v1/audio/transcriptions` endpoint (OpenAI, Groq, local `whisper.cpp`).
- **Media & Clip Studio:** Video-to-Audio extraction (`MP4/MKV/MOV/WEBM/AVI` via FFmpeg) + **pure-Rust offline Audio Clip Cutter & Normalizer** (trim `[start → end]` to `.wav` with zero external dependencies) + 1-click **Extract & Transcribe**.
- **Smooth UI Micro-Animations:** Tactile hover/press animations on buttons, language chips, sidebar nav items, and live audio equalizer bars.

---

## Special Thanks & Open-Source Credits
Huge thanks to the open-source authors and communities whose work makes **Vaani Studio** possible:
- **[TinyASR / TinyLID / TinyPar](https://github.com/dkaraush/tinyasr)** by **Dmytro Karaush** & **[TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR)** (Apache-2.0) — ultra-compact INT4 Zipformer/Zapformer offline speech recognition in pure Rust.
- **[Silero VAD](https://github.com/snakers4/silero-vad)** (MIT) — accurate voice activity detection.
- **[Slint](https://slint.dev)** (GPL-3.0 / Royalty-Free) — native Rust desktop UI toolkit.
- **[CPAL](https://github.com/RustAudio/cpal)**, **[Symphonia](https://github.com/pdeljanov/Symphonia)**, & **[Hound](https://github.com/ruuda/hound)** — cross-platform audio capture and pure-Rust decoding/WAV encoding.
- **[SQLite](https://sqlite.org)** & **[rusqlite](https://github.com/rusqlite/rusqlite)** — fast local database with WAL mode and backup/restore.
- **[FFmpeg](https://ffmpeg.org)**, **[Inno Setup](https://jrsoftware.org/isinfo.php)**, & **[Lucide Icons](https://lucide.dev)** — video extraction, Windows installer packaging, and crisp vector iconography.


## Universal Hindi Speech Research & 8 GB RAM Benchmark Blueprint
- Full verified directory of **Hindi TTS & STT models** (TinyASR, Piper, Mithi v1 Edge, Vachik Bhava 82M, SYSPIN VITS, Whisper.cpp Large-v3-Turbo Q5, Adalat AI Koyal 120M ONNX, IndicConformer, Indic-Transcribe, Indic-Speak) with exact **RAM, GPU, Creator & License audit**: see [`docs/UNIVERSAL_HINDI_SPEECH_RESEARCH_AND_PLAN.md`](docs/UNIVERSAL_HINDI_SPEECH_RESEARCH_AND_PLAN.md).
- Reproducible local hardware benchmark script (Intel i5-6300U / 8 GB RAM CPU-only): [`scripts/benchmark_hindi_8gb.py`](scripts/benchmark_hindi_8gb.py).
- **v0.18.0 Highlights:** Studio Vocal Mastering DSP (Podcast Warm / Studio Crisp Reels / Radio Deep), Manual Whisper.cpp & Vosk Model Selectors in Audio Transcription, 19 Catalog Models with RAM/GPU/Creator specs, and Manual Local Model Import (`.bin`, `.gguf`, `.onnx`, `.tzf`, `.zip`).
