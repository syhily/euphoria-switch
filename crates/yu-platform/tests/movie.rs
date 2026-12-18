use yu_model::event::MovieHost;
use yu_platform::movie::*;

fn sample() -> Option<Vec<u8>> {
    let root = std::env::var("YURIS_SAMPLE_SDK0495").ok()?;
    let path = format!("{root}/data/pac/op_movie.mpg");
    std::fs::read(&path).ok()
}

#[test]
fn decodes_official_sample() {
    let Some(bytes) = sample() else {
        if std::env::var("YURIS_REQUIRE_SAMPLES").ok().as_deref() == Some("1") {
            panic!(
                "YURIS_REQUIRE_SAMPLES=1 but YURIS_SAMPLE_SDK0495/data/pac/op_movie.mpg is missing"
            );
        }
        return;
    };
    let mut host = PlmMovieHost::new();
    host.open(b"pac/op_movie.mpg", &bytes).expect("open");
    assert_eq!(host.media_size(), Some((800, 600)));
    assert!(host.frame(0).is_none(), "no frame before playback");

    host.set_playing(true).expect("play");

    let frame = host.frame(500).expect("frame at 0.5s");
    assert_eq!((frame.width, frame.height), (800, 600));
    assert_eq!(frame.rgba.len(), 800 * 600 * 4);
    assert!(
        frame.rgba.chunks_exact(4).all(|p| p[3] == 255),
        "alpha is always 255"
    );

    let distinct: std::collections::BTreeSet<[u8; 4]> = frame
        .rgba
        .chunks_exact(4)
        .map(|p| [p[0], p[1], p[2], p[3]])
        .collect();
    assert!(
        distinct.len() > 64,
        "too few distinct colors: {}",
        distinct.len()
    );

    host.set_playing(false).expect("pause");
    let paused = host.frame(10_000).expect("paused frame");
    assert_eq!(paused.rgba.len(), 800 * 600 * 4);
    assert!(!host.is_playing());

    host.set_playing(true).expect("resume");
    let _ = host.frame(20_000);
    assert!(
        host.is_playing() || host.ended,
        "after 2s it should be ended or still playing"
    );

    host.close();
    assert!(host.frame(30_000).is_none(), "no frames after close");
}

#[test]
fn rejects_non_mpeg1() {
    let mut host = PlmMovieHost::new();
    let err = host
        .open(b"x.avi", b"RIFF\x00\x00\x00\x00AVI LIST")
        .expect_err("non-MPEG-1 input must fail");
    assert_eq!(err.code, "movie.decode");
}

#[test]
fn decodes_mp2_audio_track() {
    let Some(path) = std::env::var_os("YURIS_SAMPLE_MOVIE_MP2") else {
        if std::env::var("YURIS_REQUIRE_SAMPLES").ok().as_deref() == Some("1") {
            panic!("YURIS_REQUIRE_SAMPLES=1 but YURIS_SAMPLE_MOVIE_MP2 is missing");
        }
        println!("SKIP[count=1] decodes_mp2_audio_track: missing YURIS_SAMPLE_MOVIE_MP2");
        return;
    };
    let bytes = std::fs::read(&path).expect("failed to read the MP2 movie sample");
    let mut host = PlmMovieHost::new();
    host.open(b"trance_Ignis.mpg", &bytes).expect("open");
    assert!(host.has_audio(), "sample should have an MP2 audio track");
    assert_eq!(host.audio_rate(), 48_000, "sample MP2 is 48kHz");
    host.set_playing(true).expect("play");

    let mut frames = 0usize;
    let mut nonzero = false;
    for tick in 0..90u64 {
        let _ = host.frame(tick * 16);
        let mut pcm = Vec::new();
        if host.take_audio(&mut pcm).is_some() {
            frames += pcm.len() / 2;
            nonzero |= pcm.iter().any(|s| *s != 0);
        }
    }
    assert!(
        host.audio_packets() > 0,
        "should decode at least one MP2 packet"
    );
    assert!(
        frames > 40_000,
        "a 1.5s movie should deliver >0.8s of audio, got {frames} frames"
    );
    assert!(nonzero, "audio samples must not be all zero");

    host.close();
    assert!(!host.has_audio());
}
