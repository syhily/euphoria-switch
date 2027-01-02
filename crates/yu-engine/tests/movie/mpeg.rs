use std::io::Cursor;

use yu_engine::movie::mpeg::MpegMovieHost;
use yu_model::event::MovieHost;

fn sample() -> Option<Vec<u8>> {
    let root = std::env::var("YURIS_SAMPLE_SDK0495").ok()?;
    let path = format!("{root}/data/pac/op_movie.mpg");
    std::fs::read(&path).ok()
}

#[test]
fn decodes_official_sample() {
    let Some(bytes) = sample() else {
        if std::env::var("YURIS_REQUIRE_SAMPLES").ok().as_deref() == Some("1") {
            panic!("YURIS_REQUIRE_SAMPLES=1 but YURIS_SAMPLE_SDK0495/data/pac/op_movie.mpg is missing");
        }
        return;
    };
    let mut host = MpegMovieHost::new();
    host.open(b"pac/op_movie.mpg", &bytes).expect("open");
    assert_eq!(host.media_size(), Some((800, 600)));
    assert!(host.frame(0).is_none(), "no frame before playback");

    host.set_playing(true).expect("play");

    let frame = host.frame(500).expect("frame at 0.5s");
    assert_eq!((frame.width, frame.height), (800, 600));
    assert_eq!(frame.rgba.len(), 800 * 600 * 4);
    assert!(frame.rgba.chunks_exact(4).all(|p| p[3] == 255), "alpha is always 255");

    let distinct: std::collections::BTreeSet<[u8; 4]> =
        frame.rgba.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect();
    assert!(distinct.len() > 64, "too few distinct colors: {}", distinct.len());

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
    let mut host = MpegMovieHost::new();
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
    let mut host = MpegMovieHost::new();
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
    assert!(host.audio_packets() > 0, "should decode at least one MP2 packet");
    assert!(
        frames > 40_000,
        "a 1.5s movie should deliver >0.8s of audio, got {frames} frames"
    );
    assert!(nonzero, "audio samples must not be all zero");

    host.close();
    assert!(!host.has_audio());
}

const MP3_FIXTURE: &[u8] = include_bytes!("../../../yu-codec/tests/fixtures/mp3_track.bin");

const MP2_FIXTURE: &[u8] = include_bytes!("../../../yu-codec/tests/fixtures/mp2_track.bin");

fn pump_seconds(host: &mut MpegMovieHost, ticks: u64) -> (usize, bool, u32) {
    let mut frames = 0usize;
    let mut nonzero = false;
    for tick in 0..ticks {
        let _ = host.frame(tick * 16);
        let mut pcm = Vec::new();
        if let Some(info) = host.take_audio(&mut pcm) {
            frames += pcm.len() / usize::from(info.channels);
            nonzero |= pcm.iter().any(|s| *s != 0);
        }
    }
    (frames, nonzero, host.audio_rate())
}

#[test]
fn decodes_mp3_audio_track() {
    let mut host = MpegMovieHost::new();
    host.open(b"mp3_track.bin", MP3_FIXTURE).expect("open");
    assert_eq!(host.media_size(), Some((160, 120)));
    assert!(host.has_audio(), "a Layer III track must count as audio");
    assert_eq!(
        host.audio_rate(),
        48_000,
        "probed from the first Layer III frame header"
    );
    host.set_playing(true).expect("play");

    let (frames, nonzero, rate) = pump_seconds(&mut host, 90);
    assert!(host.audio_packets() > 0, "should decode at least one MP3 frame");
    assert_eq!(rate, 48_000);
    assert!(
        frames > 20_000,
        "1.5s of pumping should deliver >0.4s of audio, got {frames} frames"
    );
    assert!(nonzero, "audio samples must not be all zero");

    let frame = host.frame(500).expect("video frame");
    assert_eq!((frame.width, frame.height), (160, 120));

    host.close();
    assert!(!host.has_audio());
    assert_eq!(host.audio_rate(), 0);
}

#[test]
fn releases_the_decoder_and_its_bytes_once_the_streams_end() {
    let mut host = MpegMovieHost::new();
    host.open(b"mp3_track.bin", MP3_FIXTURE).expect("open");
    host.set_playing(true).expect("play");
    let opened = host.resident_bytes();
    assert!(
        opened > MP3_FIXTURE.len(),
        "the whole source is resident while decoding"
    );
    let mut last = None;
    for tick in 0..1200 {
        if let Some(frame) = host.frame(tick * 16) {
            last = Some((frame.width, frame.height));
        }
        let mut pcm = Vec::new();
        let _ = host.take_audio(&mut pcm);
    }
    assert!(host.ended, "twenty seconds drain a 1.5s fixture");
    assert!(
        !host.holds_source(),
        "the decoder and the container bytes are released at the end"
    );
    assert!(
        host.resident_bytes() <= 160 * 120 * 4 + 64 * 1024,
        "only the last frame and the pcm ring stay resident, got {}",
        host.resident_bytes()
    );
    assert_eq!(host.media_size(), Some((160, 120)));
    assert_eq!(last, Some((160, 120)), "the last frame stays presentable");
}

