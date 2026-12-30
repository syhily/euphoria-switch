use yu_format::image::ycg::HEADER_BYTES;
use yu_format::image::ycg::MAGIC;
use yu_format::image::ycg::MAX_DIMENSION;
use yu_format::image::ycg::decode;
use yu_format::image::ycg::dimensions;

fn header(width: u32, height: u32, method: u32) -> Vec<u8> {
    let mut out = vec![0u8; HEADER_BYTES];
    out[..4].copy_from_slice(MAGIC);
    out[0x04..0x08].copy_from_slice(&width.to_le_bytes());
    out[0x08..0x0c].copy_from_slice(&height.to_le_bytes());
    out[0x0c..0x10].copy_from_slice(&32u32.to_le_bytes());
    out[0x10..0x14].copy_from_slice(&method.to_le_bytes());
    out
}

fn zlib(data: &[u8]) -> Vec<u8> {
    use std::io::Write as _;

    use flate2::write::ZlibEncoder;

    let mut encoder = ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(data).expect("zlib write");
    encoder.finish().expect("zlib finish")
}

#[test]
fn method1_zero_raw_first_stream_still_advances_offset() {
    let mut bytes = header(1, 1, 1);
    let empty = zlib(&[]);
    let pixel = zlib(&[0, 0, 0, 0]);
    bytes[0x20..0x24].copy_from_slice(&0u32.to_le_bytes());
    bytes[0x24..0x28].copy_from_slice(&(empty.len() as u32).to_le_bytes());
    bytes[0x30..0x34].copy_from_slice(&4u32.to_le_bytes());
    bytes[0x34..0x38].copy_from_slice(&(pixel.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&empty);
    bytes.extend_from_slice(&pixel);
    let image = decode(&bytes).expect("decode");
    assert_eq!(image.rgba, vec![0, 0, 0, 0]);
}

#[test]
fn method0_stored_bgra_becomes_rgba() {
    let mut bytes = header(2, 1, 0);

    bytes.extend_from_slice(&[10, 20, 30, 255, 1, 2, 3, 4]);
    let image = decode(&bytes).expect("decode");
    assert_eq!((image.width, image.height), (2, 1));
    assert_eq!(image.rgba, vec![30, 20, 10, 255, 3, 2, 1, 4]);
}

#[test]
fn method1_two_zlib_streams_concatenate_in_order() {
    let mut bytes = header(3, 2, 1);
    let row1 = [1u8, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255];
    let row2 = [11u8, 12, 13, 255, 14, 15, 16, 255, 17, 18, 19, 255];
    let packed1 = zlib(&row1);
    let packed2 = zlib(&row2);
    bytes[0x20..0x24].copy_from_slice(&(row1.len() as u32).to_le_bytes());
    bytes[0x24..0x28].copy_from_slice(&(packed1.len() as u32).to_le_bytes());
    bytes[0x30..0x34].copy_from_slice(&(row2.len() as u32).to_le_bytes());
    bytes[0x34..0x38].copy_from_slice(&(packed2.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&packed1);
    bytes.extend_from_slice(&packed2);
    let image = decode(&bytes).expect("decode");
    let mut expect = Vec::new();
    for row in [row1, row2] {
        for px in row.as_chunks::<4>().0 {
            expect.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    assert_eq!(image.rgba, expect);
}

#[test]
fn rejects_unsupported_method_and_bad_lengths() {
    let mut bytes = header(1, 1, 2);
    bytes.extend_from_slice(&[0, 0, 0, 0]);
    assert!(decode(&bytes).is_err(), "method 2 must fail explicitly");

    let mut bytes = header(1, 1, 1);
    bytes[0x20..0x24].copy_from_slice(&8u32.to_le_bytes());
    bytes[0x24..0x28].copy_from_slice(&0u32.to_le_bytes());
    bytes[0x30..0x34].copy_from_slice(&4u32.to_le_bytes());
    bytes[0x34..0x38].copy_from_slice(&0u32.to_le_bytes());
    assert!(decode(&bytes).is_err(), "raw1+raw2 must equal the pixel bytes");
}

#[test]
fn respects_official_dimension_limit() {
    let bytes = header(MAX_DIMENSION + 1, 1, 0);
    assert!(decode(&bytes).is_err(), "sizes above 0x2000 must be rejected");
}

#[test]
fn dimensions_reads_header_without_decoding() {
    assert_eq!(dimensions(&header(4, 2, 0)), Some((4, 2)));
    assert_eq!(dimensions(&header(0, 2, 0)), None);
    assert_eq!(dimensions(&header(MAX_DIMENSION + 1, 2, 0)), None);
    assert_eq!(dimensions(b"YCG\0"), None);
    assert_eq!(dimensions(b"YCG\0\x04\0\0\0\x02\0\0\0"), Some((4, 2)));
}
