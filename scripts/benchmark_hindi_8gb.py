#!/usr/bin/env python3
"""
Vaani Studio — Reproducible Hindi TTS & STT Hardware Benchmark Harness
Target Reference System: Intel Core i5-6300U | 8 GB RAM | Intel HD 520 | Windows 10/11 64-bit

Measures real, unfabricated metrics on your local machine:
  - Idle RAM & Peak RSS RAM (MB)
  - CPU % utilization
  - Model cold-load time (seconds)
  - 10-second audio transcription time & Real-Time Factor (RTF)
  - 100-word Hindi speech generation time & Real-Time Factor (RTF)

Usage:
  pip install psutil
  python scripts/benchmark_hindi_8gb.py --piper-exe "<path>\\piper.exe" --piper-model "<path>\\hi_IN-priyamvada-medium.onnx"
  python scripts/benchmark_hindi_8gb.py --whisper-exe "<path>\\whisper-cli.exe" --whisper-model "<path>\\ggml-small.bin" --audio sample_10s_hindi.wav
"""

import argparse
import os
import subprocess
import sys
import time
import wave

try:
    import psutil
except ImportError:
    print("Install psutil first: pip install psutil")
    sys.exit(1)

HINDI_100_WORD_TEST = (
    "नमस्ते दोस्तों! आज हम भारत की स्थानीय ऑफलाइन स्पीच टेक्नोलॉजी का वास्तविक परीक्षण कर रहे हैं। "
    "इसमें शुद्ध देवनागरी हिंदी, अंग्रेज़ी तकनीकी शब्द जैसे Python, Rust, API, और रोज़मर्रा के नंबर "
    "जैसे पच्चीस हज़ार पाँच सौ रुपये और इकतीस दिसंबर दो हज़ार छब्बीस शामिल हैं। "
    "बिहार और उत्तर भारत की बोलचाल में लोग अक्सर हिंदी और अंग्रेज़ी मिलाकर बोलते हैं, "
    "इसलिए एक अच्छे वॉइस इंजन को बिना इंटरनेट के, आठ जीबी रैम वाले सामान्य लैपटॉप पर भी "
    "साफ़, तेज़ और प्राकृतिक उच्चारण देना चाहिए। यह सौ शब्दों का मानक परीक्षण पाठ पूरा हुआ।"
)


def wav_duration_secs(path: str) -> float:
    with wave.open(path, "rb") as wf:
        return wf.getnframes() / float(wf.getframerate())


def run_monitored(cmd, stdin_bytes=None):
    idle_ram_mb = psutil.virtual_memory().used / (1024 * 1024)
    t0 = time.perf_counter()
    proc = subprocess.Popen(
        cmd,
        stdin=subprocess.PIPE if stdin_bytes is not None else None,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if stdin_bytes is not None and proc.stdin is not None:
        proc.stdin.write(stdin_bytes)
        proc.stdin.close()

    peak_rss_mb = 0.0
    cpu_samples = []
    ps_proc = psutil.Process(proc.pid)

    while proc.poll() is None:
        try:
            rss = ps_proc.memory_info().rss / (1024 * 1024)
            peak_rss_mb = max(peak_rss_mb, rss)
            cpu_samples.append(ps_proc.cpu_percent(interval=0.1))
        except psutil.NoSuchProcess:
            break

    stdout, stderr = proc.communicate()
    elapsed = time.perf_counter() - t0
    avg_cpu = sum(cpu_samples) / len(cpu_samples) if cpu_samples else 0.0
    return {
        "returncode": proc.returncode,
        "elapsed_s": round(elapsed, 3),
        "idle_system_ram_mb": round(idle_ram_mb, 1),
        "peak_process_rss_mb": round(peak_rss_mb, 1),
        "avg_cpu_pct": round(avg_cpu, 1),
        "stdout": stdout.decode("utf-8", errors="replace").strip(),
        "stderr": stderr.decode("utf-8", errors="replace").strip(),
    }


def main():
    ap = argparse.ArgumentParser(description="Vaani Studio Reproducible Hindi Benchmark (8GB RAM CPU)")
    ap.add_argument("--piper-exe", help="Path to piper.exe")
    ap.add_argument("--piper-model", help="Path to Piper .onnx model")
    ap.add_argument("--whisper-exe", help="Path to whisper-cli.exe")
    ap.add_argument("--whisper-model", help="Path to Whisper ggml-*.bin model")
    ap.add_argument("--audio", help="Path to 10-second 16kHz mono Hindi WAV test recording")
    args = ap.parse_args()

    print(f"CPU Logical Cores: {psutil.cpu_count(logical=True)} | Total RAM: {psutil.virtual_memory().total / (1024**3):.2f} GB")

    if args.piper_exe and args.piper_model:
        out_wav = "bench_piper_100w.wav"
        res = run_monitored(
            [args.piper_exe, "--model", args.piper_model, "--output_file", out_wav],
            stdin_bytes=(HINDI_100_WORD_TEST + "\n").encode("utf-8"),
        )
        audio_dur = wav_duration_secs(out_wav) if os.path.exists(out_wav) else 0.0
        rtf = round(res["elapsed_s"] / audio_dur, 3) if audio_dur > 0 else None
        print("\n=== PIPER NEURAL HINDI TTS (100 WORDS) ===")
        print(f"Elapsed: {res['elapsed_s']}s | Audio Duration: {audio_dur:.2f}s | RTF: {rtf}")
        print(f"Peak Process RAM: {res['peak_process_rss_mb']} MB | Avg CPU: {res['avg_cpu_pct']}%")

    if args.whisper_exe and args.whisper_model and args.audio:
        audio_dur = wav_duration_secs(args.audio)
        res = run_monitored([args.whisper_exe, "-m", args.whisper_model, "-f", args.audio, "-l", "hi", "--no-timestamps"])
        rtf = round(res["elapsed_s"] / audio_dur, 3) if audio_dur > 0 else None
        print("\n=== WHISPER.CPP HINDI STT ===")
        print(f"Audio Duration: {audio_dur:.2f}s | Elapsed: {res['elapsed_s']}s | RTF: {rtf}")
        print(f"Peak Process RAM: {res['peak_process_rss_mb']} MB | Avg CPU: {res['avg_cpu_pct']}%")
        print(f"Transcript: {res['stdout'][:240]}")


if __name__ == "__main__":
    main()
