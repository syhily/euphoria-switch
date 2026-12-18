use yu_format::snappy::*;

fn literal_block(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut n = raw.len() as u32;
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
    let mut rest = raw;
    while !rest.is_empty() {
        let take = rest.len().min(60);
        out.push(((take - 1) as u8) << 2);
        out.extend_from_slice(&rest[..take]);
        rest = &rest[take..];
    }
    out
}

#[test]
fn compress_roundtrips_through_decoder() {
    let mut cases: Vec<Vec<u8>> = Vec::new();
    cases.push(b"abcdefgh".repeat(400));
    cases.push((0..5000u32).map(|i| (i * 37 + 11) as u8).collect());
    let mut long = vec![0u8; 70000];
    for (i, b) in long.iter_mut().enumerate() {
        *b = (i % 251) as u8;
    }
    let head = [long[0], long[1], long[2], long[3]];
    long[69996..70000].copy_from_slice(&head);

    cases.push(long);
    for raw in cases {
        let block = compress(&raw);
        assert_eq!(decompress(&block, raw.len() as u32).unwrap(), raw);
        assert!(
            block.len() < raw.len() + raw.len() / 8 + 16,
            "encoding must not inflate much"
        );
    }
}

#[test]
fn official_block_recompresses_losslessly() {
    let raw = b"abababab".to_vec();
    let block = compress(&raw);
    assert_eq!(decompress(&block, raw.len() as u32).unwrap(), raw);
}

#[test]
fn literal_only_roundtrip() {
    let raw: Vec<u8> = (0..200u32).map(|i| (i * 7) as u8).collect();
    let block = literal_block(&raw);
    assert_eq!(decompress(&block, raw.len() as u32).unwrap(), raw);
}

#[test]
fn copy_op_with_overlap() {
    let mut block = vec![8];

    block.push(1 << 2);

    block.extend_from_slice(b"ab");

    block.push((5 << 2) | 0x02);
    block.extend_from_slice(&2u16.to_le_bytes());
    assert_eq!(decompress(&block, 8).unwrap(), b"abababab");
}

#[test]
fn rejects_wrong_declared_length_and_bad_offset() {
    let mut block = literal_block(b"hello");
    block[0] = 6;

    assert!(decompress(&block, 6).is_err());

    let bad = vec![4u8, (1 << 2) | 0x02, 9, 0];
    assert!(decompress(&bad, 4).is_err());
}
