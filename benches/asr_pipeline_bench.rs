use criterion::{Criterion, black_box, criterion_group, criterion_main};
use vaani_studio::audio::{downmix_to_mono, resample_to_16khz};

fn bench_audio_preprocessing(c: &mut Criterion) {
    // 10 seconds of stereo 48 kHz audio
    let stereo: Vec<f32> = (0..(48_000 * 10 * 2))
        .map(|i| ((i as f32) * 0.005).sin() * 0.25)
        .collect();

    c.bench_function("downmix_and_resample_10s_48k_stereo_to_16k_mono", |b| {
        b.iter(|| {
            let mono = downmix_to_mono(black_box(&stereo), 2);
            let resampled = resample_to_16khz(black_box(&mono), 48_000);
            black_box(resampled.len())
        })
    });
}

criterion_group!(benches, bench_audio_preprocessing);
criterion_main!(benches);
