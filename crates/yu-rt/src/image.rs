pub fn pixel_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() >= 12 && bytes.starts_with(b"YCG\0") {
        let w = le32(&bytes[4..8]);
        let h = le32(&bytes[8..12]);

        if w > 0
            && h > 0
            && w <= yu_format::ycg::MAX_DIMENSION
            && h <= yu_format::ycg::MAX_DIMENSION
        {
            return Some((w, h));
        }
    }
    if bytes.len() >= 0x24 && bytes.starts_with(b"YDG\0YU-RIS\0\0") {
        let w = u16::from_le_bytes([bytes[0x20], bytes[0x21]]) as u32;
        let h = u16::from_le_bytes([bytes[0x22], bytes[0x23]]) as u32;
        if w > 0 && h > 0 && w <= 0x2000 && h <= 0x2000 {
            return Some((w, h));
        }
    }
    if bytes.len() >= 24 && bytes.starts_with(b"\x89PNG\r\n\x1a\n") && &bytes[12..16] == b"IHDR" {
        return Some((be32(&bytes[16..20]), be32(&bytes[20..24])));
    }
    if let Some(size) = webp_size(bytes) {
        return Some(size);
    }
    if bytes.len() >= 26 && bytes.starts_with(b"BM") {
        let w = le32(&bytes[18..22]) as i32;
        let h = le32(&bytes[22..26]) as i32;
        if w > 0 && h != 0 {
            return Some((w as u32, h.unsigned_abs()));
        }
    }
    if bytes.len() >= 10 && bytes.starts_with(b"GIF8") {
        return Some((le16(&bytes[6..8]), le16(&bytes[8..10])));
    }
    if bytes.len() >= 4 && bytes.starts_with(&[0xff, 0xd8]) {
        return jpeg_size(bytes);
    }
    None
}

fn webp_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 30 || !bytes.starts_with(b"RIFF") || &bytes[8..12] != b"WEBP" {
        return None;
    }
    let chunk = &bytes[12..16];
    let (w, h) = if chunk == b"VP8 " {
        if &bytes[23..26] != [0x9d, 0x01, 0x2a] {
            return None;
        }
        let w = u32::from(u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3fff);
        let h = u32::from(u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3fff);
        (w, h)
    } else if chunk == b"VP8L" {
        if bytes[20] != 0x2f {
            return None;
        }
        let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
        ((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1)
    } else if chunk == b"VP8X" {
        let w = 1 + u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0]);
        let h = 1 + u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0]);
        (w, h)
    } else {
        return None;
    };

    const MAX_WEBP_DIMENSION: u32 = 0x3fff;
    if w > 0 && h > 0 && w <= MAX_WEBP_DIMENSION && h <= MAX_WEBP_DIMENSION {
        Some((w, h))
    } else {
        None
    }
}

fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize;
    while i + 3 < bytes.len() {
        if bytes[i] != 0xff {
            i += 1;
            continue;
        }
        let marker = bytes[i + 1];

        if marker == 0xff {
            i += 1;
            continue;
        }
        if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            i += 2;
            continue;
        }

        if marker == 0xda {
            return None;
        }
        if i + 4 > bytes.len() {
            return None;
        }
        let seg_len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
        let is_sof = (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc);
        if is_sof {
            if i + 9 > bytes.len() {
                return None;
            }
            let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]);
            let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]);
            return Some((w as u32, h as u32));
        }
        if seg_len < 2 {
            return None;
        }
        i += 2 + seg_len;
    }
    None
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn le16(b: &[u8]) -> u32 {
    u32::from(u16::from_le_bytes([b[0], b[1]]))
}

fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}
