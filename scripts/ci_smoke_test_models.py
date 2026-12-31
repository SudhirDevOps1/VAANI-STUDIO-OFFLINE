#!/usr/bin/env python3
"""
Vaani Studio — Automated Windows CI End-to-End Model & Engine Smoke Test
Runs inside GitHub Actions `windows-latest` to verify real free models & engines work with zero crashes:
  1. Verifies all 19 official model catalog URLs return HTTP 200/302 (zero broken links).
  2. Downloads & runs official Piper Windows engine + Hindi Female (Priyamvada) ONNX -> generates real Hindi WAV.
  3. Downloads & runs official Whisper.cpp Windows engine (b5907 whisper-bin-x64.zip) + ggml-tiny.bin -> transcribes that WAV!
"""

import os
import re
import subprocess
import sys
import tempfile
import urllib.request
import wave
import zipfile
from pathlib import Path

UA = "VaaniStudio-CI-SmokeTest/0.12.0"


def http_head_ok(url: str) -> int:
    req = urllib.request.Request(url, method="HEAD", headers={"User-Agent": UA})
    try:
        with urllib.request.urlopen(req, timeout=20) as resp:
            return resp.status
    except urllib.error.HTTPError as e:
        # Some CDNs reject HEAD with 405; fallback to Range GET 0-0
        if e.code in (403, 405):
            req2 = urllib.request.Request(url, headers={"User-Agent": UA, "Range": "bytes=0-0"})
            with urllib.request.urlopen(req2, timeout=20) as resp2:
                return resp2.status
        raise


def download(url: str, dest: Path):
    print(f"Downloading {url} -> {dest.name} ...")
    req = urllib.request.Request(url, headers={"User-Agent": UA})
    with urllib.request.urlopen(req, timeout=180) as r, open(dest, "wb") as f:
        while True:
            chunk = r.read(1024 * 256)
            if not chunk:
                break
            f.write(chunk)
    print(f"  OK ({dest.stat().st_size / (1024 * 1024):.2f} MB)")


def main():
    catalog_rs = Path("src/models/catalog.rs").read_text(encoding="utf-8")
    urls = re.findall(r'direct_download_url:\s*"([^"]+)"', catalog_rs)
    print(f"[1/3] Checking all {len(urls)} catalog model download URLs...")
    assert len(urls) >= 19, f"Expected >= 19 models, got {len(urls)}"
    for u in urls:
        if u.startswith("hf-repo:"):
            repo_id = u.split("hf-repo:", 1)[1]
            api_url = f"https://huggingface.co/api/models/{repo_id}"
            code = http_head_ok(api_url)
            assert code in (200, 206, 301, 302), f"Broken HF repo {repo_id}: HTTP {code}"
            print(f"  OK HF-REPO HTTP {code}: {repo_id}")
        else:
            code = http_head_ok(u)
            assert code in (200, 206, 301, 302), f"Broken model URL {u}: HTTP {code}"
            print(f"  OK HTTP {code}: {u.split('/')[-1]}")

    with tempfile.TemporaryDirectory() as tmp:
        td = Path(tmp)

        # 2. Live Piper Neural Hindi TTS End-to-End Test on Windows
        print("\n[2/3] Testing Piper Windows Engine + Hindi Female (Priyamvada)...")
        piper_zip = td / "piper.zip"
        download("https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip", piper_zip)
        with zipfile.ZipFile(piper_zip) as zf:
            zf.extractall(td / "piper_eng")
        piper_exe = td / "piper_eng" / "piper" / "piper.exe"
        assert piper_exe.exists(), "piper.exe not found after extraction!"

        onnx = td / "hi_IN-priyamvada-medium.onnx"
        onnx_json = td / "hi_IN-priyamvada-medium.onnx.json"
        download("https://huggingface.co/rhasspy/piper-voices/resolve/main/hi/hi_IN/priyamvada/medium/hi_IN-priyamvada-medium.onnx", onnx)
        download("https://huggingface.co/rhasspy/piper-voices/resolve/main/hi/hi_IN/priyamvada/medium/hi_IN-priyamvada-medium.onnx.json", onnx_json)

        out_wav = td / "hindi_test.wav"
        res = subprocess.run(
            [str(piper_exe), "--model", str(onnx), "--config", str(onnx_json), "--output_file", str(out_wav)],
            input="नमस्ते दोस्तों, यह वाणी स्टूडियो का लाइव परीक्षण है।\n".encode("utf-8"),
            cwd=str(piper_exe.parent),
            capture_output=True,
            timeout=60,
        )
        assert res.returncode == 0, f"Piper failed: {res.stderr.decode('utf-8', errors='replace')}"
        assert out_wav.exists() and out_wav.stat().st_size > 10_000, "Piper output WAV too small!"
        with wave.open(str(out_wav), "rb") as wf:
            dur = wf.getnframes() / float(wf.getframerate())
            print(f"  Piper Hindi TTS PASS! Generated {dur:.2f}s valid WAV ({out_wav.stat().st_size} bytes)")

        # 3. Live Whisper.cpp Windows Engine (b5907) + ggml-tiny.bin End-to-End Test
        print("\n[3/3] Testing Whisper.cpp Windows Engine (b5907) + ggml-tiny.bin...")
        whisper_zip = td / "whisper.zip"
        download("https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip", whisper_zip)
        with zipfile.ZipFile(whisper_zip) as zf:
            zf.extractall(td / "whisper_eng")

        whisper_exe = None
        for p in (td / "whisper_eng").rglob("whisper-cli.exe"):
            whisper_exe = p
            break
        assert whisper_exe is not None and whisper_exe.exists(), "whisper-cli.exe not found in b5907 zip!"

        tiny_bin = td / "ggml-tiny.bin"
        download("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.bin", tiny_bin)

        wres = subprocess.run(
            [str(whisper_exe), "-m", str(tiny_bin), "-f", str(out_wav), "-l", "hi", "--no-timestamps"],
            cwd=str(whisper_exe.parent),
            capture_output=True,
            timeout=90,
        )
        assert wres.returncode == 0, f"whisper-cli failed: {wres.stderr.decode('utf-8', errors='replace')}"
        transcript = wres.stdout.decode("utf-8", errors="replace").strip()
        print(f"  Whisper.cpp Hindi STT PASS! Output: {transcript[:120]}")

    print("\nALL LIVE WINDOWS CI MODEL SMOKE TESTS PASSED (ZERO CRASHES)!")


if __name__ == "__main__":
    main()
