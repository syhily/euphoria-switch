use std::path::Path;
use std::sync::Arc;

use yu_sound::stream::Stream;
use yu_sound::stream::StreamCounters;
use yu_vfs::DataSource;

fn load_bgm_stream(bytes: &[u8]) -> Stream {
    let meta = yu_sound::meta::probe(b"bgm/rakuen_full_inst.ogg", bytes).expect("probe ogg");
    Stream::ogg(
        b"bgm/rakuen_full_inst.ogg".to_vec(),
        bytes.to_vec(),
        &meta,
        Arc::new(StreamCounters::default()),
    )
    .expect("create ogg stream")
}

fn read_frames(stream: &mut Stream, start_frame: u64, count: u64) -> Vec<i16> {
    let mut out = Vec::with_capacity((count * 2) as usize);
    for f in start_frame..start_frame + count {
        out.push(stream.sample(f, 0).unwrap_or(0));
        out.push(stream.sample(f, 1).unwrap_or(0));
    }
    out
}

fn load_pac_entry(pac: &Path, entry_name: &str) -> Option<Vec<u8>> {
    let source = yu_vfs::ypf::YpfSource::open(pac, yu_format::Codec::Cp932).ok()?;
    let key = yu_vfs::LookupKey::new(entry_name.as_bytes(), yu_format::Codec::Cp932).ok()?;
    source.open(&key).ok()
}

#[test]
fn ogg_seek_landing_is_pcm_identical_to_sequential_decode() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pac = root.join("game/pac/sn.ypf");
    let Some(bytes) = load_pac_entry(&pac, "bgm/rakuen_full_inst.ogg") else {
        eprintln!("game/pac/sn.ypf not present; skipping real-bgm seek parity check");
        return;
    };

    let probe = load_bgm_stream(&bytes);
    let total = probe.total_frames();
    let rate = u64::from(probe.sample_rate());
    drop(probe);

    let mut cases: Vec<(u64, i64)> = Vec::new();
    for fraction in [0.05_f64, 0.31, 0.53, 0.78] {
        let target = (total as f64 * fraction) as u64;
        for ms_offset in [0_i64, -230, 710] {
            cases.push((target, ms_offset));
        }
    }
    cases.extend([(20_000, 0), (40_000, -1_000), (95_000, 1_234)]);

    for (target, ms_offset) in cases {
        let target_frame = (target as i64 + ms_offset * rate as i64 / 1000).max(0);
        let target_ms = (target_frame * 1000) / rate as i64;
        let expected_frame = (target_ms as u64 * rate) / 1000;

        let mut ref_stream = load_bgm_stream(&bytes);
        let expected = read_frames(&mut ref_stream, expected_frame, 8_192);

        let mut jumped = load_bgm_stream(&bytes);
        assert!(jumped.sample(0, 0).is_some(), "stream must be active before seek");
        jumped.request_seek_ms(target_ms);
        let got = read_frames(&mut jumped, expected_frame, 8_192);

        assert_eq!(
            got, expected,
            "seek PCM mismatch at target={target} ms_offset={ms_offset} expected_frame={expected_frame}"
        );
    }
}
