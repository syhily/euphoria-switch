use super::Texture;

pub const PI: f64 = 3.1415926535;

fn zero_range(out: &mut Vec<u8>, start: usize, end: usize) {
    if end > out.len() {
        out.resize(end, 0);
    }
    out[start..end].fill(0);
}

pub fn corner(x: f64, y: f64) -> (i64, i64) {
    (x.trunc() as i64, y.trunc() as i64)
}

fn span(point: (i64, i64), h: i64, s: i64, c: i64) -> (i64, i64, i64, i64) {
    let a = point.0 + 1 + (h - point.1) * -s / c;
    let b = point.0 + 1 + (-point.1 * c + h * c) / s;
    let end = point.0 + 2 + (h - point.1) * -s / c;
    let end_b = point.0 + 2 + (-point.1 * c + h * c) / s;
    (a, b, end, end_b)
}

pub fn apply(source: &Texture, target: &mut Texture, degrees: i64) {
    let angle = degrees % 360;
    if angle < 0 {
        return;
    }
    let (w, h) = (source.width as i64, source.height as i64);
    if w == 0 || h == 0 {
        target.width = source.width;
        target.height = source.height;
        target.rgba.clear();
        return;
    }
    let theta = angle as f64 * PI / 180.0;
    let (sin, cos) = theta.sin_cos();
    let s = (65536.0 * sin).trunc() as i64;
    let c = (65536.0 * cos).trunc() as i64;
    let cx = w / 2;
    let cy = h / 2;
    let len = source.rgba.len();
    let mut out = vec![0xcc; len + 4 * w as usize + 64];
    if angle == 0 {
        out[..len].copy_from_slice(&source.rgba);
    } else if angle == 180 {
        for y in 0..h {
            for x in 0..w {
                let src = ((h - 1 - y) * w + w - 1 - x) as usize * 4;
                let dst = (y * w + x) as usize * 4;
                out[dst..dst + 4].copy_from_slice(&source.rgba[src..src + 4]);
            }
        }
    } else {
        let p0 = corner(
            cx as f64 - cos * cx as f64 + sin * cy as f64,
            cy as f64 - sin * cx as f64 - cos * cy as f64,
        );
        let p1 = corner(
            (w - cx - 1) as f64 * cos + cx as f64 + sin * cy as f64,
            (w - cx - 1) as f64 * sin + cy as f64 - cos * cy as f64,
        );
        let p2 = corner(
            (w - cx - 1) as f64 * cos + cx as f64 - sin * (h - cy - 1) as f64,
            (w - cx - 1) as f64 * sin + cy as f64 + cos * (h - cy - 1) as f64,
        );
        let p3 = corner(
            cx as f64 - cos * cx as f64 - sin * (h - cy - 1) as f64,
            cy as f64 - sin * cx as f64 + cos * (h - cy - 1) as f64,
        );
        let mut base_x = cx * 65536 + s * cy - c * cx;
        let mut base_y = cy * 65536 - cx * s - c * cy;
        let mut pair = if angle == 90 || angle == 270 {
            Vec::new()
        } else if angle < 90 || (angle > 180 && angle < 270) {
            vec![p0, p2]
        } else {
            vec![p1, p3]
        };
        for y in 0..h {
            let (mut start, mut end) = if angle == 90 || angle == 270 {
                (w / 2 - h / 2, w / 2 + h / 2)
            } else {
                let a = span(pair[0], h, s, c);
                let b = span(pair[1], h, s, c);
                let start = if angle < 180 {
                    a.2.max(b.3)
                } else {
                    a.3.max(b.2)
                };
                let end = if angle < 180 {
                    a.1.min(b.0)
                } else {
                    a.0.min(b.1)
                };
                (start, end)
            };
            start = start.max(0);
            end = end.min(w - 1);
            let row = (y * w * 4) as usize;
            let mut current = row + start as usize * 4;
            zero_range(&mut out, row, current);
            for x in start..end {
                let sx = (base_x + c * x) >> 16;
                let sy = (base_y + s * x) >> 16;
                if sx >= 0 && sy >= 0 && sx < w && sy < h {
                    let src = (sy * w + sx) as usize * 4;
                    if current + 4 > out.len() {
                        out.resize(current + 4, 0);
                    }
                    out[current..current + 4].copy_from_slice(&source.rgba[src..src + 4]);
                }
                current += 4;
            }
            let tail = (w - end).max(0) as usize * 4;
            zero_range(&mut out, current, current + tail);
            base_x -= s;
            base_y += c;
            for point in &mut pair {
                point.1 += 1;
            }
        }
    }
    out.truncate(len);
    target.width = source.width;
    target.height = source.height;
    target.rgba = out;
}

pub fn apply_new(source: &Texture, degrees: i64) -> Texture {
    if degrees % 360 < 0 {
        return Texture {
            width: source.width,
            height: source.height,
            rgba: vec![0xcc; source.rgba.len()],
        };
    }
    let mut target = source.clone();
    apply(source, &mut target, degrees);
    target
}
