use yu_model::event::CapturedImage;

const DESCRIPTOR_LEN: usize = 0x600;
const WH_OFFSET: usize = 0x78;

pub fn swap_rb(pixels: &[u8]) -> Vec<u8> {
    let mut out = pixels.to_vec();
    swap_rb_in_place(&mut out);
    out
}

fn swap_rb_in_place(pixels: &mut [u8]) {
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
}

pub fn encode(image: &CapturedImage) -> Vec<u8> {
    let mut descriptor = vec![0u8; DESCRIPTOR_LEN];
    descriptor[0x80..0x82].copy_from_slice(&256u16.to_le_bytes());
    descriptor[0x89] = 1;
    descriptor[WH_OFFSET..WH_OFFSET + 4].copy_from_slice(&image.width.to_le_bytes());
    descriptor[WH_OFFSET + 4..WH_OFFSET + 8].copy_from_slice(&image.height.to_le_bytes());
    let mut out = Vec::with_capacity(8 + DESCRIPTOR_LEN + image.rgba.len());
    out.extend_from_slice(&(DESCRIPTOR_LEN as u32).to_le_bytes());
    out.extend_from_slice(&(image.rgba.len() as u32).to_le_bytes());
    out.extend_from_slice(&descriptor);
    let pixel_start = out.len();
    out.extend_from_slice(&image.rgba);
    swap_rb_in_place(&mut out[pixel_start..]);
    out
}

pub fn decode(raw: &[u8]) -> Result<CapturedImage, String> {
    if raw.len() < 8 {
        return Err(format!(
            "image block length {} < 8 (segment length header missing)",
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
    if a_len != DESCRIPTOR_LEN || b_end != raw.len() {
        return Err(format!(
            "image block size mismatch: A={a_len} (expected {DESCRIPTOR_LEN}) B={b_len}"
        ));
    }
    let a = &raw[8..a_end];
    let b = &raw[a_end..b_end];
    let w = u32::from_le_bytes([a[WH_OFFSET], a[WH_OFFSET + 1], a[WH_OFFSET + 2], a[WH_OFFSET + 3]]);
    let h = u32::from_le_bytes([a[WH_OFFSET + 4], a[WH_OFFSET + 5], a[WH_OFFSET + 6], a[WH_OFFSET + 7]]);
    let expected = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(4));
    if w == 0 || h == 0 || expected != Some(b_len) {
        return Err(format!("image block size undecidable: w={w} h={h} B={b_len}"));
    }
    Ok(CapturedImage {
        width: w,
        height: h,
        rgba: {
            let mut pixels = b.to_vec();
            swap_rb_in_place(&mut pixels);
            pixels
        },
    })
}
