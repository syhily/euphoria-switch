use yu_rt::event::CapturedImage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub descriptor_len: usize,

    pub wh_offset: usize,
}

pub const LAYOUT_0466: Layout = Layout {
    descriptor_len: 1520,
    wh_offset: 0x68,
};

pub const LAYOUT_0479: Layout = Layout {
    descriptor_len: 1536,
    wh_offset: 0x70,
};

pub const LAYOUT_0292: Layout = Layout {
    descriptor_len: 0x2b0,
    wh_offset: 0x258,
};

pub const LAYOUT_0495: Layout = Layout {
    descriptor_len: 1600,
    wh_offset: 0x78,
};

pub const LAYOUT_V555: Layout = Layout {
    descriptor_len: 1680,
    wh_offset: 0x88,
};

impl Layout {
    #[must_use]
    pub fn is_v555(self) -> bool {
        self.descriptor_len == LAYOUT_V555.descriptor_len && self.wh_offset == LAYOUT_V555.wh_offset
    }

    #[must_use]
    pub fn is_legacy_0292(self) -> bool {
        self.descriptor_len == LAYOUT_0292.descriptor_len && self.wh_offset == LAYOUT_0292.wh_offset
    }
}

#[must_use]
pub fn layout_for_container_version(version: u32) -> Option<Layout> {
    crate::profile::profile_for(version).and_then(|profile| profile.image_layout)
}

const DESCRIPTOR_CONST: [u8; 16] = [
    0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00,
];

const DESCRIPTOR_CONST_V555: [u8; 8] = [0x80, 0x00, 0x00, 0x00, 0x80, 0x80, 0x80, 0x00];

const WH_MIRROR_V555: usize = 0xf0;

fn swap_rb(pixels: &[u8]) -> Vec<u8> {
    let mut out = pixels.to_vec();
    for px in out.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    out
}

pub fn encode(image: &CapturedImage, layout: Layout) -> Vec<u8> {
    let mut descriptor = vec![0u8; layout.descriptor_len];

    if layout.is_v555() {
        descriptor[0x80..0x88].copy_from_slice(&DESCRIPTOR_CONST_V555);
    } else if !layout.is_legacy_0292() {
        descriptor[0x80..0x90].copy_from_slice(&DESCRIPTOR_CONST);
    }
    let wh = layout.wh_offset;
    descriptor[wh..wh + 4].copy_from_slice(&image.width.to_le_bytes());
    descriptor[wh + 4..wh + 8].copy_from_slice(&image.height.to_le_bytes());
    if layout.is_v555() {
        descriptor[WH_MIRROR_V555..WH_MIRROR_V555 + 4].copy_from_slice(&image.width.to_le_bytes());
        descriptor[WH_MIRROR_V555 + 4..WH_MIRROR_V555 + 8]
            .copy_from_slice(&image.height.to_le_bytes());
    }
    let mut out = Vec::with_capacity(8 + descriptor.len() + image.rgba.len());
    out.extend_from_slice(&(descriptor.len() as u32).to_le_bytes());
    out.extend_from_slice(&(image.rgba.len() as u32).to_le_bytes());
    out.extend_from_slice(&descriptor);
    out.extend_from_slice(&swap_rb(&image.rgba));
    out
}

fn wh_offsets(a_len: usize) -> &'static [usize] {
    match a_len {
        0x2b0 | 0x7e0 => &[LAYOUT_0292.wh_offset],
        1520 => &[LAYOUT_0466.wh_offset],
        1536 => &[LAYOUT_0479.wh_offset, LAYOUT_0495.wh_offset],
        1600 => &[LAYOUT_0495.wh_offset],
        1680 => &[LAYOUT_V555.wh_offset],
        _ => &[
            LAYOUT_0292.wh_offset,
            LAYOUT_0466.wh_offset,
            LAYOUT_0479.wh_offset,
            LAYOUT_0495.wh_offset,
            LAYOUT_V555.wh_offset,
        ],
    }
}

