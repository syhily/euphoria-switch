use crate::matrix::Model;
use crate::matrix::Step;
use crate::matrix::Step::AffinePicture;
use crate::matrix::Step::CellTint;
use crate::matrix::Step::Copy;
use crate::matrix::Step::DropNested;
use crate::matrix::Step::FreezePicture;
use crate::matrix::Step::GroupAlpha;
use crate::matrix::Step::GroupTransition;
use crate::matrix::Step::Mode;
use crate::matrix::Step::NestedImage;
use crate::matrix::Step::Picture;
use crate::matrix::Step::PlaceGroup;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::ScreenCopyRegion;
use crate::matrix::Step::ScreenTile;
use crate::matrix::Step::Show;
use crate::matrix::Step::ShowPicture;
use crate::matrix::Step::TintPicture;
use crate::matrix::Step::Transition;
use crate::matrix::Step::TransitionMask;
use crate::matrix::blend;
use crate::matrix::fixtures::PanelChild;
use crate::matrix::fixtures::bitmap_fixture;
use crate::matrix::fixtures::clamp_region;
use crate::matrix::fixtures::reference_tint;

impl Model {
    pub(super) fn execute_picture_layers(&mut self, step: Step) -> Option<()> {
        let (w, h) = (self.w, self.h);
        match step {
            Picture { screen, rgb, x, y, z } => {
                self.cropped = false;
                let pixels = bitmap_fixture(rgb);
                if screen {
                    self.born(1);
                    self.z[1] = z;
                    self.pos[1] = (x, y);
                    self.alpha_aware[1] = true;
                    self.asset_alpha[1] = Some(true);
                    self.tile = Some((x, y));
                    self.layers[1] = Some(pixels.concat());
                    self.sizes[1] = (2, 2);
                    self.visible[1] = true;
                    self.alpha[1] = 256;
                } else {
                    self.children[1] = Some(PanelChild {
                        x,
                        y,
                        z,
                        nested: false,
                        alpha_aware: true,
                        visible: true,
                        size: (2, 2),
                        pixels: Some(pixels),
                    });
                }
            }
            FreezePicture(screen, rect) => {
                if screen {
                    self.cropped = true;
                    self.execute(Copy(1, 1, false, rect))?;
                } else {
                    let child = self.children[1].as_mut()?;
                    let input = child.pixels?;
                    let old_size = child.size;
                    let [left, top, right, bottom] = clamp_region(
                        rect.unwrap_or([0, 0, old_size.0 as i64 - 1, old_size.1 as i64 - 1]),
                        old_size.0,
                        old_size.1,
                    );
                    let size = ((right - left + 1).max(0) as usize, (bottom - top + 1).max(0) as usize);
                    let mut pixels = [[0; 4]; 4];
                    for y in top..=bottom {
                        for x in left..=right {
                            let source = y as usize * old_size.0 + x as usize;
                            let dest = (y - top) as usize * size.0 + (x - left) as usize;
                            pixels[dest] = input[source];
                        }
                    }
                    child.size = size;
                    child.pixels = Some(pixels);
                }
            }
            ShowPicture(screen, show) => {
                if screen {
                    self.execute(Show(1, show))?;
                } else {
                    self.children[1].as_mut()?.visible = show;
                }
            }
            TintPicture(screen, gain) => {
                if screen {
                    self.execute(CellTint(1, gain))?;
                } else {
                    let child = self.children[1].as_mut()?;
                    reference_tint(child.pixels.as_mut()?.as_flattened_mut(), gain);
                }
            }
            NestedImage(screen, rgb, x, y) => {
                let mut pixels = [[0; 4]; 4];
                let image = bitmap_fixture(rgb);
                let mut mmx_state = yu_gfx::surface::engine_row::MmxRowState::default();
                for j in 0..2i64 {
                    let row = y + j;
                    if !(0..2).contains(&row) {
                        continue;
                    }
                    let columns: Vec<usize> = (0..2i64)
                        .filter(|i| (0..2).contains(&(x + *i)))
                        .map(|i| i as usize)
                        .collect();
                    let Some(&first) = columns.first() else {
                        continue;
                    };
                    let left = (x + first as i64) as usize;
                    let start = (row as usize * 2 + left) * 4;
                    let end = start + columns.len() * 4;
                    let mut dst_flat = Vec::with_capacity(end - start);
                    let mut src_line = Vec::with_capacity(end - start);
                    for (n, &i) in columns.iter().enumerate() {
                        dst_flat.extend_from_slice(&pixels[row as usize * 2 + left + n]);
                        src_line.extend_from_slice(&image[(j * 2 + i as i64) as usize]);
                    }
                    blend::exact_row(0, 256, true, start, &mut dst_flat, &src_line, &mut mmx_state);
                    for (n, chunk) in dst_flat.chunks_exact(4).enumerate() {
                        pixels[row as usize * 2 + left + n].copy_from_slice(chunk);
                    }
                }
                self.nested = Some((screen, pixels));
            }
            Mode(screen, mode) => {
                if screen {
                    self.layers[1].as_ref()?;
                } else if self.nested?.0 {
                    return None;
                }
                self.mode = mode;
            }
            AffinePicture(screen, x, y) => {
                self.scale = (x, y);
                if screen {
                    self.layers[1].as_ref()?;
                } else if self.nested?.0 {
                    return None;
                }
            }
            GroupAlpha(screen, alpha) => {
                if self.nested?.0 != screen {
                    return None;
                }
                self.group_alpha = alpha;
            }
            PlaceGroup(screen, x, y, z, visible) => {
                if screen && self.screen_group.is_none() {
                    self.group_created = self.clock;
                    self.clock += 1;
                }
                self.group_alpha = 256;
                let (target, pixels) = self.nested?;
                if target != screen {
                    return None;
                }
                let child = Some(PanelChild {
                    x,
                    y,
                    z,
                    nested: true,
                    alpha_aware: false,
                    visible,
                    size: (2, 2),
                    pixels: Some(pixels),
                });
                if screen {
                    self.screen_group = child;
                } else {
                    self.children[1] = child;
                }
            }
            DropNested => {
                self.screen_group.take()?;
                self.nested = None;
            }
            TransitionMask(rgb) => {
                self.born(2);
                self.asset_alpha[2] = Some(false);
                self.layers[2] = Some(bitmap_fixture(rgb).concat());
                self.sizes[2] = (2, 2);
                self.visible[2] = true;
                self.pending_visible[2] = false;
                self.pending_visible_dirty[2] = true;
                self.alpha[2] = 256;
                self.mask = Some(bitmap_fixture(rgb));
            }
            Transition(_, t, ta) | GroupTransition(_, t, ta) => {
                self.transition = Some((t, ta));
            }
            ScreenTile(x, y) => {
                self.born(1);
                self.z[1] = 1;
                self.pos[1] = (x, y);
                self.alpha_aware[1] = false;
                self.cropped = false;
                self.tile = Some((x, y));
                let mut pixels = [0, 0, 0, 255].repeat(4);
                pixels[..4].copy_from_slice(&[128, 128, 128, 0]);
                self.layers[1] = Some(pixels);
                self.sizes[1] = (2, 2);
                self.visible[1] = true;
                self.alpha[1] = 256;
            }
            ScreenCopy(_) | ScreenCopyRegion(..) => {
                self.born_by_cgact(3);
                self.alpha_aware[3] = false;
                self.asset_alpha[3] = None;
                let mut pixels = self.compose_screen()?;
                if let ScreenCopyRegion(_, rect) = step {
                    let [left, top, right, bottom] = clamp_region(rect, w, h);
                    let width = (right - left + 1) as usize;
                    let height = (bottom - top + 1) as usize;
                    let mut cropped = Vec::with_capacity(width * height * 4);
                    for y in top..=bottom {
                        let start = ((y as usize * w) + left as usize) * 4;
                        cropped.extend_from_slice(&pixels[start..start + width * 4]);
                    }
                    pixels = cropped;
                    self.sizes[3] = (width, height);
                } else {
                    self.sizes[3] = (w, h);
                }
                self.layers[3] = Some(pixels);
                self.visible[3] = true;
                self.alpha[3] = 256;
            }
            _ => {}
        }
        Some(())
    }
}
