use crate::matrix::Change::H;
use crate::matrix::Change::Invert;
use crate::matrix::Change::Paint;
use crate::matrix::Change::V;
use crate::matrix::Model;
use crate::matrix::Step;
use crate::matrix::Step::Alpha;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Mask;
use crate::matrix::Step::Merge;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Priority;
use crate::matrix::Step::Render;
use crate::matrix::Step::Rotate;
use crate::matrix::Step::Scale;
use crate::matrix::Step::Show;
use crate::matrix::Step::Swap;
use crate::matrix::fixtures::clamp_region;

impl Model {
    pub(super) fn execute_blend_and_transform(&mut self, step: Step) -> Option<()> {
        let (_w, _h) = (self.w, self.h);
        match step {
            Mask(src, dst) => {
                if self.sizes[src] != self.sizes[dst] {
                    return None;
                }
                self.alpha_aware[dst] = true;
                let blues: Vec<_> = self.layers[src].as_ref()?.iter().skip(2).step_by(4).copied().collect();
                for (alpha, blue) in self.layers[dst].as_mut()?.iter_mut().skip(3).step_by(4).zip(blues) {
                    *alpha = blue;
                }
            }
            Merge(src, dst, second, dx, dy) => self.merge(src, dst, second, dx, dy)?,
            Alpha(i, a) => {
                if self.layers[i].is_some() {
                    self.pending_alpha[i] = a.clamp(0, 256);
                    self.pending_alpha_dirty[i] = true;
                }
            }
            Show(i, v) => {
                if self.layers[i].is_some() {
                    self.pending_visible[i] = v;
                    self.pending_visible_dirty[i] = true;
                }
            }
            Copy(src, dst, attrs, rect) => {
                self.born_by_cgact(dst);
                self.copy_flag(src, dst);
                let input = self.layers[src].as_ref()?;
                let (w, h) = self.sizes[src];
                if attrs {
                    self.visible[dst] = self.visible[src];
                    self.alpha[dst] = self.alpha[src];
                    self.pending_alpha[dst] = self.pending_alpha[src];
                    self.pending_alpha_dirty[dst] = self.pending_alpha_dirty[src];
                    if self.layers[dst].is_none() {
                        self.pending_visible[dst] = false;
                        self.pending_visible_dirty[dst] = false;
                    }
                } else if self.layers[dst].is_none() {
                    self.visible[dst] = true;
                    self.pending_visible[dst] = false;
                    self.pending_visible_dirty[dst] = false;
                    self.alpha[dst] = 256;
                    self.pending_alpha[dst] = 0;
                    self.pending_alpha_dirty[dst] = false;
                }
                let [x0, y0, x1, y1] = rect.map_or([0, 0, w as i64 - 1, h as i64 - 1], |rect| clamp_region(rect, w, h));
                let out_w = (x1 - x0 + 1).max(0) as usize;
                let out_h = (y1 - y0 + 1).max(0) as usize;
                self.sizes[dst] = (out_w, out_h);
                let mut out = vec![0; out_w * out_h * 4];
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let a = (y as usize * w + x as usize) * 4;
                        let b = ((y - y0) as usize * out_w + (x - x0) as usize) * 4;
                        out[b..b + 4].copy_from_slice(&input[a..a + 4]);
                    }
                }
                self.layers[dst] = Some(out);
                let base = self.scale_bases[src].clone();
                self.scale_bases[dst] = base;
            }
            Swap(a, b) => {
                self.layers[a].as_ref()?;
                self.layers[b].as_ref()?;
                self.layers.swap(a, b);
                self.sizes.swap(a, b);
                self.visible.swap(a, b);
                self.alpha.swap(a, b);
                self.pos.swap(a, b);
                self.alpha_aware.swap(a, b);
                self.asset_alpha.swap(a, b);
            }
            Rotate(i, 0) => {
                if self.layers[i].is_some() {
                    self.alpha_aware[i] = false;
                    self.asset_alpha[i] = None;
                }
            }
            Rotate(i, 180) => {
                self.alpha_aware[i] = false;
                self.asset_alpha[i] = None;
                let (w, h) = self.sizes[i];
                let old = self.layers[i].clone()?;
                let mut rotated = Vec::with_capacity(old.len());
                for y in (0..h).rev() {
                    for x in (0..w).rev() {
                        let at = (y * w + x) * 4;
                        rotated.extend_from_slice(&old[at..at + 4]);
                    }
                }
                self.layers[i] = Some(rotated);
            }
            Rotate(i, _) => {
                self.alpha_aware[i] = true;
                self.asset_alpha[i] = None;
                self.layers[i] = Some(vec![204; self.sizes[i].0 * self.sizes[i].1 * 4]);
            }
            Priority(i, 0) => self.execute(Scale(i, (4, 4), false, None))?,
            Priority(i, 1) => self.execute(Modify(i, Invert))?,
            Priority(..) => return None,
            Modify(i, op) => {
                self.asset_alpha[i] = None;
                self.scale_bases[i] = None;
                let (w, h) = self.sizes[i];
                let bytes = self.layers[i].as_mut()?;
                let old = bytes.clone();
                for (n, px) in bytes.chunks_exact_mut(4).enumerate() {
                    let (x, y) = (n % w, n / w);
                    match op {
                        H | V => {
                            let pos = if matches!(op, H) {
                                y * w + (w - 1 - x)
                            } else {
                                (h - 1 - y) * w + x
                            };
                            px.copy_from_slice(&old[4 * pos..4 * pos + 4]);
                        }
                        Invert => {
                            for c in &mut px[..3] {
                                *c = 255 - *c;
                            }
                        }
                        Paint(mode, v, rect) => {
                            if let Some([l, t, r, b]) = rect.map(|rect| clamp_region(rect, w, h))
                                && (!(l..=r).contains(&(x as i64)) || !(t..=b).contains(&(y as i64)))
                            {
                                continue;
                            }
                            if mode == 2 {
                                px[3] = v as u8;
                            } else {
                                px.copy_from_slice(&[
                                    (v >> 16) as u8,
                                    (v >> 8) as u8,
                                    v as u8,
                                    if mode == 1 { 255 } else { (v >> 24) as u8 },
                                ]);
                            }
                        }
                    }
                }
                if let Paint(mode, value, rect) = op {
                    let whole_layer = rect.is_none_or(|rect| {
                        let [l, t, r, b] = clamp_region(rect, w, h);
                        l == 0 && t == 0 && r == w as i64 - 1 && b == h as i64 - 1
                    });
                    self.alpha_aware[i] = match mode {
                        3 => ((value >> 24) & 0xff) != 0xff,
                        2 if (value & 0xff) == 255 => !whole_layer,
                        2 => true,
                        _ => self.alpha_aware[i],
                    };
                }
                if i == 2 && self.mask.is_some() {
                    self.mask = Some(std::array::from_fn(|n| bytes[n * 4..n * 4 + 4].try_into().unwrap()));
                }
            }
            Render => self.flush_ea(),
            _ => {}
        }
        Some(())
    }
}
