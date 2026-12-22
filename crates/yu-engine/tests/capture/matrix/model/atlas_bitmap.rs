use crate::matrix::Model;
use crate::matrix::Step;
use crate::matrix::Step::BitmapAtlas;
use crate::matrix::Step::BitmapDraw;
use crate::matrix::Step::BitmapEnd;
use crate::matrix::Step::BitmapTint;
use crate::matrix::Step::CellDraw;
use crate::matrix::Step::CellTint;
use crate::matrix::Step::ColdBitmapAtlas;
use crate::matrix::Step::ColdCellCopy;
use crate::matrix::Step::ColdFullCopy;
use crate::matrix::fixtures::bitmap_fixture;
use crate::matrix::fixtures::clamp_region;
use crate::matrix::fixtures::decoded_bitmap_fixture;
use crate::matrix::fixtures::reference_tint;

impl Model {
    pub(super) fn execute_atlas_bitmap(&mut self, step: Step) -> Option<()> {
        let (_w, _h) = (self.w, self.h);
        match step {
            ColdBitmapAtlas(rgb) => {
                self.pending_bitmap = Some(rgb);
                self.bitmap = None;
                self.tinted = false;
            }
            ColdFullCopy(i, attrs) => self.execute(ColdCellCopy(i, attrs, [0, 0, 1, 1]))?,
            ColdCellCopy(i, attrs, rect) => {
                self.born(i);
                self.alpha_aware[i] = true;
                let sheet = decoded_bitmap_fixture(self.pending_bitmap.take()?);
                let [left, top, right, bottom] = clamp_region(rect, 2, 2);
                let size = ((right - left + 1).max(0) as usize, (bottom - top + 1).max(0) as usize);
                let mut out = vec![[0; 4]; size.0 * size.1];
                for (index, pixel) in sheet.into_iter().enumerate() {
                    let (x, y) = ((index % 2) as i64, (index / 2) as i64);
                    if (left..=right).contains(&x) && (top..=bottom).contains(&y) {
                        out[(y - top) as usize * size.0 + (x - left) as usize] = pixel;
                    }
                }
                self.bitmap = Some(sheet);
                if attrs || self.layers[i].is_none() {
                    self.alpha[i] = 256;
                    self.visible[i] = true;
                }
                self.layers[i] = Some(out.concat());
                self.sizes[i] = size;
            }
            BitmapAtlas(rgb) => {
                self.pending_bitmap = None;
                self.bitmap = Some(bitmap_fixture(rgb));
                self.tinted = false;
            }
            BitmapTint(gain) => {
                if self.tinted {
                    return None;
                }
                if let Some(rgb) = self.pending_bitmap.take() {
                    self.bitmap = Some(decoded_bitmap_fixture(rgb));
                }
                reference_tint(self.bitmap.as_mut()?.as_flattened_mut(), gain);
                self.tinted = true;
            }
            CellTint(i, gain) => {
                if self.layers[0].is_none() {
                    self.asset_seeds[0] = !u64::from(gain);
                }
                reference_tint(self.layers[i].as_mut()?, gain);
            }
            CellDraw(src, dst, second, x, y) if self.alpha[src] < 256 || self.alpha[dst] < 256 => {
                self.merge(src, dst, second, x, y)?;
            }
            BitmapDraw(i, x, y, _) | CellDraw(_, i, _, x, y) => {
                if self.alpha[i] != 256 {
                    return None;
                }
                let (pixels, stride, dst) = match step {
                    CellDraw(src, ..) if src != i && self.alpha[src] == 256 => {
                        let [input, output] = self.layers.get_disjoint_mut([src, i]).ok()?;
                        (input.as_deref()?, self.sizes[src].0, output.as_mut()?)
                    }
                    BitmapDraw(..) if self.tinted => {
                        (self.bitmap.as_ref()?.as_flattened(), 2, self.layers[i].as_mut()?)
                    }
                    _ => return None,
                };
                let (width, height) = self.sizes[i];
                let source_height = pixels.len() / (stride * 4);
                if x + stride as i64 <= width as i64 && y + source_height as i64 <= height as i64 {
                    for (n, pixel) in pixels.chunks_exact(4).enumerate() {
                        let (dx, dy) = (x + (n % stride) as i64, y + (n / stride) as i64);
                        if !(0..width as i64).contains(&dx) || !(0..height as i64).contains(&dy) {
                            continue;
                        }
                        let offset = (dy as usize * width + dx as usize) * 4;
                        let alpha = f64::from(pixel[3]) / 255.0;
                        for c in 0..3 {
                            let old = f64::from(dst[offset + c]);
                            dst[offset + c] = (old + (f64::from(pixel[c]) - old) * alpha).round() as u8;
                        }
                        dst[offset + 3] =
                            pixel[3] + (u16::from(dst[offset + 3]) * u16::from(255 - pixel[3]) / 255) as u8;
                    }
                }
            }
            BitmapEnd => {
                if self.pending_bitmap.take().is_none() {
                    self.bitmap.take()?;
                }
                self.tinted = false;
            }
            _ => {}
        }
        Some(())
    }
}
