use super::{FrozenSurface, Texture};

pub(crate) struct Blend {
    pub second: bool,
    pub offset: (i64, i64),
    pub src_alpha: u32,
    pub dst_alpha: u32,
}

impl FrozenSurface {
    pub(crate) fn merged(self, upper: &Self, blend: Blend) -> Self {
        let (dx, dy) = blend.offset;
        let src = upper.canvas();
        let dst = self.canvas();
        if dx >= i64::from(dst.width)
            || dy >= i64::from(dst.height)
            || dx <= -i64::from(src.width)
            || dy <= -i64::from(src.height)
        {
            return self;
        }
        self.edit_pixels(|lower| {
            let materialized;
            let texture = match upper {
                Self::Asset(asset) if asset.is_full() => asset.pixels().as_ref(),
                _ => {
                    materialized = upper.to_texture();
                    &materialized
                }
            };
            apply_merge_at_layers(
                lower,
                texture,
                blend.second,
                dx,
                dy,
                blend.src_alpha,
                blend.dst_alpha,
            );
        })
    }
}

struct MergeTables {
    t: Vec<u16>,
    u: Vec<u16>,
}

static MERGE_TABLES: std::sync::OnceLock<MergeTables> = std::sync::OnceLock::new();

fn merge_tables() -> &'static MergeTables {
    MERGE_TABLES.get_or_init(|| {
        let mut t = vec![0u16; 1 << 16];
        let mut u = vec![0u16; 1 << 16];
        for la in 0u32..256 {
            for ua in 0u32..256 {
                t[((la << 8) | ua) as usize] = (la * ua / 255) as u16;
            }
        }
        for a in 1u32..256 {
            for j in 0u32..256 {
                u[((a << 8) | j) as usize] = (j * 256 / a) as u16;
            }
        }
        MergeTables { t, u }
    })
}

pub fn alpha_span(row: &[u8], width: usize) -> (usize, usize) {
    let mut first = usize::MAX;
    let mut last = 0usize;
    for (x, px) in row.chunks_exact(4).take(width).enumerate() {
        if px[3] != 0 {
            if first == usize::MAX {
                first = x;
            }
            last = x;
        }
    }
    (first, last)
}

