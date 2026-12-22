use yu_format::Codec;
use yu_format::script::literal::Replacement;
use yu_format::script::literal::rewrite_payload;
use yu_format::script::literal::segments;

fn m_record(content: &[u8]) -> Vec<u8> {
    let mut out = vec![0x4d];
    out.extend_from_slice(&(content.len() as u16).to_le_bytes());
    out.extend_from_slice(content);
    out
}

#[test]
fn rewrites_segment_and_updates_length() {
    let payload = m_record(b"\"AA\"");
    let out = rewrite_payload(
        Codec::Cp932,
        &payload,
        &[Replacement {
            segment: 0,
            bytes: b"BB",
        }],
    )
    .unwrap();
    assert_eq!(out.applied, 1);
    assert_eq!(out.payload.as_deref(), Some(m_record(b"\"BB\"").as_slice()));
}

#[test]
fn segments_ignore_header_and_non_string_records() {
    let payload = m_record(b"\"A\"");
    let got = segments(&payload, Codec::Cp932);
    assert_eq!(got, vec![(0, &b"A"[..])]);
    let payload = vec![0x42, 0x22, 0x00, 1, b'"', b'B', b'"'];
    assert_eq!(segments(&payload, Codec::Cp932), [] as [(u32, &[u8]); 0]);
}

#[test]
fn terminator_backslash_is_literal_content() {
    let payload = m_record(b"\"\\\"");
    let got = segments(&payload, Codec::Cp932);
    assert_eq!(got, vec![(0, &b"\\"[..])]);
    let out = rewrite_payload(
        Codec::Cp932,
        &payload,
        &[Replacement {
            segment: 0,
            bytes: b"B",
        }],
    )
    .unwrap();
    assert_eq!(out.applied, 1);
    assert_eq!(out.payload.as_deref(), Some(m_record(b"\"B\"").as_slice()));
}

#[test]
fn keeps_other_records_and_quotes() {
    let mut payload = vec![0x42, 1, 0, 7];
    payload.extend_from_slice(&m_record(b"\"A\"\"B\""));
    let out = rewrite_payload(
        Codec::Cp932,
        &payload,
        &[Replacement {
            segment: 1,
            bytes: b"C",
        }],
    )
    .unwrap();
    assert_eq!(out.applied, 1);
    let mut want = vec![0x42, 1, 0, 7];
    want.extend_from_slice(&m_record(b"\"A\"\"C\""));
    assert_eq!(out.payload.unwrap(), want);
}

#[test]
fn escapes_ascii_quotes_but_not_tunnel_trails() {
    let payload = m_record(b"\"A\"");

    let out = rewrite_payload(
        Codec::Cp932,
        &payload,
        &[Replacement {
            segment: 0,
            bytes: b"\x81\x22\x22",
        }],
    )
    .unwrap();
    assert_eq!(out.payload.unwrap(), m_record(b"\"\x81\x22\\\"\""));
}

#[test]
fn missing_segment_keeps_payload() {
    let payload = m_record(b"\"A\"");
    let out = rewrite_payload(
        Codec::Cp932,
        &payload,
        &[Replacement {
            segment: 3,
            bytes: b"B",
        }],
    )
    .unwrap();
    assert_eq!(out.applied, 0);
    assert_eq!(out.missing, 1);
    assert!(out.payload.is_none());
}