#[test]
fn streaming_reader_matches_in_memory_playback() {
    for (name, bytes) in [("mp2_track.bin", MP2_FIXTURE), ("mp3_track.bin", MP3_FIXTURE)] {
        let mut memory = MpegMovieHost::new();
        memory.open(name.as_bytes(), bytes).expect("open from memory");
        memory.set_playing(true).expect("play");
        let mut streamed = MpegMovieHost::new();
        streamed
            .open_reader(
                name.as_bytes(),
                Box::new(Cursor::new(bytes.to_vec())),
                bytes.len() as u64,
            )
            .expect("open from reader");
        streamed.set_playing(true).expect("play");
        assert_eq!(streamed.media_size(), memory.media_size());
        assert_eq!(streamed.has_audio(), memory.has_audio());
        assert_eq!(streamed.audio_rate(), memory.audio_rate());
        assert!(
            streamed.resident_bytes() < bytes.len() + 2 * 1024 * 1024,
            "{}: only the window, rings and reference frames stay resident, got {}",
            name,
            streamed.resident_bytes()
        );
        for tick in 0..120u64 {
            let a = memory.frame(tick * 16).map(|f| (f.width, f.height, fnv(f.rgba)));
            let b = streamed.frame(tick * 16).map(|f| (f.width, f.height, fnv(f.rgba)));
            assert_eq!(a, b, "{name}: frame at tick {tick}");
            let (mut am, mut bm) = (Vec::new(), Vec::new());
            let _ = memory.take_audio(&mut am);
            let _ = streamed.take_audio(&mut bm);
            assert_eq!(am, bm, "{name}: pcm at tick {tick}");
        }
        assert!(streamed.ended && memory.ended, "{name}: both drain");
    }
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[test]
fn decodes_mp2_fixture_audio() {
    let mut host = MpegMovieHost::new();
    host.open(b"mp2_track.bin", MP2_FIXTURE).expect("open");
    assert_eq!(host.media_size(), Some((160, 120)));
    assert!(host.has_audio());
    assert_eq!(
        host.audio_rate(),
        48_000,
        "the MP2 rate is probed from the first frame header"
    );
    host.set_playing(true).expect("play");
    let (frames, nonzero, rate) = pump_seconds(&mut host, 120);
    assert!(host.audio_packets() > 0);
    assert_eq!(rate, 48_000);
    assert!(
        frames > 60_000,
        "1.5s of 48kHz stereo delivers >120k interleaved values, got {frames}"
    );
    assert!(nonzero, "audio samples must not be all zero");
}

#[test]
fn real_game_movies_open_with_audio() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let game = yu_test_support::game_root(&root);
    if !game.join("pac/true_end.ypf").is_file() {
        eprintln!("skipping: game/pac movies not present");
        return;
    }
    for name in ["op", "fake", "normal_bad", "normal_good", "special_bad", "true_end"] {
        let bytes = std::fs::read(game.join(format!("pac/{name}.ypf"))).expect("read movie");
        let mut host = MpegMovieHost::new();
        host.open(name.as_bytes(), &bytes)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(host.media_size(), Some((1024, 768)), "{name}");
        assert!(host.has_audio(), "{name}: audio track");
        host.set_playing(true).expect("play");

        let (frames, nonzero, rate) = pump_seconds(&mut host, 90);
        assert_eq!(rate, 48_000, "{name}");
        assert!(frames > 20_000 && nonzero, "{name}: {frames} frames");
    }
}

#[test]
fn real_game_movie_streams_from_a_file_reader() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let game = yu_test_support::game_root(&root);
    let path = game.join("pac/op.ypf");
    if !path.is_file() {
        eprintln!("skipping: game/pac movies not present");
        return;
    }
    let len = std::fs::metadata(&path).unwrap().len();
    let mut host = MpegMovieHost::new();
    host.open_reader(b"op.ypf", Box::new(std::fs::File::open(&path).unwrap()), len)
        .unwrap_or_else(|e| panic!("open_reader: {e}"));
    assert_eq!(host.media_size(), Some((1024, 768)));
    assert!(host.has_audio());
    assert_eq!(host.audio_rate(), 48_000);
    assert!(
        host.resident_bytes() < len as usize / 20,
        "the 177 MiB container must not be resident, got {} bytes",
        host.resident_bytes()
    );
    host.set_playing(true).expect("play");
    let (frames, nonzero, rate) = pump_seconds(&mut host, 90);
    assert_eq!(rate, 48_000);
    assert!(frames > 20_000 && nonzero, "{frames} frames");
    let frame = host.frame(500).expect("video frame");
    assert_eq!((frame.width, frame.height), (1024, 768));
}
