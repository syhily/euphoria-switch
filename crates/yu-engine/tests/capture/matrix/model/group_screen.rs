use crate::matrix::Model;
use crate::matrix::Step;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Child;
use crate::matrix::Step::Create;
use crate::matrix::Step::DropGroup;
use crate::matrix::Step::End;
use crate::matrix::Step::GroupBitmap;
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::GroupText;
use crate::matrix::Step::PageClear;
use crate::matrix::Step::Scale;
use crate::matrix::Step::Scale4;
use crate::matrix::Step::ScaleTo;
use crate::matrix::Step::Text;
use crate::matrix::Step::Tint;
use crate::matrix::affine;
use crate::matrix::blend;
use crate::matrix::fixtures::PanelChild;
use crate::matrix::fixtures::clamp_region;
use crate::matrix::fixtures::fixture;
use crate::matrix::fixtures::reference_scale;
use crate::matrix::fixtures::reference_size4;

impl Model {
    pub(super) fn execute_group_and_screen(&mut self, step: Step) -> Option<()> {
        let (w, h) = (self.w, self.h);
        match step {
            Text(i, glyph, x, y) => {
                let pixels = self.layers[i].as_mut()?;
                let (width, height) = self.sizes[i];
                let x = x.clamp(0, width as i64 - 1);
                let y = y.clamp(0, height as i64 - 1);
                if x + 2 <= width as i64 && y + 2 <= height as i64 {
                    for (n, dst) in pixels.chunks_exact_mut(4).enumerate() {
                        let dx = (n % width) as i64 - x;
                        let dy = (n / width) as i64 - y;
                        let color = match (dx, dy) {
                            (0, 0) | (1, 1) => [glyph, 85, 170, 128],
                            (1, 0) => [0; 4],
                            (0, 1) => [32, 64, 96, 255],
                            _ => continue,
                        };
                        dst.copy_from_slice(&color);
                    }
                }
                debug_assert_eq!(pixels.len(), width * height * 4);
            }
            PageClear(i) => {
                self.scale_bases[i] = None;
                self.layers[i].as_mut()?.fill(0);
            }
            GroupText(glyph) => {
                let pixels = self.children[1].as_mut()?.pixels.as_mut()?.as_flattened_mut();
                for (n, dst) in pixels.chunks_exact_mut(4).enumerate() {
                    let color = match n {
                        0 | 3 => [glyph, 85, 170, 128],
                        1 => [0; 4],
                        2 => [32, 64, 96, 255],
                        _ => unreachable!(),
                    };
                    dst.copy_from_slice(&color);
                }
            }
            GroupBitmap => {
                if !self.tinted {
                    return None;
                }
                let source = self.bitmap.as_ref()?.as_flattened();
                let target = self.children[1].as_mut()?.pixels.as_mut()?.as_flattened_mut();
                for (dst, pixel) in target.chunks_exact_mut(4).zip(source.chunks_exact(4)) {
                    let alpha = f64::from(pixel[3]) / 255.0;
                    for c in 0..3 {
                        let old = f64::from(dst[c]);
                        dst[c] = (old + (f64::from(pixel[c]) - old) * alpha).round() as u8;
                    }
                    dst[3] = pixel[3] + (u16::from(dst[3]) * u16::from(255 - pixel[3]) / 255) as u8;
                }
            }
            Child(i, x, y, z, visible) => {
                if self.children[i].is_some() {
                    return None;
                }
                self.children[i] = Some(PanelChild {
                    x,
                    y,
                    z,
                    nested: false,
                    alpha_aware: false,
                    visible,
                    size: (2, 2),
                    pixels: None,
                });
            }
            Tint(i, rgb) => {
                let [_, r, g, b] = rgb.to_be_bytes();
                self.children[i].as_mut()?.pixels = Some([[r, g, b, 255]; 4]);
            }
            GroupCopy(dst, attrs, region) => {
                let [left, top, right, bottom] =
                    region.map_or([0, 0, w as i64 - 1, h as i64 - 1], |region| clamp_region(region, w, h));
                let [Some(a), Some(b)] = self.children else {
                    return None;
                };
                let first = (a, 256, 0, (1, 1), false);
                let second = (
                    b,
                    if b.nested { self.group_alpha } else { 256 },
                    self.mode,
                    if b.nested { self.scale } else { (1, 1) },
                    true,
                );
                let mut ordered = if a.z <= b.z { [first, second] } else { [second, first] };
                if a.nested {
                    ordered.swap(0, 1);
                }
                let (width, height) = ((right - left + 1) as usize, (bottom - top + 1) as usize);
                let mut buffer = vec![[0u8; 4]; width * height];
                for (child, alpha, mode, scale, flip) in ordered {
                    if !child.visible {
                        continue;
                    }
                    if flip && self.mask.is_some() && self.transition.is_some_and(|(t, _)| t == 0) {
                        continue;
                    }
                    let extent = if child.nested || mode != 0 { scale } else { (1, 1) };
                    let mut mmx_state = yu_gfx::surface::engine_row::MmxRowState::default();
                    let mut mask_stream = if flip {
                        self.transition
                            .filter(|(t, _)| *t != 0 && *t < 256)
                            .filter(|_| self.mask.is_some())
                            .map(|(t, ta)| blend::ExactMaskStream::new(mode, alpha, child.alpha_aware, t, ta))
                    } else {
                        None
                    };
                    for y in top..=bottom {
                        let Some(x0) = (left..=right)
                            .find(|&x| affine::contains_sized(child.x, child.y, x, y, child.size, extent))
                        else {
                            continue;
                        };
                        let x1 = (x0..=right)
                            .find(|&x| !affine::contains_sized(child.x, child.y, x, y, child.size, extent))
                            .unwrap_or(right + 1);
                        if let (Some((t, ta)), Some(mask_px), true) =
                            (self.transition.filter(|(t, _)| *t != 0 && *t < 256), self.mask, flip)
                        {
                            let row_start = ((y - top) as usize * width + (x0 - left) as usize) * 4;
                            let row_end = ((y - top) as usize * width + (x1 - left) as usize) * 4;
                            let mut src_line = Vec::with_capacity(row_end - row_start);
                            let mut mask_line = Vec::with_capacity(row_end - row_start);
                            for x in x0..x1 {
                                let source = affine::sample_sized(
                                    child.pixels.as_ref()?,
                                    child.size,
                                    affine::SamplePos {
                                        x: child.x,
                                        y: child.y,
                                        dx: x,
                                        dy: y,
                                    },
                                    if flip { scale } else { (1, 1) },
                                    self.linear,
                                );
                                src_line.extend_from_slice(&source);
                                mask_line.extend_from_slice(&affine::sample(
                                    &mask_px,
                                    child.x,
                                    child.y,
                                    x,
                                    y,
                                    if flip { scale } else { (1, 1) },
                                    self.linear,
                                ));
                            }
                            let mut dst_flat = Vec::with_capacity(row_end - row_start);
                            for px in &buffer[row_start / 4..row_end / 4] {
                                dst_flat.extend_from_slice(px);
                            }
                            let _ = (t, ta);
                            mask_stream
                                .as_mut()
                                .unwrap()
                                .blend_row(&mut dst_flat, &src_line, &mask_line);
                            for (slot, chunk) in dst_flat.chunks_exact(4).enumerate() {
                                buffer[row_start / 4 + slot].copy_from_slice(chunk);
                            }
                        } else {
                            let row_start = ((y - top) as usize * width + (x0 - left) as usize) * 4;
                            let row_end = ((y - top) as usize * width + (x1 - left) as usize) * 4;
                            let mut src_line = Vec::with_capacity(row_end - row_start);
                            for x in x0..x1 {
                                let source = affine::sample_sized(
                                    child.pixels.as_ref()?,
                                    child.size,
                                    affine::SamplePos {
                                        x: child.x,
                                        y: child.y,
                                        dx: x,
                                        dy: y,
                                    },
                                    if flip { scale } else { (1, 1) },
                                    self.linear,
                                );
                                src_line.extend_from_slice(&source);
                            }
                            let mut dst_flat = Vec::with_capacity(row_end - row_start);
                            for px in &buffer[row_start / 4..row_end / 4] {
                                dst_flat.extend_from_slice(px);
                            }
                            blend::exact_row(
                                mode,
                                alpha,
                                child.alpha_aware,
                                row_start,
                                &mut dst_flat,
                                &src_line,
                                &mut mmx_state,
                            );
                            for (slot, chunk) in dst_flat.chunks_exact(4).enumerate() {
                                buffer[row_start / 4 + slot].copy_from_slice(chunk);
                            }
                        }
                    }
                }
                let pixels: Vec<u8> = buffer.iter().flat_map(|px| px.iter().copied()).collect();
                self.born_by_cgact(dst);
                if attrs || self.layers[dst].is_none() {
                    self.visible[dst] = true;
                    self.alpha[dst] = 256;
                }
                self.sizes[dst] = ((right - left + 1) as usize, (bottom - top + 1) as usize);
                self.layers[dst] = Some(pixels);
            }
            DropGroup => {
                self.mode = 0;
                if self.children.iter().all(Option::is_none) {
                    return None;
                }
                self.children = [None; 2];
                self.nested = None;
                self.scale = (1, 1);
            }
            Create(i) => {
                self.born(i);
                self.asset_alpha[i] = Some(false);
                self.cropped = false;
                self.scale_bases[i] = None;
                self.sizes[i] = (w, h);
                self.layers[i] = Some(fixture(w, h, self.asset_seeds[i], i));
                self.visible[i] = true;
                self.alpha[i] = 256;
            }
            Scale4(src, size, region) => {
                if self.scale_bases[src].is_none() {
                    self.scale_bases[src] = Some((self.layers[src].clone()?, self.sizes[src]));
                }
                let (old, old_size) = self.scale_bases[src].clone().unwrap();
                if let Some(next) = reference_size4(&old, old_size, size, region) {
                    self.layers[src] = Some(next);
                    self.sizes[src] = size;
                }
                self.scale_bases[src] = None;
            }
            Scale(src, size, linear, region) | ScaleTo(src, _, size, linear, region) => {
                let dst = match step {
                    ScaleTo(_, dst, ..) => dst,
                    _ => src,
                };
                let (old, old_size) = self.scale_bases[src]
                    .take()
                    .unwrap_or((self.layers[src].clone()?, self.sizes[src]));
                self.born_by_cgact(dst);
                if let Some(flag) = self.asset_alpha[src] {
                    self.alpha_aware[src] = flag;
                }
                self.alpha_aware[dst] = self.alpha_aware[src];
                self.asset_alpha[dst] = None;
                if self.layers[dst].is_none() {
                    self.visible[dst] = true;
                    self.alpha[dst] = 256;
                }
                self.layers[dst] = Some(reference_scale(&old, old_size, size, linear, region));
                self.sizes[dst] = size;
                self.scale_bases[dst] = None;
            }
            Canvas(i, size) => {
                self.born(i);
                self.alpha_aware[i] = false;
                self.scale_bases[i] = None;
                self.sizes[i] = size;
                let mut pixels = [0, 0, 0, 255].repeat(size.0 * size.1);
                pixels[..4].copy_from_slice(&[128, 128, 128, 0]);
                self.layers[i] = Some(pixels);
                self.visible[i] = true;
                self.alpha[i] = 256;
            }
            End(i) => {
                self.scale_bases[i] = None;
                if i == 1 {
                    self.mode = 0;
                }
                self.layers[i].take()?;
                self.visible[i] = true;
                self.pending_visible[i] = false;
                self.pending_visible_dirty[i] = false;
                self.alpha[i] = 256;
                self.pending_alpha[i] = 0;
                self.pending_alpha_dirty[i] = false;
            }
            _ => {}
        }
        Some(())
    }
}
