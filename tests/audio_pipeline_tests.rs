use tempfile::tempdir;
use vaani_studio::audio::{decode_audio_file, downmix_to_mono, resample_to_16khz};

#[test]
fn resampler_and_wav_decoder_produce_16khz_mono_f32() {
    // Stereo 48 kHz -> Mono 16 kHz (3:1 downsample)
    let stereo_48k: Vec<f32> = (0..48_000)
        .flat_map(|i| {
            let v = ((i as f32) * 0.01).sin() * 0.5;
            [v, v]
        })
        .collect();
    let mono = downmix_to_mono(&stereo_48k, 2);
    assert_eq!(mono.len(), 48_000);

    let pcm_16k = resample_to_16khz(&mono, 48_000);
    assert_eq!(pcm_16k.len(), 16_000);

    // End-to-end WAV encode -> Symphonia decode
    let dir = tempdir().unwrap();
    let wav_path = dir.path().join("sample.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&wav_path, spec).unwrap();
    for s in &pcm_16k {
        writer.write_sample((s * 32767.0) as i16).unwrap();
    }
    writer.finalize().unwrap();

    let decoded = decode_audio_file(&wav_path).unwrap();
    assert!((decoded.duration_secs - 1.0).abs() < 0.05);
    assert_eq!(decoded.waveform_peaks.len(), 96);
}
