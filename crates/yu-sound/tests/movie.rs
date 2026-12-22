#![allow(clippy::unwrap_used)]

use yu_sound::mixer::volume_gain;
use yu_sound::movie::MovieAudio;

#[test]
fn same_rate_passthrough_and_volume_curve() {
    let mut m = MovieAudio::new();
    m.set_playing(true);
    m.set_volume(256);

    let mut pcm = Vec::with_capacity(960);
    for _ in 0..480 {
        pcm.push(1000);
        pcm.push(-1000);
    }
    m.push(48_000, 2, &pcm);
    let mut out = vec![0.0f32; 960];
    m.render(&mut out, 48_000, 2);
    let g = volume_gain(256) / 32768.0;
    assert!((out[0] - 1000.0 * g).abs() < 0.001);
    assert!((out[1] + 1000.0 * g).abs() < 0.001);
    assert_eq!(m.stats().played_frames, 480);
    assert_eq!(m.queued_frames(), 0);
}

#[test]
fn volume_zero_consumes_silently() {
    let mut m = MovieAudio::new();
    m.set_playing(true);
    m.set_volume(0);
    m.push(48_000, 2, &[1234i16; 960]);
    let mut out = vec![0.0f32; 960];
    m.render(&mut out, 48_000, 2);
    assert!(out.iter().all(|v| *v == 0.0));
    assert_eq!(
        m.queued_frames(),
        0,
        "muted output must still be consumed to avoid lag after unmute"
    );
}

#[test]
fn resample_half_rate_consumes_half_source() {
    let mut m = MovieAudio::new();
    m.set_playing(true);
    m.set_volume(256);

    let mut pcm = Vec::with_capacity(2 * 2000);
    for i in 0..2000 {
        let v = i as i16;
        pcm.push(v);
        pcm.push(v);
    }
    m.push(48_000, 2, &pcm);
    let mut out = vec![0.0f32; 480 * 2];
    m.render(&mut out, 24_000, 2);
    assert_eq!(m.stats().played_frames, 480);
    assert_eq!(m.queued_frames(), 2000 - 960);
}

#[test]
fn mono_downmix_and_underrun_silence() {
    let mut m = MovieAudio::new();
    m.set_playing(true);
    m.set_volume(256);
    m.push(48_000, 2, &[1000i16; 2]);

    let mut out = vec![0.0f32; 2];
    m.render(&mut out, 48_000, 1);
    let g = volume_gain(256) / 32768.0;
    assert!((out[0] - 1000.0 * g).abs() < 0.001);
    assert_eq!(out[1], 0.0, "underrun on frame 2 stays silent");
    assert!(m.stats().underrun_frames > 0);
}

#[test]
fn clear_drops_queue_and_format() {
    let mut m = MovieAudio::new();
    m.push(48_000, 2, &[100i16; 96]);
    assert_eq!(m.queued_frames(), 48);
    m.clear();
    assert_eq!(m.queued_frames(), 0);
    assert_eq!(m.rate(), 0);
}

#[test]
fn out_rate_recorded_before_any_push() {
    let mut m = MovieAudio::new();
    assert_eq!(m.out_rate(), 0, "initially unknown");

    let mut out = [0.0f32; 32];
    m.render(&mut out, 48_000, 2);
    assert_eq!(
        m.out_rate(),
        48_000,
        "the device rate is independent of the movie; record it first"
    );
    assert_eq!(m.rate(), 0, "source rate still unknown");

    m.render(&mut out, 44_100, 2);
    assert_eq!(m.out_rate(), 44_100, "路由变化后设备率要更新");
}

#[test]
fn out_rate_pairs_with_source_rate() {
    let mut m = MovieAudio::new();
    m.set_playing(true);
    let mut pcm = Vec::new();
    for _ in 0..480 {
        pcm.push(1000i16);
        pcm.push(-1000i16);
    }
    m.push(48_000, 2, &pcm);
    let mut out = vec![0.0f32; 960];
    m.render(&mut out, 44_100, 2);
    let (src, device) = (m.rate(), m.out_rate());
    assert_eq!((src, device), (48_000, 44_100), "两端都要可读");
    assert_ne!(src, device, "不等即在重采样(issue #5 头号嫌疑)");
}
