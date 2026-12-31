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
