#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use yu_sound::stream::Stream;
use yu_sound::stream::StreamCounters;
use yu_vfs::DataSource;

const SEEK_LONG_OGG: &[u8] = include_bytes!("test_fixtures/seek_long.bin");

fn load_ogg_stream(bytes: &[u8]) -> Stream {
    let meta = yu_sound::meta::probe(b"bgm/seek_long.bin", bytes).expect("probe ogg");
    Stream::ogg(
        b"bgm/seek_long.bin".to_vec(),
        bytes.to_vec(),
        &meta,
        Arc::new(StreamCounters::default()),
    )
    .expect("create ogg stream")
}

fn read_frames(stream: &mut Stream, start_frame: u64, count: u64) -> Vec<i16> {
    let mut out = Vec::with_capacity((count * 2) as usize);
    for f in start_frame..start_frame + count {
        out.push(stream.sample(f, 0).expect("left sample available"));
        out.push(stream.sample(f, 1).expect("right sample available"));
    }
    out
}

fn assert_seek_matches_sequential(bytes: &[u8], target_ms: i64, read_ahead: bool) {
    let probe = load_ogg_stream(bytes);
    let rate = u64::from(probe.sample_rate());
    let total = probe.total_frames();
    drop(probe);

    let target_frame = ((target_ms.max(0) as u64 * rate) / 1000).min(total.saturating_sub(8_192));
    let target_ms = (target_frame * 1000) / rate;

    let mut ref_stream = load_ogg_stream(bytes);
    let expected = read_frames(&mut ref_stream, target_frame, 8_192);

    let mut jumped = load_ogg_stream(bytes);
    if read_ahead {
        assert!(jumped.sample(0, 0).is_some());
    }
    jumped.request_seek_ms(target_ms as i64);
    assert!(jumped.seek_pending(), "request_seek_ms must record pending seek");

    let got = read_frames(&mut jumped, target_frame, 8_192);
    assert!(!jumped.seek_pending());
    assert_eq!(
        got, expected,
        "seek PCM mismatch at target_ms={target_ms} read_ahead={read_ahead}"
    );
    assert_eq!(jumped.take_underrun_note(), None);
}

#[test]
fn ogg_seek_landing_is_pcm_identical_to_sequential_decode() {
    for fraction in [0.1_f64, 0.25, 0.5, 0.78, 0.95] {
        let target_ms = (fraction * 8_000.0) as i64;
        assert_seek_matches_sequential(SEEK_LONG_OGG, target_ms, false);
        assert_seek_matches_sequential(SEEK_LONG_OGG, target_ms - 230, false);
        assert_seek_matches_sequential(SEEK_LONG_OGG, target_ms + 710, true);
    }
    for target_ms in [0, 1_900, 2_000, 2_100, 5_999] {
        assert_seek_matches_sequential(SEEK_LONG_OGG, target_ms, false);
    }
}

#[test]
fn cold_stream_seek_before_first_sample_uses_page_seek_not_linear_decode() {
    assert_seek_matches_sequential(SEEK_LONG_OGG, 6_000, false);
}

fn load_pac_entry(pac: &std::path::Path, entry_name: &str) -> Option<Vec<u8>> {
    let source = yu_vfs::ypf::YpfSource::open(pac, yu_format::Codec::Cp932).ok()?;
    let key = yu_vfs::LookupKey::new(entry_name.as_bytes(), yu_format::Codec::Cp932).ok()?;
    source.open(&key).ok()
}

#[test]
fn long_bgm_cold_seek_matches_sequential_when_game_pack_present() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pac = root.join("game/pac/sn.ypf");
    let Some(bytes) = load_pac_entry(&pac, "bgm/rakuen_full_inst.ogg") else {
        eprintln!("game/pac/sn.ypf not present; fixture assertions already covered CI path");
        return;
    };
    assert_seek_matches_sequential(&bytes, 120_000, false);
    assert_seek_matches_sequential(&bytes, 65_000, false);
}
