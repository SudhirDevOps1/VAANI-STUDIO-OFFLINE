# Universal Hindi Natural Speech Studio — Complete Research, Hardware Compatibility, Architecture & Implementation Plan

> **Audit Date:** December 31, 2026  
> **Target Reference Hardware:** Intel Core i5-6300U (2C/4T, Skylake, AVX2) | 8 GB RAM | Intel HD Graphics 520 | Windows 10/11 64-bit | 512 GB SSD  
> **Scientific Integrity Policy:** Every repository, parameter count, file size, license, and published metric below comes strictly from verified official GitHub / Hugging Face sources. Unmeasured local benchmarks are marked **`NOT MEASURED ON TARGET HARDWARE`**, and unconfirmed model names are marked **`NOT VERIFIED`**. Cloud services are strictly separated from offline models.

---

## Document A: Complete Hindi TTS Research Directory

### A1. Lightweight & CPU-Friendly Offline Hindi TTS (Recommended for 4 GB – 8 GB RAM Laptops)

| Model | Official Source | Params / Weight Size | Quantization | Est. Peak RAM | GPU Needed? | Voices / Sample Rate | Devanagari / Roman / Hinglish / Bhojpuri | Published Metrics | License & Status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Oomni Mithi Tiny** | [Oomni/mithi-tiny](https://huggingface.co/Oomni/mithi-tiny) | 13.2M / **9.9 MB** | INT8 + INT4 safetensors | ~250–400 MB (w/ Python runtime) | CPU Only ✓ | 2 voices (Satvik M, Charvi F), 24 kHz | Dev ✓ / Roman: Limited / Hinglish: Partial / Bhojpuri: NOT VERIFIED | No formal MOS (`NOT LISTENING-VERIFIED`) | **Apache-2.0** (Commercial ✓), Active (Late 2026) |
| **Oomni Mithi v1 Edge** | [Oomni/mithi-v1-edge](https://huggingface.co/Oomni/mithi-v1-edge) | 47.6M / **39 MB** (46 MB w/ tokenizer; ONNX 18+10.5 MB) | INT8 decoder, INT4 encoder, BF16 voice emb, ONNX | ~300–500 MB (ONNX) | CPU Only ✓ (Laptop/RPi/Browser) | **10 voices** (5M, 5F) × 11 Indian langs, 24 kHz | Dev ✓ / Roman: Limited / Hinglish: Partial / Bhojpuri: NOT VERIFIED | Card explicitly states: no MOS yet (`NOT LISTENING-VERIFIED`); flatter prosody than Flash | **Apache-2.0** (Commercial ✓), Active (Nov 2026) |
| **Vachik Bhava Indic 82M** | [viswamaicoe/vachik-bhava-indic-82M](https://huggingface.co/viswamaicoe/vachik-bhava-indic-82M) | 82M (Kokoro-82M) / **42.1 MB** | 4-bit (190 tensors) + 8-bit (15 tensors) + FP32 | ~350–600 MB | CPU Only ✓ (RTF 0.36 on 8-thread ARM CPU) | 21 voices across 7 Indic langs + Indian EN (`hi_alpha_f`, `hi_psi_m`), 24 kHz | Dev ✓ / Roman: No / Hinglish: **Rejects Latin words inside Indic** / Bhojpuri: No | Unseen call-centre Hindi CER **1.37%**, predicted MOS **3.66** (author eval) | **Apache-2.0** base (Check repo license for weights), Active (Dec 2026) |
| **Piper Neural Hindi (Priyamvada / Pratham)** | [rhasspy/piper-voices](https://huggingface.co/rhasspy/piper-voices) / [rhasspy/piper](https://github.com/rhasspy/piper) | ~15–20M VITS / **63.5 MB** per voice | FP32 ONNX (native C++ `piper.exe`, 22.5 MB runtime) | **~180 MB** (lowest total runtime footprint!) | CPU Only ✓ (Very Fast) | 2 Hindi voices (Priyamvada F, Pratham M) + EN voices, 22.05 kHz | Dev ✓ / Roman: No / Hinglish: Weak / Bhojpuri: No | `NOT LISTENING-VERIFIED` (no formal MOS; fast, clean, slightly robotic on long passages) | **MIT / CC** (Commercial ✓), Stable / Mature |
| **SYSPIN VITS Hindi (Female / Male)** | IISc SPIRE Lab (`SYSPIN/vits_Hindi_Female`, `Male`); community XRT: [XformAI-india/SYSPIN-voices-xrt](https://huggingface.co/XformAI-india/SYSPIN-voices-xrt) | VITS / **333 MB** original (42.8 MB community Q8) | FP32 original; Q8–Q3 community XRT | ~500–800 MB | CPU Only ✓ | Hindi Female & Male, 22.05 kHz | Dev ✓ / Roman: No / Hinglish: Limited / Bhojpuri: No | In Vachik comparison: Hindi CER **1.62%**, predicted MOS **3.87** | **CC-BY-4.0** (Attribution required; Commercial ✓), Maintained |
| **Oomni Mithi v1 / v2 Flash** | [Oomni/mithi-v1-flash](https://huggingface.co/Oomni/mithi-v1-flash) | 99.1M / **197 MB** | BF16 safetensors | ~700 MB – 1.2 GB | CPU OK (4 threads) / GPU faster | v1: 2 voices; v2: 10 voices × 11 langs, 24 kHz | Dev ✓ / Roman: Limited / Hinglish: Partial / Bhojpuri: No | No formal MOS (`NOT LISTENING-VERIFIED`); more natural than Mithi Edge per authors | **Apache-2.0** (Commercial ✓), Active (Nov 2026) |

### A2. Medium & Advanced Offline Hindi TTS (Recommended for 16 GB – 32 GB RAM / NVIDIA GPU)

| Model | Official Source | Params / Weight Size | Est. Peak RAM / VRAM | GPU Needed? | Capabilities & Limitations | License & Status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **IndicVoice-82M** | [Bindkushal/IndicVoice-82M](https://huggingface.co/Bindkushal/IndicVoice-82M) | 82M (Kokoro-82M + native `indic-g2p`) / ~327 MB | ~700 MB – 1.2 GB | CPU OK | GSoC 2026 (Sugar Labs) community model; `NOT LISTENING-VERIFIED` | **Apache-2.0**, Active (2026) |
| **Kokoro-82M (Official)** | [hexgrad/Kokoro-82M](https://huggingface.co/hexgrad/Kokoro-82M) | 82M / 327 MB | ~700 MB – 1.2 GB | CPU OK | 2F + 2M Hindi voices via `espeak-ng hi`; **weak Hindi training data (`H hours`)** | **Apache-2.0**, Active |
| **AI4Bharat Indic Parler-TTS** | [ai4bharat/indic-parler-tts](https://huggingface.co/ai4bharat/indic-parler-tts) | ~0.9B / ~3.6 GB FP32 | ~4–6 GB RAM / 4 GB+ VRAM | **GPU Strongly Recommended** (very slow on i5-6300U CPU) | 21 langs, 69 voices, text-prompt emotion/style control, 44.1 kHz DAC. Superseded by Indic-Speak. | **Apache-2.0**, Maintained (superseded) |
| **AI4Bharat IndicF5** | [ai4bharat/IndicF5](https://huggingface.co/ai4bharat/IndicF5) | F5-TTS flow matching (~330M) / Gated | ~3–5 GB RAM / 4 GB+ VRAM | **GPU Strongly Recommended** | Zero-shot reference-audio voice cloning for 11 Indian langs; gated HF repo. Superseded by Indic-Speak. | **MIT** (Gated), Maintained (superseded) |
| **Bodhan AI Indic-Speak** | [bodhan-ai/indic-speak](https://huggingface.co/bodhan-ai/indic-speak) | **3B params** / Gated (~6 GB+ BF16) | **8–12 GB+ RAM / 8 GB+ VRAM** | **GPU Required** (Incompatible w/ 8 GB CPU-only) | 22 Indian languages, flagship successor to IndicF5 & Indic Parler-TTS. | **Bodhan AI Open Model License** (Custom — restrictions on hosting/large-scale commercial use), Active (Sep 2026) |
| **Coqui XTTS-v2 / F5-TTS / StyleTTS2 Hindi** | Community checkpoints only | 300M–500M+ | 3–6 GB RAM | GPU Recommended | **Coqui AI company shut down** (CPML non-commercial license on XTTS-v2!). Official F5-TTS/StyleTTS2 lack native Hindi; community fine-tunes vary widely. | XTTS-v2: **CPML (Non-Commercial)**; F5/StyleTTS2: MIT |

### A3. Cloud-Only TTS (Strictly Separated from Offline)
- **Microsoft Edge Neural TTS (`hi-IN-SwaraNeural`, `hi-IN-MadhurNeural`, `Ava/Andrew Multilingual`)**: **Internet Required** (undocumented consumer Read Aloud WebSocket, zero local RAM/GPU, NOT offline, NOT guaranteed commercial SLA).

### A4. Ultra-Lightweight Sub-15 MB Hindi TTS (Newly Verified Dec 2026!)

| Model | Official Hugging Face Source | Params / Weight Size | Voices & Controls | Runtime & CPU | Published Metrics | License & Status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Vachik Spanda Hindi 5M** | [viswamaicoe/vachik-spanda-hindi-5M](https://huggingface.co/collections/viswamaicoe/vachik-tts) | ~5M / **5.4 MB** (INT8 ONNX; 1M variant is **0.97 MB**) | 1 Female voice, 16 kHz, streaming (no emotion control, no code-mixing/digits) | Pure **ONNX Runtime** (no PyTorch), **RTF 0.04 on 1 CPU thread!** | Unseen Hindi call-centre: CER **0.26%**, predicted MOS **3.93** (UTMOS22) | **CC-BY-4.0** (Commercial ✓ w/ attribution), Active (Dec 2026) |
| **Tiny Voca Hindi / Indic 30M** | [RL10x/tiny-voca-hindi](https://huggingface.co/RL10x/tiny-voca-hindi) / [RL10x/tiny-voca-indic-30m](https://huggingface.co/RL10x/tiny-voca-indic-30m) | 9.7M (~11.1 MB) / 29.5M (14 Indian langs) | 1 Female voice per language, **8 speaking styles** | CPU ✓ | `NOT LISTENING-VERIFIED` | Check model card license, Active (Jun 2026) |
| **Laghu TTS 7M Hindi** | [Abhay2310/laghu-tts-7m-hindi](https://huggingface.co/Abhay2310/laghu-tts-7m-hindi) ([Demo Space](https://huggingface.co/spaces/Abhay2310/laghu-tts-7m-hindi)) | 7M (~8.8 MB) | Male & Female Devanagari Hindi | CPU ✓ | `NOT LISTENING-VERIFIED` | Check model card license, Active (Dec 2026) |

---

## Document B: Complete Hindi STT / ASR Research Directory

> **Important Distinction:** `whisper.cpp`, `faster-whisper` (CTranslate2), `ONNX Runtime`, and `NVIDIA NeMo` are **inference runtimes**, NOT trained speech models. Trained models (Whisper, TinyASR, Koyal, IndicConformer, etc.) run inside these runtimes.

### B1. Lightweight Offline Hindi STT (Ideal for 4 GB – 8 GB RAM CPU-Only)

| Model | Official Source | Params / File Size | Runtime | Est. Peak RAM | GPU Needed? | Hindi / Hinglish / Bhojpuri | Published Accuracy | License & Status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **TinyASR (`hi-mr-ur`)** | [dkaraush/tinyasr](https://github.com/dkaraush/tinyasr) / [TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR) | Compact transducer / **31.8 MB** (+1.94 MB Silero VAD) | Native Rust (built-in, zero deps) | **~120 MB** | CPU Only ✓ (Real-time live mic) | Dev ✓ / Roman: No / Hinglish: Partial / Bhojpuri: Unclaimed | Published Hindi WER **10.4%** (TelegramMessenger eval) | **Apache-2.0**, Active |
| **Vosk Small Hindi (`0.22`)** | [alphacephei.com/vosk/models](https://alphacephei.com/vosk/models) | Kaldi TDNN / **42.4 MB** | Kaldi / Vosk | ~250 MB | CPU Only ✓ | Dev ✓ / Roman: No / Hinglish: Weak / Bhojpuri: No | `NOT VERIFIED` on modern Hindi benchmarks | **Apache-2.0**, Mature (2022 checkpoint) |
| **Whisper Tiny / Base (GGML)** | [ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp) | 39M (77.7 MB) / 74M (148 MB) | `whisper.cpp` or `faster-whisper` | 390–500 MB | CPU Only ✓ | Dev ✓ / Roman: Occasional / Hinglish: Basic / Bhojpuri: Weak | Higher Hindi WER than Small/Turbo | **MIT**, Active |
| **Adalat AI Koyal Hindi 120M** | [adalat-ai/koyal-hi-120m-1.0](https://huggingface.co/adalat-ai/koyal-hi-120m-1.0) & [ONNX](https://huggingface.co/adalat-ai/koyal-hi-120m-1.0-onnx) | **120M** (MahaDhwani Conformer) / ~480 MB FP32 (ONNX avail.) | NeMo or **ONNX Runtime** | ~600 MB – 1.0 GB | CPU Only ✓ (Offline batch) | **Rich Orthography Dev ✓ (punctuation + formatted numerals!)** / Bhojpuri: NOT VERIFIED | **9.03 WER** vs 15.29 Whisper-small on SCRIBE Hindi benchmark | **CC-BY-4.0** (Commercial ✓ w/ attribution), Active (Nov 2026) |

### B2. Medium Offline Hindi STT (8 GB – 16 GB RAM)

| Model | Official Source | Params / File Size | Runtime | Est. Peak RAM | GPU Needed? | Notes & Limitations | License |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Whisper Small (GGML / INT8)** | [ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp) | 244M / 488 MB (Q5: ~190 MB) | `whisper.cpp` / `faster-whisper` | ~1.0 GB | CPU OK (8 GB RAM) | Solid Hindi & Hinglish; slower than TinyASR on i5-6300U | **MIT** |
| **Whisper Large-v3-Turbo Q5_0** | [ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp) | 809M / **574 MB** (Q5_0) | `whisper.cpp` | **~1.5 GB** | CPU OK (8 GB RAM, batch only) / GPU faster | **Best 8GB-safe Hinglish & Hindi accuracy** in `whisper.cpp`! | **MIT** |
| **Whisper Medium (GGML)** | [ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp) | 769M / 1.53 GB | `whisper.cpp` / `faster-whisper` | ~2.6 GB | Borderline on 8 GB CPU; better on 16 GB / GPU | Slow on 2-core i5-6300U | **MIT** |
| **AI4Bharat IndicConformer 600M** | [ai4bharat/indic-conformer-600m-multilingual](https://huggingface.co/ai4bharat/indic-conformer-600m-multilingual) | 600M / ~2.4 GB FP32 (community GGUF exists) | ONNX / NeMo | ~2.5–3.5 GB | Borderline on 8 GB CPU; 16 GB / GPU best | 22 Indian languages, CTC+RNNT, gated HF repo; superseded by Indic-Transcribe | **MIT** (Gated) |
| **Salesken FastConformer Hindi** | [salesken/Hindi-FastConformer-Streaming-ASR](https://huggingface.co/salesken/Hindi-FastConformer-Streaming-ASR) | ~114M FastConformer Large | NVIDIA NeMo | ~1.2–2.0 GB | CPU OK / GPU best | Streaming Hindi (0–1040ms latency), requires heavy Python NeMo stack on Windows | **Apache-2.0** (Feb 2025) |
| **AI4Bharat IndicWav2Vec Hindi** | [ai4bharat/indicwav2vec-hindi](https://huggingface.co/ai4bharat/indicwav2vec-hindi) | ~315M | PyTorch / Transformers | ~1.8 GB | CPU OK / GPU faster | Older 2020 Wav2Vec2 architecture; no LM decoding; superseded | **Apache-2.0** (Gated) |

### B3. Advanced Offline Hindi STT (16 GB – 32 GB RAM / NVIDIA GPU Required)

| Model | Official Source | Params / File Size | Est. Peak RAM / VRAM | GPU Needed? | Notes & Limitations | License |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Bodhan AI Indic-Transcribe Flex** | [bodhan-ai/indic-transcribe-flex](https://huggingface.co/bodhan-ai/indic-transcribe-flex) | **~1.23B** (Canary-1B-v2) / **4.89 GB** | **8–12 GB RAM / 6 GB+ VRAM** | **GPU Required** (Not recommended on 8 GB CPU) | **3 output modes: Native Dev, Mixed Hinglish (ITN), Romanized!** 22 langs + Indian EN; max 45s per chunk. | **Bodhan AI Open Model License** (Gated, hosting/scale limits), Active (Sep 2026) |
| **Bodhan AI Indic-Transcribe Core** | [bodhan-ai/indic-transcribe-core](https://huggingface.co/bodhan-ai/indic-transcribe-core) | ~1.23B / ~4.9 GB | 8–12 GB RAM / 6 GB+ VRAM | **GPU Required** | 25 Indian languages, native code-mixing + built-in LID | **Bodhan AI Open Model License** (Gated), Active (Sep 2026) |
| **Whisper Large-v3 (FP16)** | [openai/whisper-large-v3](https://huggingface.co/openai/whisper-large-v3) | 1.55B / ~3.1 GB | 5–8 GB RAM / 6 GB+ VRAM | GPU Required for practical speed | Heavy on CPU; prefer Large-v3-Turbo Q5 on laptops | **MIT** |
| **Meta MMS-1B-All** | [facebook/mms-1b-all](https://huggingface.co/facebook/mms-1b-all) | 1B / ~3.8 GB | 5–7 GB RAM / 6 GB+ VRAM | GPU Recommended | 1,162 languages incl. Hindi; **NON-COMMERCIAL LICENSE** | **CC-BY-NC-4.0 (Non-Commercial!)** |

### B4. Unverified / Not Found STT Candidates
- **IndicSeamless**, **Nemotron Hindi ASR**, **Official NVIDIA Hindi/Hinglish Conformer HF slug**: **`NOT VERIFIED`** in live check (Nemotron is NVIDIA's LLM family; Salesken's `Hindi-FastConformer-Streaming-ASR` is the verified NeMo FastConformer Hindi checkpoint).

---

## Document C: Hardware Compatibility Matrix (With Windows OS Safety Margin)

> **Safety Rule:** On an **8 GB RAM Windows 10/11** PC (like Intel i5-6300U + Intel HD 520), Windows + background services consume ~3.0–3.8 GB RAM at idle, leaving **~3.5–4.2 GB safe headroom** for the app + model + audio buffers. Any model needing >3.0 GB peak RAM is marked **Not Recommended** on 8 GB RAM.

| Model | 4 GB RAM (CPU) | **8 GB RAM (i5-6300U, CPU)** | 16 GB RAM (CPU) | 32 GB RAM (CPU) | NVIDIA GPU (6–8 GB+ VRAM) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **TinyASR (`hi-mr-ur`)** | Compatible | **Compatible (Recommended)** | Compatible | Compatible | Compatible (CPU only) |
| **Piper Neural Hindi (ONNX)** | Compatible | **Compatible (Recommended)** | Compatible | Compatible | Compatible (CPU fast) |
| **Mithi v1 Edge (ONNX, 39 MB)** | Compatible | **Compatible (Recommended)** | Compatible | Compatible | Compatible |
| **Vachik Bhava Indic 82M (4-bit)** | Borderline | **Compatible** | Compatible | Compatible | Compatible |
| **Vosk Small Hindi (42 MB)** | Compatible | **Compatible** | Compatible | Compatible | Compatible |
| **Koyal Hindi 120M (ONNX)** | Not recommended | **Compatible (Batch)** | Compatible | Compatible | Compatible |
| **Whisper Tiny / Base (`whisper.cpp`)** | Compatible w/ limits | **Compatible** | Compatible | Compatible | Compatible |
| **Whisper Small (`whisper.cpp`)** | Not recommended | **Compatible w/ limits (Batch)** | Compatible | Compatible | Compatible |
| **Whisper Large-v3-Turbo Q5** | Not recommended | **Compatible w/ limits (Slow CPU batch)** | Compatible | Compatible | **Compatible (Fast)** |
| **Whisper Medium (`whisper.cpp`)** | Not recommended | **Not recommended** | Compatible w/ limits | Compatible | Compatible |
| **IndicConformer 600M** | Not recommended | **Not recommended** | Compatible w/ limits | Compatible | Compatible |
| **Indic Parler-TTS (~0.9B) / IndicF5** | Not recommended | **Not recommended** | Compatible w/ limits (Slow) | Compatible w/ limits | **Compatible** |
| **Indic-Transcribe Core/Flex (1.23B)** | Not recommended | **Not recommended** | Not recommended (CPU) | Borderline (Slow) | **Compatible (8 GB+ VRAM)** |
| **Indic-Speak (3B)** | Not recommended | **Not recommended** | Not recommended | Not recommended (CPU) | **Compatible (8–12 GB+ VRAM)** |

---

## Document D: Model Download Registry Schema (`models_registry.json`)

```json
{
  "id": "koyal-hi-120m-onnx",
  "display_name": "Adalat AI Koyal Hindi ASR 120M (ONNX)",
  "category": "stt",
  "runtime": "onnxruntime",
  "official_repo": "https://huggingface.co/adalat-ai/koyal-hi-120m-1.0-onnx",
  "files": [
    { "name": "encoder.onnx", "url": "...", "sha256": "<verified_or_null>", "size_bytes": 0 }
  ],
  "parameters_millions": 120,
  "quantization": ["fp32", "int8"],
  "min_ram_mb": 1024,
  "recommended_ram_mb": 2048,
  "vram_required_mb": 0,
  "cpu_only_supported": true,
  "languages": [{ "code": "hi", "support_level": "officially_supported", "script": "Devanagari+RO" }],
  "license": { "spdx": "CC-BY-4.0", "commercial_use": true, "gated": false },
  "evaluation_status": "published_benchmark_only"
}
```

---

## Document E: Recommended Offline Architecture (Modular Rust + Slint)

- **Why Rust + Slint (already powering Vaani Studio) wins over Tauri & PySide6 for 8 GB RAM Windows laptops:**
  - **Idle RAM:** Rust + Slint uses ~45–80 MB RAM (vs ~180–300 MB for WebView2/Tauri or ~250+ MB for PySide6 + Python).
  - **Startup Time:** <1 second native Windows `.exe` with zero Python mandatory install for core workflows.
  - **Modular Engine Adapter Pattern:**
    - `HardwareDetector` (`sysinfo` + Windows DXGI/WMI GPU & CPUID AVX2 detection) → `CompatibilityEngine` (`Compatible` / `Compatible with limitations` / `Not recommended`).
    - `ModelRegistry` + `ManualModelImporter` (custom user-chosen folder, e.g., `D:\SpeechStudio\Models\{TTS,STT,Imported}`, never forced onto `C:`).
    - `SttAdapter` trait: `TinyAsrAdapter` (built-in Rust), `WhisperCppAdapter` (fixed to scan `releases?per_page=10` for `whisper-bin-x64.zip`!), `OnnxSttAdapter` (`Koyal 120M ONNX`), `VoskAdapter`.
    - `TtsAdapter` trait: `PiperOnnxAdapter` (managed `piper.exe`), `MithiOnnxAdapter` (Mithi v1 Edge 39 MB ONNX), `WindowsSapiAdapter`, and clearly-labeled **Cloud-Only** `EdgeNeuralAdapter` / `OpenAiCompatibleAdapter`.
    - `BenchmarkLab`: Runs identical local test text/audio across installed engines, records real Peak RSS RAM, CPU%, load time, RTF, and WER/CER (never fabricated).

---

## Document F & G: UI/UX & Reproducible Benchmark Plan

- **Honest Benchmark Disclosure:** No physical Intel Core i5-6300U machine was attached to this build environment; therefore, all local timings (`Idle RAM`, `Peak RAM`, `10s STT time`, `100-word Hindi TTS time`, `RTF`, `CPU throttling`) are **`NOT MEASURED ON TARGET HARDWARE`**.
- A ready-to-run, zero-fabrication local harness is included in **`scripts/benchmark_hindi_8gb.py`** so you can measure real numbers on your own i5-6300U laptop across all 10 Hindi/Hinglish/Bihar/Bhojpuri test cases.

---

## Document H: Phased Development Roadmap (Building Directly on Vaani Studio v0.11.0 — Zero Features Removed!)

- **Phase 1 (Complete):** Live verification of all TTS/STT models, licenses, hardware matrix, and Whisper.cpp `v1.9.6` asset-bug root cause (`releases/latest` is source-only; `b5907` holds `whisper-bin-x64.zip`).
- **Phase 2 (Next — `v0.12.0`):** Hardware Detection & Compatibility Engine (`CPU model`, `AVX2`, `Total/Available RAM`, `GPU/VRAM`, automatic `Compatible` / `Limited` / `Not Recommended` badges on every model card + fix `Install Whisper.cpp Engine` to scan recent releases for `whisper-bin-x64.zip`).
- **Phase 3 (`v0.13.0`):** Custom Model Storage Directory picker (`C:` / `D:` drive), pause/resume/SHA-256 verification, and ONNX Runtime native integration for **Mithi v1 Edge (39 MB, 10 Indian voices)** & **Koyal Hindi 120M ONNX**.
- **Phase 4 (`v0.14.0`):** In-App **Benchmark Laboratory** page (side-by-side TTS & STT comparison on identical samples with live RAM/CPU/RTF/WER logging).
- **Phase 5 (`v0.15.0`):** Pronunciation dictionary, TXT/batch TTS conversion, Light/Dark theme toggle, and first-run Hardware Setup Wizard.


---

## Verified Offline Indic Translation Models (Added in v0.13.0)

| Model | Official Hugging Face Repo | Parameters / Format | Directions & Specialty | Hardware (8 GB RAM CPU) | License & Status |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Indic Translate Mini** | [sulabhkatiyar/indic-translate-mini](https://huggingface.co/sulabhkatiyar/indic-translate-mini) ([Demo](https://huggingface.co/spaces/sulabhkatiyar/indic-translate-mini)) | 8× smaller than IndicTrans2-distilled; **INT8 ONNX** + FP32 | **11 Indian languages ↔ English (22 directions)** in one compact model | **Compatible ✓** (Runs on 1 CPU thread!) | Open-source, Active (Nov/Dec 2026) |
| **AltSlate Indic Chat MT Small** | [altslate/indic-chat-mt-small](https://huggingface.co/altslate/indic-chat-mt-small) ([Toolkit](https://github.com/AltSlate-Labs/indic-chat-toolkit)) | **483M** (`m2m100_418M` base), **INT8 ONNX** + Transformers | **Hinglish & Romanized Indic chat** + native script (10 Indic langs) → **English** | **Compatible ✓** (INT8 ONNX runs on CPU) | **Apache-2.0** (Commercial-clean Dec 2026 revision) |
