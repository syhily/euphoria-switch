use crate::matrix::Model;
use crate::matrix::affine;
use crate::matrix::blend;
use crate::matrix::fixtures::*;
use crate::matrix::transition;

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
        let transition = if i == 1 && self.transition.is_some_and(|(t, _)| t < 256) {
            (self.transition, self.mask)
        } else {
            (None, None)
        };
        if covered.0 == 0 || covered.1 == 0 {
            return Some(screen);
        }
        let mut grid = Vec::with_capacity(covered.0 * covered.1);
        for src in pixels.chunks_exact(4) {
            grid.push(src.try_into().unwrap());
        }
        let mut mm3 = [0; 4];
        for row in 0..h {
            let Some(left) = (0..w as i64).find(|&px| affine::contains_sized(x, y, px, row as i64, covered, scale))
            else {
                continue;
            };
            let right = (left..w as i64)
                .find(|&px| !affine::contains_sized(x, y, px, row as i64, covered, scale))
                .unwrap_or(w as i64);
            let mut job = None;
            for px in left..right {
                let at = (row * w + px as usize) * 4;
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
                let dst: [u8; 4] = screen[at..at + 4].try_into().unwrap();
                if let (Some((t, ta)), Some(mask)) = (transition.0, transition.1) {
                    let mask = affine::sample(&mask, x, y, px, row as i64, scale, linear);
                    transition::reference(
                        &mut screen[at..at + 4],
                        &source,
                        &mask,
                        t,
                        ta,
                        self.alpha[i],
                        self.alpha_aware[i],
                    );
                } else {
                    let job = job.get_or_insert_with(|| {
                        blend::Job::new(mode, self.alpha[i], self.alpha_aware[i], at, (right - left) as usize)
                            .with_mm3(mm3)
                    });
                    screen[at..at + 4].copy_from_slice(&job.blend(dst, source));
                }
            }
            if let Some(job) = job {
                mm3 = job.mm3();
            }
        }
        Some(screen)
    }

    pub(super) fn compose_screen_group(&self, mut pixels: Vec<u8>, group: PanelChild) -> Option<Vec<u8>> {
        let (w, h) = (self.w, self.h);
        if group.visible {
            if let (Some((t, ta)), Some(mask)) = (self.transition.filter(|(t, _)| *t < 256), self.mask) {
                for (n, dst) in pixels.chunks_exact_mut(4).enumerate() {
                    let (x, y) = ((n % w) as i64 - group.x, (n / w) as i64 - group.y);
                    if (0..2).contains(&x) && (0..2).contains(&y) {
                        transition::reference(
                            dst,
                            &group.pixels?[(y * 2 + x) as usize],
                            &mask[(y * 2 + x) as usize],
                            t,
                            ta,
                            self.group_alpha,
                            false,
                        );
                    }
                }
            } else {
                let (left, right) = (group.x.max(0), (group.x + 2).min(w as i64));
                if left < right {
                    let mut mm3 = [0; 4];
                    for row in 0..2i64 {
                        let y = group.y + row;
                        if y < 0 || y >= h as i64 {
                            continue;
                        }
                        let mut job = blend::Job::new(
                            0,
                            self.group_alpha,
                            false,
                            (y as usize * w + left as usize) * 4,
                            (right - left) as usize,
                        )
                        .with_mm3(mm3);
                        for x in left..right {
                            let at = (y as usize * w + x as usize) * 4;
                            let dst: [u8; 4] = pixels[at..at + 4].try_into().unwrap();
                            pixels[at..at + 4]
                                .copy_from_slice(&job.blend(dst, group.pixels?[(row * 2 + x - group.x) as usize]));
                        }
                        mm3 = job.mm3();
                    }
                }
            }
        }
        Some(pixels)
    }
}
