use yu_sound::decode::Codec;
use yu_sound::error::code;
use yu_sound::meta::*;

fn wav(frames: u32, rate: u32, channels: u16) -> Vec<u8> {
    let block = channels * 2;
    let data = frames * u32::from(block);
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
    out.extend_from_slice(&block.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    out.resize(out.len() + data as usize, 0);
    out
}

#[test]
fn wav_total_frames_from_data_len() {
    let meta = probe(b"a", &wav(44100, 44100, 2)).expect("probe");
    assert_eq!(meta.codec, Codec::Wav);
    assert_eq!(meta.channels, 2);
    assert_eq!(meta.sample_rate, 44100);
    assert_eq!(meta.total_frames, Some(44100));
    assert_eq!(meta.total_ms(), Some(1000));
    assert!(meta.is_exact());
}

#[test]
fn wav_total_matches_pcm_conversion_exactly() {
    for (frames, rate) in [
        (1u32, 44100u32),
        (1000, 44100),
        (132300, 44100),
        (48001, 48000),
    ] {
        let bytes = wav(frames, rate, 1);
        let meta = probe(b"a", &bytes).expect("probe");
        let pcm = yu_sound::decode::decode(b"a", &bytes).expect("decode");
        assert_eq!(
            meta.total_ms(),
            Some(pcm.total_ms()),
            "frames={frames} rate={rate}"
        );
    }
}

#[test]
fn non_pcm_wav_reports_unknown_duration() {
    let mut bytes = wav(10, 44100, 1);

    bytes[20] = 3;
    let meta = probe(b"a", &bytes).expect("probe");
    assert_eq!(meta.codec, Codec::Acm);
    assert!(!meta.is_exact());
    assert_eq!(meta.total_ms(), None);
}

#[test]
fn ogg_ident_and_granule_are_read_without_decoding() {
    fn page(serial: u32, granule: i64, payload: &[u8]) -> Vec<u8> {
        assert!(payload.len() <= 255);
        let mut out = Vec::new();
        out.extend_from_slice(b"OggS");
        out.push(0);

        out.push(if granule < 0 { 0x00 } else { 0x04 });

        out.extend_from_slice(&granule.to_le_bytes());
        out.extend_from_slice(&serial.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());

        out.extend_from_slice(&0u32.to_le_bytes());

        out.push(1);

        out.push(payload.len() as u8);
        out.extend_from_slice(payload);
        out
    }
    let mut ident = vec![0x01];
    ident.extend_from_slice(b"vorbis");
    ident.extend_from_slice(&0u32.to_le_bytes());
    ident.push(2);
    ident.extend_from_slice(&44100u32.to_le_bytes());
    ident.extend_from_slice(&0u32.to_le_bytes());
    ident.extend_from_slice(&0u32.to_le_bytes());
    ident.extend_from_slice(&0u32.to_le_bytes());
    ident.push(0xb8);
    let mut bytes = page(7, 0, &ident);
    bytes.extend_from_slice(&page(7, 12345, &[0u8; 4]));
    assert!(
        !ogg_is_opus(&bytes),
        "Vorbis must not be misdetected as Opus"
    );
    let meta = probe(b"a.ogg", &bytes).expect("probe");
    assert_eq!(meta.codec, Codec::Ogg);
    assert_eq!(meta.channels, 2);
    assert_eq!(meta.sample_rate, 44100);
    assert_eq!(meta.total_frames, Some(12345));
    let expected = ((12345u128 * 1000 + 44100 / 2) / 44100) as i64;
    assert_eq!(meta.total_ms(), Some(expected));
}

#[test]
fn ogg_opus_head_and_granule_are_read() {
    fn page(serial: u32, granule: i64, payload: &[u8]) -> Vec<u8> {
        assert!(payload.len() <= 255);
        let mut out = Vec::new();
        out.extend_from_slice(b"OggS");
        out.push(0);
        out.push(if granule < 0 { 0x00 } else { 0x04 });
        out.extend_from_slice(&granule.to_le_bytes());
        out.extend_from_slice(&serial.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.push(1);
        out.push(payload.len() as u8);
        out.extend_from_slice(payload);
        out
    }
    let mut head = b"OpusHead".to_vec();
    head.push(1);

    head.push(2);

    head.extend_from_slice(&312u16.to_le_bytes());

    head.extend_from_slice(&48_000u32.to_le_bytes());

    head.extend_from_slice(&0i16.to_le_bytes());

    head.push(0);

    let mut bytes = page(9, 0, &head);

    bytes.extend_from_slice(&page(9, 12_345 + 312, &[0u8; 4]));
    assert!(ogg_is_opus(&bytes), "OpusHead must be detected as Opus");
    let meta = probe(b"a.opus", &bytes).expect("probe");
    assert_eq!(meta.codec, Codec::Ogg);
    assert_eq!(meta.channels, 2);
    assert_eq!(meta.bits, 16);
    assert_eq!(meta.sample_rate, 48_000, "Opus always decodes at 48 kHz");
    assert_eq!(meta.total_frames, Some(12_345));
    assert_eq!(meta.total_ms(), Some(257));
    assert!(meta.is_exact());
}

#[test]
fn unknown_container_fails_like_decode() {
    let err = probe(b"a", b"nope").expect_err("must fail");
    assert_eq!(err.code, code::DECODE_FAILED);
}
