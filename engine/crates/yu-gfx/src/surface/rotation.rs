use super::Texture;

const PI: f64 = 3.1415926535;

fn zero_range(out: &mut Vec<u8>, start: usize, end: usize) {
    if end > out.len() {
        out.resize(end, 0);
    }
    out[start..end].fill(0);
}

fn corner(x: f64, y: f64) -> (i64, i64) {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn source(width: u32, height: u32) -> Texture {
        Texture {
            width,
            height,
            rgba: (0..width * height)
                .flat_map(|i| [i as u8 + 1, i as u8 + 11, i as u8 + 21, i as u8 + 31])
                .collect(),
        }
    }

    #[test]
    fn reused_negative_rotation_keeps_target() {
        let input = source(3, 3);
        let mut target = Texture {
            width: 3,
            height: 3,
            rgba: vec![77; input.rgba.len()],
        };
        let before = target.rgba.clone();
        apply(&input, &mut target, -45);
        assert_eq!(target.rgba, before);
    }

    /// `p0_fpcw_vectors.json` `dynamic.rotation_kernel_4x4_45.crt_word_0x027f`: under the
    /// engine's CRT control word (0x27f) the real kernel `0x434a64` rotating a 4x4 layer by 45°
    /// fills exactly destination pixel 14 and leaves the other 15 zero, truncates 65536·sin 45°
    /// to 46340 and bounds the first corner at 1. (Under Unicorn's reset word 0x0000 the same
    /// call draws nothing.) The exact texel is covered by `rotation_vectors.tsv`.
    #[test]
    fn rotation_4x4_45_under_crt_word_matches_fpcw_vector() {
        use crate::test_evidence::{get, int, ints, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/p0_fpcw_vectors.flat.tsv"
        ));
        let base = "dynamic.rotation_kernel_4x4_45.crt_word_0x027f";
        let input = source(4, 4);
        let out = apply_new(&input, 45);
        assert_eq!((out.width, out.height), (4, 4));
        let pixels: Vec<&[u8]> = out.rgba.chunks_exact(4).collect();
        let drawn: Vec<i64> = pixels
            .iter()
            .enumerate()
            .filter(|(_, px)| **px != [0, 0, 0, 0] && **px != [204; 4])
            .map(|(i, _)| i as i64)
            .collect();
        assert_eq!(
            drawn,
            ints(get(&evidence, &format!("{base}.source_pixels_drawn")))
        );
        assert_eq!(
            pixels.iter().filter(|px| **px == [0, 0, 0, 0]).count() as i64,
            int(get(&evidence, &format!("{base}.zero_pixels")))
        );
        let (sin, cos) = (45.0_f64 * PI / 180.0).sin_cos();
        assert_eq!(
            (65536.0 * sin).trunc() as i64,
            int(get(&evidence, &format!("{base}.fixed_point_sin")))
        );
        let (cx, cy) = (2.0_f64, 2.0_f64);
        assert_eq!(
            corner(cx - cos * cx + sin * cy, cy - sin * cx - cos * cy).0,
            int(get(&evidence, &format!("{base}.corner_k0"))),
            "trunc(cx - cx·cos + cy·sin)"
        );
        let reset = get(
            &evidence,
            "dynamic.rotation_kernel_4x4_45.unicorn_reset_word_0x0000.source_pixels_drawn",
        );
        assert_eq!(
            reset.trim(),
            "[]",
            "the harness word matters: 0x0000 draws nothing"
        );
    }

    /// `rotation_vectors_game.tsv` is the 4 380-case table produced by the game build's kernel
    /// (`0x434a64 -> 0x434544`) and equals the SDK table byte for byte.
    #[test]
    fn game_build_table_is_identical() {
        assert_eq!(
            include_str!("../../../../../reverse/evidence/rotation_vectors_game.tsv"),
            include_str!("../../../../../reverse/evidence/rotation_vectors.tsv")
        );
        let diff = crate::test_evidence::rows(include_str!(
            "../../../../../reverse/evidence/rotation_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(crate::test_evidence::get(&diff, "identical"), "true");
        assert_eq!(crate::test_evidence::get(&diff, "rows"), "4380");
    }

    #[test]
    fn matches_unicorn_vectors() {
        let mut cases = 0;
        for line in include_str!("../../../../../reverse/evidence/rotation_vectors.tsv").lines() {
            if line.starts_with('#') || line.starts_with("width\t") {
                continue;
            }
            let mut fields = line.split('\t');
            let width = fields.next().unwrap().parse::<u32>().unwrap();
            let height = fields.next().unwrap().parse::<u32>().unwrap();
            let angle = fields.next().unwrap().parse::<i64>().unwrap();
            let input = source(width, height);
            let actual = apply_new(&input, angle);
            let expected: Vec<_> = fields
                .next()
                .unwrap()
                .split(' ')
                .flat_map(|value| {
                    let index = value.parse::<i64>().unwrap();
                    match index {
                        -1 => [204; 4],
                        0 => [0; 4],
                        _ => {
                            let i = (index - 1) as usize * 4;
                            [
                                input.rgba[i],
                                input.rgba[i + 1],
                                input.rgba[i + 2],
                                input.rgba[i + 3],
                            ]
                        }
                    }
                })
                .collect();
            assert_eq!(actual.rgba, expected, "size={width}x{height} angle={angle}");
            cases += 1;
        }
        assert_eq!(cases, 4380);
    }
}
