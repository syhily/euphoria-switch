pub fn resize_rgba(src: &[u8], w: i64, h: i64, dx: i64, dy: i64, dx2: i64, dy2: i64) -> Option<(Vec<u8>, u32, u32)> {
    let (nw, nh) = (w + dx + dx2, h + dy + dy2);
    if w <= 0 || h <= 0 || nw < 1 || nh < 1 || nw > 0x2000 || nh > 0x2000 {
        return None;
    }
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for chunk in out.chunks_exact_mut(4) {
        chunk.copy_from_slice(&[128, 128, 128, 0]);
    }
    let sx0 = (-dx).max(0);
    let sy0 = (-dy).max(0);
    let ddx0 = dx.max(0);
    let ddy0 = dy.max(0);
    let copy_w = (w - sx0).min(nw - ddx0);
    let copy_h = (h - sy0).min(nh - ddy0);
    if copy_w > 0 && copy_h > 0 {
        for row in 0..copy_h {
            let si = (((sy0 + row) * w + sx0) as usize) * 4;
            let di = (((ddy0 + row) * nw + ddx0) as usize) * 4;
            let count = (copy_w as usize) * 4;
            out[di..di + count].copy_from_slice(&src[si..si + count]);
        }
    }
    Some((out, nw as u32, nh as u32))
}
