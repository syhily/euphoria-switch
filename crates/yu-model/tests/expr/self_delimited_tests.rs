use yu_model::expr::*;

#[test]
fn stale_window_length_from_0412_repack_is_completed() {
    let window = b"\x4d\x12\x00\x22\xc8\xb7\xb6\xa8\xbd\xe1\xca\xf8\xd3\xce\xcf\xb7\xc2\xf0";
    let tail = b"\x22";
    assert!(window_literal_unclosed(window, yu_format::Codec::Gbk));
    let (records, consumed) =
        decode_self_delimited(window, tail, yu_format::Codec::Gbk).expect("self-delimited");
    assert_eq!(records.len(), 1);
    assert_eq!(consumed, 19);
    assert_eq!(
        records[0].payload,
        b"\x22\xc8\xb7\xb6\xa8\xbd\xe1\xca\xf8\xd3\xce\xcf\xb7\xc2\xf0\x22"
    );
}

#[test]
fn record_length_short_of_window_is_completed_from_tail() {
    let window = b"\x4d\x0c\x00\x22\xd0\xa1\xca\xb1\xba\xf2\xb5";
    let tail = b"\xc9\xd4\xad\x22";
    assert!(window_literal_unclosed(window, yu_format::Codec::Gbk));
    let (records, consumed) =
        decode_self_delimited(window, tail, yu_format::Codec::Gbk).expect("self-delimited decode");
    assert_eq!(records.len(), 1);
    assert_eq!(consumed, 15);
    assert_eq!(
        records[0].payload,
        b"\x22\xd0\xa1\xca\xb1\xba\xf2\xb5\xc9\xd4\xad\x22"
    );
}

#[test]
fn literal_dangling_lead_is_completed_from_tail() {
    let window = b"\x4d\x04\x00\x22\x99\xe1\x91";
    let tail = b"\x97\x22";
    assert!(window_literal_unclosed(window, yu_format::Codec::Gbk));
    let (records, consumed) =
        decode_self_delimited(window, tail, yu_format::Codec::Gbk).expect("self-delimited decode");
    assert_eq!(records.len(), 1);
    assert_eq!(consumed, 9);
    assert_eq!(records[0].payload, b"\x22\x99\xe1\x91\x97\x22");
}

#[test]
fn well_formed_window_matches_strict_decode() {
    let window = b"\x42\x01\x00\x01\x4d\x04\x00\x22\xd1\xe0\x22";
    assert!(!window_literal_unclosed(window, yu_format::Codec::Gbk));
    let (records, consumed) =
        decode_self_delimited(window, b"", yu_format::Codec::Gbk).expect("self-delimited decode");
    assert_eq!(consumed, window.len());
    let strict = decode(window).expect("strict decode");
    assert_eq!(records.len(), strict.len());
    for (a, b) in records.iter().zip(&strict) {
        assert_eq!((a.op, &a.payload), (b.op, &b.payload));
    }
}

#[test]
fn utf8_literal_is_preserved_at_every_window_tail_split() {
    let text = "é終😀";
    let mut payload = vec![b'"'];
    payload.extend_from_slice(text.as_bytes());
    payload.extend_from_slice(b"\\\"x\\\"!\"");
    let mut raw = vec![0x4d];
    raw.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    raw.extend_from_slice(&payload);
    for split in 4..=raw.len() {
        let (records, consumed) =
            decode_self_delimited(&raw[..split], &raw[split..], yu_format::Codec::Utf8)
                .unwrap_or_else(|| panic!("split={split}"));
        assert_eq!(consumed, raw.len(), "split={split}");
        assert_eq!(records.len(), 1, "split={split}");
        assert_eq!(records[0].payload, payload, "split={split}");
        let decoded =
            decode_string_literal_with(&records[0].payload, yu_format::Codec::Utf8).unwrap();
        assert_eq!(decoded, format!("{text}\"x\"!").as_bytes(), "split={split}");
    }
}

#[test]
fn malformed_utf8_literal_keeps_bytes_and_ascii_terminator() {
    for bytes in [
        b"\xe3".as_slice(),
        b"\xe3\x81",
        b"\xf0\x9f\x98",
        b"\xe3A",
        b"\xff",
    ] {
        let mut payload = vec![b'"'];
        payload.extend_from_slice(bytes);
        payload.push(b'"');
        assert_eq!(
            scan_literal_term(
                &payload,
                &[],
                1,
                b'"',
                payload.len(),
                yu_format::Codec::Utf8
            ),
            Some(payload.len() - 1),
        );

        assert_eq!(
            decode_string_literal_with(&payload, yu_format::Codec::Utf8).unwrap(),
            bytes
        );
    }
}

#[test]
fn unclosed_without_tail_is_none() {
    let window = b"\x4d\x04\x00\x22\x99\xe1\x91";
    assert!(decode_self_delimited(window, b"\x97", yu_format::Codec::Gbk).is_none());
}
