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

pub fn swap_rb(pixels: &[u8]) -> Vec<u8> {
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
