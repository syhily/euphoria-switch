use yu_render::core::Surface;
use yu_render::wgpu::readback::ReadbackCache;
use yu_render::wgpu::readback::trim_bounds_with;

#[test]
fn row_layout_pads_to_256() {
    let (padded, size) = ReadbackCache::row_layout(100, 10).expect("layout");
    assert_eq!(padded, 512);
    assert_eq!(size, 5120);
}

fn opaque_rect(width: u32, height: u32, rect: (u32, u32, u32, u32)) -> Vec<u8> {
    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    let (x0, y0, x1, y1) = rect;
    for y in y0..=y1 {
        for x in x0..=x1 {
            rgba[((y as usize) * (width as usize) + x as usize) * 4 + 3] = 255;
        }
    }
    rgba
}

fn trim_of(width: u32, height: u32, rgba: &[u8], mask: i64) -> Option<(u32, u32, u32, u32)> {
    trim_bounds_with(width, height, mask, |x, y, w, h| {
        let mut out = Vec::with_capacity((w as usize) * (h as usize) * 4);
        for row in y..y + h {
            let start = ((row as usize) * (width as usize) + x as usize) * 4;
            out.extend_from_slice(&rgba[start..start + (w as usize) * 4]);
        }
        Ok(Surface {
            width: w,
            height: h,
            rgba: out,
        })
    })
    .expect("trim")
}

#[test]
fn banded_trim_matches_alpha_bounds() {
    let rgba = opaque_rect(10, 9, (3, 2, 6, 5));
    assert_eq!(trim_of(10, 9, &rgba, 15), Some((3, 2, 6, 5)));

    assert_eq!(trim_of(10, 9, &rgba, 8), Some((0, 2, 9, 8)));

    assert_eq!(trim_of(10, 9, &rgba, 1), Some((0, 0, 6, 8)));

    let empty = vec![0u8; 10 * 9 * 4];
    assert_eq!(trim_of(10, 9, &empty, 15), None);

    let full = opaque_rect(10, 9, (0, 0, 9, 8));
    assert_eq!(trim_of(10, 9, &full, 15), Some((0, 0, 9, 8)));
}

#[test]
fn banded_trim_crosses_multiple_bands() {
    let rgba = opaque_rect(200, 200, (70, 80, 129, 139));
    assert_eq!(trim_of(200, 200, &rgba, 15), Some((70, 80, 129, 139)));
}