pub fn apply_merge_at_layers(
    lower: &mut Texture,
    upper: &Texture,
    merge2: bool,
    dx: i64,
    dy: i64,
    src_layer_alpha: u32,
    dst_layer_alpha: u32,
) {
    let src_la = src_layer_alpha.min(256);
    let dst_la = if merge2 {
        dst_layer_alpha.min(256)
    } else {
        256
    };
    let (uw, uh) = (upper.width as i64, upper.height as i64);
    if uw == 0 || uh == 0 || lower.width == 0 || lower.height == 0 {
        return;
    }

    let x_start = dx.max(0);
    let y_start = dy.max(0);
    let x_end = dx.saturating_add(uw).min(i64::from(lower.width));
    let y_end = dy.saturating_add(uh).min(i64::from(lower.height));
    let w = (x_end - x_start).max(0) as usize;
    let h = (y_end - y_start).max(0) as usize;
    if w == 0 || h == 0 {
        return;
    }
    let lstride = lower.width as usize * 4;
    let ustride = upper.width as usize * 4;
    let ux0 = (x_start - dx) as usize;
    let uy0 = (y_start - dy) as usize;

    let skip_transparent_upper = !merge2 || dst_la == 256;

    let tb = merge_tables();
    for y in 0..h {
        let uy = uy0 + y;
        let urow = &upper.rgba[uy * ustride + ux0 * 4..uy * ustride + (ux0 + w) * 4];

        let (x0, x1) = if skip_transparent_upper {
            let span = alpha_span(urow, w);
            if span.0 > span.1 {
                continue;
            }
            span
        } else {
            (0, w - 1)
        };
        let dy_row = (y_start as usize) + y;
        let dx_col = (x_start as usize) + x0;
        let lrow = &mut lower.rgba
            [dy_row * lstride + dx_col * 4..dy_row * lstride + (dx_col + (x1 - x0) + 1) * 4];
        let urow = &urow[x0 * 4..(x1 + 1) * 4];
        for (lp, up) in lrow.chunks_exact_mut(4).zip(urow.chunks_exact(4)) {
            let la = i64::from(lp[3]);
            let ua = i64::from(up[3]);
            if ua == 0 && !merge2 {
                continue;
            }
            let d = if merge2 {
                (la * i64::from(dst_la)) >> 8
            } else {
                la
            };
            if src_la == 256 {
                let t = i64::from(tb.t[((d as u32) << 8 | ua as u32) as usize]);
                let a_out = (d + ua - t) & 255;
                let u_w = i64::from(tb.u[((a_out as u32) << 8 | ua as u32) as usize]);
                for c in 0..3 {
                    let delta = i64::from(up[c]) - i64::from(lp[c]);
                    lp[c] = (i64::from(lp[c]) + ((delta * u_w) >> 8)) as u8;
                }
                lp[3] = a_out as u8;
            } else if merge2 {
                let t = ((ua + 1) * d) >> 8;
                let w = ((ua - t) * i64::from(src_la)) >> 8;
                let a_out = (d + w) & 255;
                let den = a_out + 1;
                for c in 0..3 {
                    let delta = ((i64::from(up[c]) - i64::from(lp[c])) * i64::from(src_la)) >> 8;
                    let adjustment = delta * ua / den;
                    lp[c] = (i64::from(lp[c]) + adjustment) as u8;
                }
                lp[3] = a_out as u8;
            } else {
                let t = i64::from(tb.t[((la as u32) << 8 | ua as u32) as usize]);
                let w = ((ua - t) * i64::from(src_la)) >> 8;
                let a_out = (la + w) & 255;
                let u_w = i64::from(tb.u[((a_out as u32) << 8 | ua as u32) as usize]);
                let prod = u_w * i64::from(src_la);
                for c in 0..3 {
                    let delta = i64::from(up[c]) - i64::from(lp[c]);
                    lp[c] = (i64::from(lp[c]) + ((delta * prod) >> 16)) as u8;
                }
                lp[3] = a_out as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba(text: &str) -> [u8; 4] {
        let inner = text.trim_matches(|c| c == '(' || c == ')');
        let mut out = [0u8; 4];
        for (slot, value) in out.iter_mut().zip(inner.split(", ")) {
            *slot = value.parse().unwrap();
        }
        out
    }

    #[test]
    fn matches_22540_unicorn_vectors() {
        // RE-EUPHORIA.md §7.5: every kernel the MERGE / MERGE2 dispatch can select, executed on the
        // real SDK code (uc_full.py), read straight from the evidence file.
        let mut cases = 0;
        let mut direct_probes = 0;
        for line in include_str!("../../../../../reverse/evidence/merge_golden_full.tsv")
            .lines()
            .skip(1)
        {
            let mut fields = line.split('\t');
            let (kernel, path) = (fields.next().unwrap(), fields.next().unwrap());
            let dst = rgba(fields.next().unwrap());
            let src = rgba(fields.next().unwrap());
            let d: u32 = fields.next().unwrap().parse().unwrap();
            let s: u32 = fields.next().unwrap().parse().unwrap();
            let expected = rgba(fields.next().unwrap());
            let (merge2, src_alpha, dst_alpha) = match (kernel, path) {
                ("0x4025e4", "MERGE") => (false, 256, 256),
                ("0x402514", "MERGE-alpha") => (false, s, 256),
                ("0x402444", "MERGE2") => (true, 256, d),
                // The dispatch selects the dual-alpha kernel only for S != 256; the S == 256 rows
                // call 0x402340 directly and are unreachable from any command.
                ("0x402340", "MERGE2-dual") if s != 256 => (true, s, d),
                ("0x402340", "MERGE2-dual") => {
                    direct_probes += 1;
                    continue;
                }
                _ => panic!("unexpected row {kernel} {path}"),
            };
            let mut lower = Texture {
                width: 1,
                height: 1,
                rgba: dst.to_vec(),
            };
            let upper = Texture {
                width: 1,
                height: 1,
                rgba: src.to_vec(),
            };
            apply_merge_at_layers(&mut lower, &upper, merge2, 0, 0, src_alpha, dst_alpha);
            assert_eq!(
                lower.rgba, expected,
                "{path} dst={dst:?} src={src:?} D={d} S={s}"
            );
            cases += 1;
        }
        assert_eq!((cases, direct_probes), (20580, 1960));
    }

    #[test]
    fn reverse_engineered_kernel_vectors() {
        let cases = [
            (
                false,
                256,
                256,
                [50, 60, 70, 0],
                [200, 100, 50, 1],
                [200, 100, 50, 1],
            ),
            (
                false,
                256,
                256,
                [50, 60, 70, 128],
                [200, 100, 50, 128],
                [149, 86, 56, 192],
            ),
            (
                false,
                256,
                256,
                [50, 60, 70, 255],
                [200, 100, 50, 255],
                [200, 100, 50, 255],
            ),
            (
                false,
                200,
                256,
                [50, 60, 70, 0],
                [200, 100, 50, 2],
                [28, 122, 38, 1],
            ),
            (
                true,
                256,
                256,
                [50, 60, 70, 0],
                [200, 100, 50, 1],
                [200, 100, 50, 1],
            ),
            (
                true,
                256,
                256,
                [50, 60, 70, 255],
                [200, 100, 50, 255],
                [200, 100, 50, 255],
            ),
            (
                true,
                128,
                128,
                [50, 60, 70, 128],
                [200, 100, 50, 128],
                [134, 82, 59, 112],
            ),
            (
                true,
                1,
                256,
                [50, 60, 70, 0],
                [200, 100, 50, 100],
                [50, 60, 226, 0],
            ),
            (
                true,
                256,
                128,
                [50, 60, 70, 200],
                [200, 100, 50, 0],
                [50, 60, 70, 100],
            ),
        ];
        for (merge2, src, dst, initial, upper, expected) in cases {
            let mut lower = Texture {
                width: 1,
                height: 1,
                rgba: initial.to_vec(),
            };
            let upper = Texture {
                width: 1,
                height: 1,
                rgba: upper.to_vec(),
            };
            apply_merge_at_layers(&mut lower, &upper, merge2, 0, 0, src, dst);
            assert_eq!(lower.rgba, expected, "merge2={merge2} S={src} D={dst}");
        }
    }
}
