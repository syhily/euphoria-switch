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

    fn one(initial: [u8; 4], upper: [u8; 4]) -> (Texture, Texture) {
        (
            Texture {
                width: 1,
                height: 1,
                rgba: initial.to_vec(),
            },
            Texture {
                width: 1,
                height: 1,
                rgba: upper.to_vec(),
            },
        )
    }

    /// The official pixel of one `merge_golden_full.tsv` row, addressed by kernel and inputs.
    fn golden(kernel: &str, dst: [u8; 4], src: [u8; 4], d: u32, s: u32) -> [u8; 4] {
        let text = |px: [u8; 4]| format!("({})", px.map(|b: u8| b.to_string()).join(", "));
        let evidence = include_str!("../../../../../reverse/evidence/merge_golden_full.tsv");
        let line = evidence
            .lines()
            .skip(1)
            .find(|line| {
                let mut f = line.split('\t');
                f.next() == Some(kernel)
                    && f.next().is_some()
                    && f.next() == Some(text(dst).as_str())
                    && f.next() == Some(text(src).as_str())
                    && f.next() == Some(d.to_string().as_str())
                    && f.next() == Some(s.to_string().as_str())
            })
            .unwrap_or_else(|| panic!("no {kernel} row for dst={dst:?} src={src:?} D={d} S={s}"));
        rgba(line.split('\t').nth(6).unwrap())
    }

    /// The dispatch cases the kernel table of RE-EUPHORIA.md §7.5 names, each read from
    /// `merge_golden_full.tsv` by (kernel, dst, src, D, S): MERGE with an opaque source, a
    /// half-transparent source, an opaque pair, a source layer alpha of 200; MERGE2 with an
    /// opaque source, half-transparent layers with S = 128 / D = 128, S = 1, and a transparent
    /// source onto a D = 128 target.
    #[test]
    fn dispatch_cases_match_their_golden_rows() {
        let evidence = include_str!("../../../../../reverse/evidence/merge_golden_full.tsv");
        let lookup = golden;
        for (merge2, src_alpha, dst_alpha, initial, upper) in [
            (false, 256, 256, [50, 60, 70, 0], [200, 100, 50, 1]),
            (false, 256, 256, [50, 60, 70, 128], [200, 100, 50, 128]),
            (false, 256, 256, [50, 60, 70, 255], [200, 100, 50, 255]),
            (false, 200, 256, [50, 60, 70, 0], [200, 100, 50, 2]),
            (true, 256, 256, [50, 60, 70, 0], [200, 100, 50, 1]),
            (true, 256, 256, [50, 60, 70, 255], [200, 100, 50, 255]),
            (true, 128, 128, [50, 60, 70, 128], [200, 100, 50, 128]),
            (true, 1, 256, [50, 60, 70, 0], [200, 100, 50, 100]),
            (true, 256, 128, [50, 60, 70, 200], [200, 100, 50, 0]),
        ] {
            let kernel = match (merge2, src_alpha, dst_alpha) {
                (false, 256, _) => "0x4025e4",
                (false, _, _) => "0x402514",
                (true, 256, _) => "0x402444",
                (true, _, _) => "0x402340",
            };
            let expected = lookup(kernel, initial, upper, dst_alpha, src_alpha);
            let (mut lower, upper_tex) = one(initial, upper);
            apply_merge_at_layers(&mut lower, &upper_tex, merge2, 0, 0, src_alpha, dst_alpha);
            assert_eq!(
                lower.rgba, expected,
                "{kernel} merge2={merge2} S={src_alpha} D={dst_alpha}"
            );
        }
    }

    /// `merge_overflow_vectors.json`: the dual-alpha kernel called directly with D = S = 256 on
    /// an opaque pair (`dual_probe`; `0x402340` reduces the colour delta to 8 bits before the
    /// final multiply, so it differs from the `0x402444` pixel the dispatch actually produces)
    /// and the MERGE-alpha kernel `0x402514` with a scalar source alpha. S is
    /// the layer alpha, range-checked to 0..256 by the decoder (§4.1 kind 12), so the S > 256
    /// rows document the kernel's 32-bit wrap for inputs no script can reach; the port keeps
    /// its clamp there and is asserted on the reachable row.
    #[test]
    fn overflow_vectors_match_the_reachable_kernels() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/merge_overflow_vectors.flat.tsv"
        ));
        let px4 = |path: &str| -> [u8; 4] {
            let v = nested_u8(get(&evidence, path));
            [v[0], v[1], v[2], v[3]]
        };
        let dual = px4("dual_probe");
        let (mut lower, upper) = one([50, 60, 70, 255], [200, 100, 50, 255]);
        apply_merge_at_layers(&mut lower, &upper, true, 0, 0, 256, 256);
        assert_eq!(
            lower.rgba,
            golden("0x402444", [50, 60, 70, 255], [200, 100, 50, 255], 256, 256),
            "S = 256 dispatches 0x402444"
        );
        assert_ne!(
            lower.rgba, dual,
            "the direct 0x402340 probe is not what any command reaches at S = 256"
        );
        let count = (0..)
            .take_while(|i| {
                evidence
                    .iter()
                    .any(|(p, _)| p == &format!("scalar_alpha.{i}.S"))
            })
            .count();
        assert!(count >= 3);
        for i in 0..count {
            let base = format!("scalar_alpha.{i}");
            let s = int(get(&evidence, &format!("{base}.S"))) as u32;
            let (mut lower, upper) = one(px4(&format!("{base}.dst")), px4(&format!("{base}.src")));
            assert_eq!(
                get(&evidence, &format!("{base}.matches_wrapped")),
                "true",
                "the harness model reproduces the official kernel"
            );
            if s > 256 {
                assert!(matches!(s, 4096 | 65535), "unreachable S values only");
                continue;
            }
            apply_merge_at_layers(&mut lower, &upper, false, 0, 0, s, 256);
            assert_eq!(
                lower.rgba,
                px4(&format!("{base}.official")),
                "0x402514 S={s}"
            );
        }
    }

    /// `merge_copy_vectors_game.json` against the SDK run: the MERGE2 opaque region, the
    /// dual-alpha kernel dispatch and COPY2's frozen copy are identical on the game build
    /// (merge `0x435ac4 -> 0x4355a4`, merge2 `0x43605c -> 0x435b44`, the kernels
    /// `0x402444 -> 0x4024c8`, `0x402340 -> 0x4023c4`, the copy kernel `0x42bc48 -> 0x42b718`;
    /// the kernel trace keeps its 0.474 labels).
    #[test]
    fn merge_copy_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../../reverse/evidence/merge_copy_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../../reverse/evidence/merge_copy_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../../reverse/evidence/merge_copy_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "3");
        let check = rows(include_str!(
            "../../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        for (twin, name) in [("merge", "merge"), ("merge2", "merge2")] {
            assert_eq!(
                get(&diff, &format!("twins.{twin}")),
                get(&check, &format!("code.{name}.generated")),
                "{twin}"
            );
        }
    }

    /// `merge_copy_vectors.json` (real CGACT handler `0x435ac4` → row kernels): `MERGE2` from
    /// (X,Y) to the target's right/bottom edge — the opaque 4x4 case changes exactly the
    /// indices `5,6,7,9,10,11,13,14,15` with the source pixel, through the S = 256 kernel
    /// `0x402444`; a source layer alpha of 128 with target alpha 255 goes through the
    /// dual-alpha kernel `0x402340` and yields the recorded first pixel.
    #[test]
    fn merge2_region_and_dual_alpha_match_the_handler_vectors() {
        use crate::test_evidence::{get, int, ints, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/merge_copy_vectors.flat.tsv"
        ));
        let px4 = |path: &str| -> [u8; 4] {
            let v = nested_u8(get(&evidence, path));
            [v[0], v[1], v[2], v[3]]
        };
        let calls = |path: &str| -> Vec<String> {
            get(&evidence, path)
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|s| s.trim().trim_matches('"').to_string())
                .collect()
        };
        let source = px4("opaque_region.changed_pixel");
        let target = [50, 60, 70, 255];
        let mut lower = Texture {
            width: 4,
            height: 4,
            rgba: target.repeat(16),
        };
        let upper = Texture {
            width: 4,
            height: 4,
            rgba: source.repeat(16),
        };
        let kernels = calls("opaque_region.kernel_calls");
        assert_eq!(kernels[0], "0x43605c", "the MERGE dispatcher");
        assert!(kernels[1..].iter().all(|k| k == "0x402444"), "{kernels:?}");
        apply_merge_at_layers(&mut lower, &upper, true, 1, 1, 256, 255);
        let changed: Vec<i64> = lower
            .rgba
            .chunks_exact(4)
            .enumerate()
            .filter(|(_, p)| *p != target)
            .map(|(i, _)| i as i64)
            .collect();
        assert_eq!(
            changed,
            ints(get(&evidence, "opaque_region.changed_indices"))
        );
        assert!(lower
            .rgba
            .chunks_exact(4)
            .all(|p| *p == source || *p == target));
        assert_eq!(get(&evidence, "opaque_region.outside_unchanged"), "true");

        let src_alpha = int(get(&evidence, "dual_alpha_dispatch.source_alpha")) as u32;
        let dst_alpha = int(get(&evidence, "dual_alpha_dispatch.target_alpha")) as u32;
        assert_eq!(
            calls("dual_alpha_dispatch.kernel_calls"),
            vec!["0x402340"; 4]
        );
        let mut semi = source;
        semi[3] = src_alpha.min(255) as u8;
        let (mut lower, upper) = one(target, semi);
        apply_merge_at_layers(&mut lower, &upper, true, 0, 0, src_alpha, dst_alpha);
        assert_eq!(lower.rgba, px4("dual_alpha_dispatch.official"));
        assert_eq!(
            nested_u8(get(&evidence, "dual_alpha_dispatch.formula")),
            nested_u8(get(&evidence, "dual_alpha_dispatch.official"))
        );
    }
}
