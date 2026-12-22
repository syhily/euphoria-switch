use crate::matrix::Model;
use crate::matrix::affine;
use crate::matrix::blend;
use crate::matrix::fixtures::PanelChild;

impl Model {
    pub(super) fn compose_screen(&self) -> Option<Vec<u8>> {
        let (w, h) = (self.w, self.h);
        let mut screen = [0u8, 0, 0, 255].repeat(w * h);
        let mut order: Vec<(i64, u64, usize)> = (0..4)
            .filter(|&i| self.layers[i].is_some())
            .map(|i| (self.z[i], self.created[i], i))
            .collect();
        let group = self.screen_group.inspect(|group| {
            let created = self.group_created;
            order.push((group.z, created, 4));
        });
        order.sort();
        for &(_, _, i) in &order {
            if i == 4 {
                screen = self.compose_screen_group(screen, group?)?;
                continue;
            }
            if !self.visible[i] || self.alpha[i] <= 0 {
                continue;
            }
            let pixels = self.layers[i].as_ref()?;
            screen = self.compose_layer(screen, pixels, i)?;
        }
        Some(screen)
    }

    pub(super) fn compose_layer(&self, mut screen: Vec<u8>, pixels: &[u8], i: usize) -> Option<Vec<u8>> {
        let (w, h) = (self.w, self.h);
        let (x, y) = self.pos[i];
        let covered = self.sizes[i];
        let scale = if i == 1 { self.scale } else { (1, 1) };
        let linear = self.linear && scale != (1, 1);
        let mode = if i == 1 { self.mode } else { 0 };
        let raw_transition = if i == 1 {
            (self.transition, self.mask)
        } else {
            (None, None)
        };
        let transition = if raw_transition.0.is_some_and(|(t, _)| t != 0 && t < 256) {
            raw_transition
        } else {
            (None, None)
        };
        if covered.0 == 0 || covered.1 == 0 {
            return Some(screen);
        }
        if raw_transition.1.is_some() && raw_transition.0.is_some_and(|(t, _)| t == 0) {
            return Some(screen);
        }
        let mut grid = Vec::with_capacity(covered.0 * covered.1);
        for src in pixels.chunks_exact(4) {
            grid.push(src.try_into().unwrap());
        }
        let mut mmx_state = yu_gfx::surface::engine_row::MmxRowState::default();
        let mut mask_stream = transition
            .0
            .zip(transition.1)
            .map(|((t, ta), _)| blend::ExactMaskStream::new(mode, self.alpha[i], self.alpha_aware[i], t, ta));
        for row in 0..h {
            let Some(left) = (0..w as i64).find(|&px| affine::contains_sized(x, y, px, row as i64, covered, scale))
            else {
                continue;
            };
            let right = (left..w as i64)
                .find(|&px| !affine::contains_sized(x, y, px, row as i64, covered, scale))
                .unwrap_or(w as i64);
            if let (Some((t, ta)), Some(mask)) = (transition.0, transition.1) {
                let start = (row * w + left as usize) * 4;
                let end = (row * w + right as usize) * 4;
                let mut src_line = Vec::with_capacity(end - start);
                let mut mask_line = Vec::with_capacity(end - start);
                for px in left..right {
                    let source = affine::sample_sized(
                        &grid,
                        covered,
                        affine::SamplePos {
                            x,
                            y,
                            dx: px,
                            dy: row as i64,
                        },
                        scale,
                        linear,
                    );
                    src_line.extend_from_slice(&source);
                    mask_line.extend_from_slice(&affine::sample(&mask, x, y, px, row as i64, scale, linear));
                }
                let _ = (t, ta);
                mask_stream
                    .as_mut()
                    .unwrap()
                    .blend_row(&mut screen[start..end], &src_line, &mask_line);
            } else {
                let start = (row as i64 * w as i64 + left) as usize * 4;
                let end = (row as i64 * w as i64 + right) as usize * 4;
                let mut src_line = Vec::with_capacity(end - start);
                for px in left..right {
                    let source = affine::sample_sized(
                        &grid,
                        covered,
                        affine::SamplePos {
                            x,
                            y,
                            dx: px,
                            dy: row as i64,
                        },
                        scale,
                        linear,
                    );
                    src_line.extend_from_slice(&source);
                }
                blend::exact_row(
                    mode,
                    self.alpha[i],
                    self.alpha_aware[i],
                    start,
                    &mut screen[start..end],
                    &src_line,
                    &mut mmx_state,
                );
            }
        }
        Some(screen)
    }

    pub(super) fn compose_screen_group(&self, mut pixels: Vec<u8>, group: PanelChild) -> Option<Vec<u8>> {
        let (w, h) = (self.w, self.h);
        if group.visible {
            if self.mask.is_some() && self.transition.is_some_and(|(t, _)| t == 0) {
                return Some(pixels);
            }
            if let (Some((t, ta)), Some(mask)) = (self.transition.filter(|(t, _)| *t != 0 && *t < 256), self.mask) {
                let _ = (t, ta);
                let mut stream = blend::ExactMaskStream::new(0, self.group_alpha, false, t, ta);
                for py in 0..h {
                    let sy = py as i64 - group.y;
                    if !(0..2).contains(&sy) {
                        continue;
                    }
                    let mut src_line = Vec::new();
                    let mut mask_line = Vec::new();
                    let mut cols = Vec::new();
                    for px in 0..w {
                        let sx = px as i64 - group.x;
                        if (0..2).contains(&sx) {
                            cols.push(px);
                            src_line.extend_from_slice(&group.pixels?[(sy * 2 + sx) as usize]);
                            mask_line.extend_from_slice(&mask[(sy * 2 + sx) as usize]);
                        }
                    }
                    let mut line = Vec::with_capacity(cols.len() * 4);
                    for &px in &cols {
                        let at = (py * w + px) * 4;
                        line.extend_from_slice(&pixels[at..at + 4]);
                    }
                    stream.blend_row(&mut line, &src_line, &mask_line);
                    for (k, &px) in cols.iter().enumerate() {
                        let at = (py * w + px) * 4;
                        pixels[at..at + 4].copy_from_slice(&line[k * 4..k * 4 + 4]);
                    }
                }
            } else {
                let (left, right) = (group.x.max(0), (group.x + 2).min(w as i64));
                if left < right {
                    let mut mmx_state = yu_gfx::surface::engine_row::MmxRowState::default();
                    for row in 0..2i64 {
                        let y = group.y + row;
                        if y < 0 || y >= h as i64 {
                            continue;
                        }
                        let start = (y as usize * w + left as usize) * 4;
                        let end = (y as usize * w + right as usize) * 4;
                        let mut src_line = Vec::with_capacity(end - start);
                        for x in left..right {
                            let src_px: [u8; 4] = group.pixels?[(row * 2 + x - group.x) as usize];
                            src_line.extend_from_slice(&src_px);
                        }
                        blend::exact_row(
                            0,
                            self.group_alpha,
                            false,
                            start,
                            &mut pixels[start..end],
                            &src_line,
                            &mut mmx_state,
                        );
                    }
                }
            }
        }
        Some(pixels)
    }
}
