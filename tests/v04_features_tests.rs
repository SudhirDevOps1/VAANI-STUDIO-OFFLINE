use tempfile::tempdir;
use vaani_studio::media::cut_audio_clip;
use vaani_studio::updater::is_newer_version;

#[test]
fn semver_update_comparison_works() {
    assert!(is_newer_version("0.3.0", "0.4.0"));
    assert!(is_newer_version("0.3.0", "v0.4.1"));
    assert!(is_newer_version("0.4.0", "1.0.0"));
    assert!(!is_newer_version("0.4.0", "v0.4.0"));
    assert!(!is_newer_version("0.4.0", "0.3.9"));
}

#[test]
fn pure_rust_clip_cutter_trims_and_normalizes_wav() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("full.wav");
    let dst = dir.path().join("trimmed.wav");

    // Generate 3.0 seconds of 16 kHz mono audio
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&src, spec).unwrap();
    for i in 0..(16_000 * 3) {
        let s = ((i as f32) * 0.02).sin() * 0.25;
        w.write_sample((s * 32767.0) as i16).unwrap();
    }
    w.finalize().unwrap();

    let dur = cut_audio_clip(&src, &dst, 0.5, 2.0, true).unwrap();
    assert!((dur - 1.5).abs() < 0.02, "Expected ~1.5s trimmed clip, got {dur}");
    assert!(dst.exists());
}

#[test]
fn trusted_release_url_allowlist_blocks_foreign_urls() {
    assert!(vaani_studio::updater::is_trusted_release_url(
        "https://github.com/SudhirDevOps1/VAANI-STUDIO-OFFLINE/releases/download/v0.7.0/VaaniStudio-Setup-0.7.0-x64.exe"
    ));
    assert!(!vaani_studio::updater::is_trusted_release_url(
        "https://evil.example.com/setup.exe"
    ));
    assert!(!vaani_studio::updater::is_trusted_release_url(
        "https://github.com/SudhirDevOps1/VAANI-STUDIO-OFFLINE/releases/download/v0.7.0/readme.txt"
    ));
}


#[test]
fn test_tts_hindi_chunking_and_piper_rate() {
    let long_hindi = "नमस्ते दोस्तों। यह Vaani Studio है। अब आप हिंदी में बहुत लंबे पैराग्राफ भी बिना किसी टाइमआउट के सुन सकते हैं। यह हर वाक्य को सुरक्षित टुकड़ों में बाँटता है।";
    let chunks = vaani_studio::tts::chunk_tts_text(long_hindi, 90);
    assert!(chunks.len() >= 2, "Expected long Hindi text to split into >= 2 chunks, got {}", chunks.len());
    for c in &chunks {
        assert!(!c.is_empty());
    }
    assert!(vaani_studio::tts::piper_length_scale_from_rate(-4) > 1.2);
    assert_eq!(vaani_studio::tts::piper_length_scale_from_rate(0), 1.0);
    assert!(vaani_studio::tts::piper_length_scale_from_rate(4) < 0.8);
}


#[test]
fn test_studio_vocal_mastering_and_model_specs() {
    let mut pcm: Vec<f32> = (0..16000)
        .map(|i| 0.15 * (2.0 * std::f32::consts::PI * 300.0 * i as f32 / 16000.0).sin())
        .collect();
    vaani_studio::audio::apply_vocal_mastering(&mut pcm, 16000, vaani_studio::audio::VocalPreset::StudioCrisp);
    let peak = pcm.iter().fold(0.0_f32, |a, &b| a.max(b.abs()));
    assert!(peak > 0.7 && peak <= 0.99, "Expected normalized peak, got {peak}");

    let catalog = vaani_studio::models::official_model_catalog();
    assert!(catalog.len() >= 19);
    for m in catalog {
        let spec = m.spec_summary();
        assert!(spec.contains("RAM:"));
        assert!(spec.contains("By:"));
    }
}


#[test]
fn test_hardware_profile_and_model_compatibility() {
    use vaani_studio::hardware::{CompatibilityStatus, HardwareProfile, HardwareSpec, classify_profile};

    assert_eq!(classify_profile(4096, false), HardwareProfile::UltraLowEnd);
    assert_eq!(classify_profile(8192, false), HardwareProfile::LowEnd);
    assert_eq!(classify_profile(16384, false), HardwareProfile::MidRange);
    assert_eq!(classify_profile(32768, false), HardwareProfile::HighEnd);
    assert_eq!(classify_profile(16384, true), HardwareProfile::GpuWorkstation);

    let i5_8gb = HardwareSpec {
        cpu_brand: "Intel(R) Core(TM) i5-6300U".to_string(),
        logical_cores: 4,
        total_ram_mb: 8192,
        available_ram_mb: 4200,
        gpu_name: "Intel(R) HD Graphics 520".to_string(),
        has_nvidia_gpu: false,
        os_name: "Windows 11".to_string(),
        profile: HardwareProfile::LowEnd,
    };
    assert_eq!(i5_8gb.evaluate_model("hi-mr-ur"), CompatibilityStatus::Compatible);
    assert_eq!(i5_8gb.evaluate_model("piper-hi-priyamvada"), CompatibilityStatus::Compatible);
    assert_eq!(i5_8gb.evaluate_model("whisper-large-v3-turbo-q5"), CompatibilityStatus::CompatibleWithLimitations);
}


#[test]
fn test_translate_chunking_and_langs() {
    let chunks = vaani_studio::translate::chunk_translate_text("Hello world
नमस्ते दुनिया", 100);
    assert_eq!(chunks.len(), 1);
    assert!(vaani_studio::translate::TRANSLATE_LANGS.iter().any(|(c, _, _)| *c == "hi"));
    assert!(vaani_studio::translate::TRANSLATE_LANGS.iter().any(|(c, _, _)| *c == "en"));
}