#[must_use]
pub fn detect_layout(raw: &[u8]) -> Option<Layout> {
    if raw.len() < 8 {
        return None;
    }
    let a_len = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
    let b_len = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    let a_end = 8usize.checked_add(a_len)?;
    let b_end = a_end.checked_add(b_len)?;
    if b_end > raw.len() {
        return None;
    }
    let a = &raw[8..a_end];
    for off in [
        LAYOUT_0292.wh_offset,
        LAYOUT_0466.wh_offset,
        LAYOUT_0479.wh_offset,
        LAYOUT_0495.wh_offset,
        LAYOUT_V555.wh_offset,
    ] {
        if a.len() < off + 8 {
            continue;
        }
        let w = u32::from_le_bytes([a[off], a[off + 1], a[off + 2], a[off + 3]]);
        let h = u32::from_le_bytes([a[off + 4], a[off + 5], a[off + 6], a[off + 7]]);
        if w == 0 || h == 0 {
            continue;
        }
        if (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            == Some(b_len)
        {
            return Some(Layout {
                descriptor_len: a_len,
                wh_offset: off,
            });
        }
    }
    None
}

pub fn decode(raw: &[u8]) -> Result<CapturedImage, String> {
    if raw.len() < 8 {
        return Err(format!(
            "image block length {} < 8 (segment length table missing)",
            raw.len()
        ));
    }
    let a_len = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
    let b_len = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    let a_end = 8usize
        .checked_add(a_len)
        .ok_or_else(|| format!("A segment length {a_len} overflows"))?;
    let b_end = a_end
        .checked_add(b_len)
        .ok_or_else(|| format!("B segment length {b_len} overflows"))?;
    if b_end > raw.len() {
        return Err(format!(
            "image block truncated: A={a_len} B={b_len} needs {b_end} bytes, has {}",
            raw.len()
        ));
    }
    let a = &raw[8..a_end];
    let b = &raw[a_end..b_end];
    for off in wh_offsets(a_len) {
        let off = *off;
        if a.len() < off + 8 {
            continue;
        }
        let w = u32::from_le_bytes([a[off], a[off + 1], a[off + 2], a[off + 3]]);
        let h = u32::from_le_bytes([a[off + 4], a[off + 5], a[off + 6], a[off + 7]]);
        if w == 0 || h == 0 {
            continue;
        }
        let expected = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4));
        if expected == Some(b_len) {
            return Ok(CapturedImage {
                width: w,
                height: h,
                rgba: swap_rb(b),
            });
        }
    }
    Err(format!(
        "image block size undecidable: A={a_len} B={b_len} (w*h*4 disagrees with the B segment length)"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(w: u32, h: u32) -> CapturedImage {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for i in 0..w * h {
            rgba.extend_from_slice(&[(i & 0xff) as u8, 0x40, 0x80, 0xff]);
        }
        CapturedImage {
            width: w,
            height: h,
            rgba,
        }
    }

    #[test]
    fn roundtrip_0495_100x75() {
        let img = sample(100, 75);
        let raw = encode(&img, LAYOUT_0495);
        assert_eq!(raw.len(), 8 + 1600 + 30000);
        assert_eq!(&raw[0..4], &1600u32.to_le_bytes());
        assert_eq!(&raw[4..8], &30000u32.to_le_bytes());
        assert_eq!(decode(&raw).unwrap(), img);
    }

    #[test]
    fn roundtrip_0466_uses_official_descriptor() {
        let img = sample(160, 90);
        let raw = encode(&img, LAYOUT_0466);
        assert_eq!(raw.len(), 8 + 1520 + 160 * 90 * 4);
        assert_eq!(&raw[0..4], &1520u32.to_le_bytes());
        let a = &raw[8..8 + 1520];
        assert_eq!(u32::from_le_bytes(a[0x68..0x6c].try_into().unwrap()), 160);
        assert_eq!(u32::from_le_bytes(a[0x6c..0x70].try_into().unwrap()), 90);
        assert_eq!(decode(&raw).unwrap(), img);
    }

    #[test]
    fn detect_layout_matches_official_generations() {
        for (layout, w, h) in [
            (LAYOUT_0292, 100, 75),
            (LAYOUT_0466, 160, 90),
            (LAYOUT_0479, 137, 102),
            (LAYOUT_0495, 100, 75),
        ] {
            let raw = encode(&sample(w, h), layout);
            assert_eq!(detect_layout(&raw), Some(layout), "{layout:?}");
        }
        assert_eq!(detect_layout(&[0u8; 8]), None);
    }

    #[test]
    fn roundtrip_0292_uses_legacy_descriptor() {
        let img = sample(160, 90);
        let raw = encode(&img, LAYOUT_0292);
        assert_eq!(raw.len(), 8 + 0x2b0 + 160 * 90 * 4);
        assert_eq!(&raw[0..4], &0x2b0u32.to_le_bytes());
        let a = &raw[8..8 + 0x2b0];
        assert_eq!(u32::from_le_bytes(a[0x258..0x25c].try_into().unwrap()), 160);
        assert_eq!(u32::from_le_bytes(a[0x25c..0x260].try_into().unwrap()), 90);

        assert!(a[0x80..0x90].iter().all(|&b| b == 0));
        assert_eq!(decode(&raw).unwrap(), img);
    }

    #[test]
    fn decode_accepts_1536_descriptor_with_0495_wh_offset() {
        let img = sample(112, 84);
        let mut raw = Vec::with_capacity(8 + 1536 + img.rgba.len());
        raw.extend_from_slice(&1536u32.to_le_bytes());
        raw.extend_from_slice(&(img.rgba.len() as u32).to_le_bytes());
        let mut descriptor = vec![0u8; 1536];
        descriptor[0x78..0x7c].copy_from_slice(&112u32.to_le_bytes());
        descriptor[0x7c..0x80].copy_from_slice(&84u32.to_le_bytes());
        raw.extend_from_slice(&descriptor);
        raw.extend_from_slice(&swap_rb(&img.rgba));

        assert_eq!(
            detect_layout(&raw),
            Some(Layout {
                descriptor_len: 1536,
                wh_offset: 0x78,
            })
        );
        assert_eq!(decode(&raw).unwrap(), img);
    }

    #[test]
    fn roundtrip_0479_uses_official_descriptor() {
        let img = sample(137, 102);
        let raw = encode(&img, LAYOUT_0479);
        assert_eq!(raw.len(), 8 + 1536 + 137 * 102 * 4);
        assert_eq!(&raw[0..4], &1536u32.to_le_bytes());
        let a = &raw[8..8 + 1536];
        assert_eq!(u32::from_le_bytes(a[0x70..0x74].try_into().unwrap()), 137);
        assert_eq!(u32::from_le_bytes(a[0x74..0x78].try_into().unwrap()), 102);
        assert_eq!(decode(&raw).unwrap(), img);
    }

    #[test]
    fn roundtrip_v555_uses_1680_descriptor() {
        let img = sample(137, 102);
        let raw = encode(&img, LAYOUT_V555);
        assert_eq!(raw.len(), 8 + 1680 + 137 * 102 * 4);
        assert_eq!(&raw[0..4], &1680u32.to_le_bytes());
        let a = &raw[8..8 + 1680];
        assert_eq!(u32::from_le_bytes(a[0x88..0x8c].try_into().unwrap()), 137);
        assert_eq!(u32::from_le_bytes(a[0x8c..0x90].try_into().unwrap()), 102);
        assert_eq!(decode(&raw).unwrap(), img);

        let body = yu_format::yssd::encode_block_body_zlib9(1, 1, 0, &raw);
        assert_eq!(
            &body[12..14],
            &[0x78, 0xda],
            "v555 image block zlib level 9"
        );
        let clen = u32::from_le_bytes(body[8..12].try_into().unwrap());
        let restored = yu_format::yssd::zlib_decompress(&body[12..], clen, b"image", 3).unwrap();
        assert_eq!(restored, raw);
    }

    #[test]
    fn version_selects_layout_and_unknown_versions_do_not_guess() {
        let img = sample(3, 2);
        assert!(decode(&encode(&img, LAYOUT_0466)).is_ok());
        assert!(decode(&encode(&img, LAYOUT_0479)).is_ok());
        assert!(decode(&encode(&img, LAYOUT_0495)).is_ok());
        assert_eq!(layout_for_container_version(0x00c0), Some(LAYOUT_0466));
        assert_eq!(layout_for_container_version(0x0138), Some(LAYOUT_0479));
        assert_eq!(layout_for_container_version(0x01da), Some(LAYOUT_0495));
        assert_eq!(layout_for_container_version(0x01e0), Some(LAYOUT_0495));
        assert_eq!(layout_for_container_version(0x01e1), Some(LAYOUT_0495));
        assert_eq!(layout_for_container_version(0x01e6), Some(LAYOUT_0495));
        assert_eq!(layout_for_container_version(0x01ef), Some(LAYOUT_0495));
        assert_eq!(layout_for_container_version(0x0555), None);
    }

    #[test]
    fn disk_pixel_order_is_official_bgra() {
        for layout in [LAYOUT_0466, LAYOUT_0479, LAYOUT_0495] {
            let img = CapturedImage {
                width: 2,
                height: 1,
                rgba: vec![0x10, 0x20, 0x30, 0xff, 0x40, 0x50, 0x60, 0x80],
            };
            let raw = encode(&img, layout);
            let b_at = 8 + layout.descriptor_len;
            assert_eq!(
                &raw[b_at..b_at + 8],
                &[0x30, 0x20, 0x10, 0xff, 0x60, 0x50, 0x40, 0x80]
            );
            assert_eq!(decode(&raw).unwrap(), img);
        }
    }

    #[test]
    fn rejects_truncated_or_inconsistent() {
        let img = sample(4, 4);
        for layout in [LAYOUT_0466, LAYOUT_0479, LAYOUT_0495] {
            let mut raw = encode(&img, layout);
            raw.truncate(raw.len() - 1);
            assert!(decode(&raw).is_err());
            let mut raw = encode(&img, layout);
            raw[4..8].copy_from_slice(&7u32.to_le_bytes());
            assert!(decode(&raw).is_err());
        }
    }
}
