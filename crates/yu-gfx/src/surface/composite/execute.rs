use crate::FilterMode;
use crate::FrozenFill;
use crate::FrozenSurface;
use crate::surface::Pixels;
use crate::surface::Texture;
use crate::surface::composite::Composite;
use crate::surface::composite::Input;
use crate::surface::engine_row::MaskedRowParams;
use crate::surface::engine_row::MaskedRowStream;
use crate::surface::engine_row::UnmaskedRowParams;
use crate::surface::engine_row::UnmaskedRowStream;
use crate::surface::engine_row::bgra_swap_rb_in_place;
use crate::surface::kernels::KernelBuild;

impl Composite {
    pub(crate) fn execute(self) -> Texture {
        let clear_bgra = [self.clear[2], self.clear[1], self.clear[0], self.clear[3]];
        let mut dst = Texture {
            width: self.size.width,
            height: self.size.height,
            rgba: clear_bgra.repeat((self.size.width * self.size.height) as usize),
        };
        for Input {
            surface,
            src: (sx, sy),
            dst: (x, y),
            size,
            raw_alpha,
            pixel_alpha,
            mode,
            filter,
            covered,
            extent,
            flip,
            origin,
            transition,
        } in self.inputs
        {
            if raw_alpha <= 0 || (transition.is_some() && transition.as_ref().is_some_and(|m| m.t == 0)) {
                continue;
            }
            let active_transition = transition.as_ref().filter(|mask| mask.t < 256);
            let count = size.width as usize * 4;
            let sample = |column: u32, row: u32| {
                if covered.width == 0 || covered.height == 0 || extent.width == 0 || extent.height == 0 {
                    return [0; 4];
                }
                let mut px = i64::from(x + column) - origin.0;
                let mut py = i64::from(y + row) - origin.1;
                if flip.0 {
                    px = i64::from(extent.width) - 1 - px;
                }
                if flip.1 {
                    py = i64::from(extent.height) - 1 - py;
                }
                let pixel = |x: u32, y: u32| surface.pixel(i64::from(x), i64::from(y)).unwrap_or([0; 4]);
                if filter == FilterMode::Point {
                    let x = ((2 * px + 1) * i64::from(covered.width) / (2 * i64::from(extent.width))) as u32;
                    let y = ((2 * py + 1) * i64::from(covered.height) / (2 * i64::from(extent.height))) as u32;
                    return pixel(x, y);
                }
                let axis = |d: i64, src: u32, dst: u32| {
                    let t = ((2 * d + 1) * i64::from(src) * 32768 / i64::from(dst) - 32768).max(0);
                    let index = (t >> 16) as u32;
                    if index >= src {
                        (src - 1, 0)
                    } else {
                        (index, (t & 0xffff) as u32)
                    }
                };
                let (x0, fx) = axis(px, covered.width, extent.width);
                let (y0, fy) = axis(py, covered.height, extent.height);
                let x1 = (x0 + 1).min(covered.width - 1);
                let y1 = (y0 + 1).min(covered.height - 1);
                let taps = [pixel(x0, y0), pixel(x1, y0), pixel(x0, y1), pixel(x1, y1)];
                let fx = u64::from(fx);
                let fy = u64::from(fy);
                let weights = [
                    (65536 - fx) * (65536 - fy),
                    fx * (65536 - fy),
                    (65536 - fx) * fy,
                    fx * fy,
                ];
                std::array::from_fn(|c| {
                    let sum = taps
                        .iter()
                        .zip(weights)
                        .map(|(px, w)| u64::from(px[c]) * w)
                        .sum::<u64>()
                        + (1 << 31);
                    (sum >> 32).min(255) as u8
                })
            };

            let (source_covered_w, source_covered_h) = match &surface {
                FrozenSurface::Fill(fill) => (fill.covered.width, fill.covered.height),
                _ => (0, 0),
            };
            let unscaled = active_transition.is_none() && flip == (false, false) && extent == covered;
            let source = match &surface {
                FrozenSurface::Asset(asset) if unscaled && asset.origin == (0, 0) && asset.canvas == asset.covered => {
                    Source::Rows(asset.storage_pixels())
                }
                FrozenSurface::Fill(fill) if fill.padding != [0; 4] || fill.covered != fill.canvas => {
                    Source::Canvas(fill)
                }
                FrozenSurface::Fill(fill)
                    if covered.width == fill.covered.width && covered.height == fill.covered.height =>
                {
                    Source::Uniform(fill.rgba)
                }
                _ => Source::Sampled,
            };

            let row_offset_base = ((y as usize) * (dst.width as usize) + (x as usize)) * 4;
            if let Some(transition) = active_transition {
                let mut stream = MaskedRowStream::new(MaskedRowParams::new(
                    i32::from(transition.t),
                    i32::from(transition.ta),
                    i32::from(transition.layer_a),
                    pixel_alpha,
                    mode.code(),
                ));
                let mut src_line = Vec::with_capacity(count);
                let mut mask_line = Vec::with_capacity(count);
                for row in 0..size.height {
                    let offset = row_offset_base + (row as usize) * (dst.width as usize) * 4;
                    let line = &mut dst.rgba[offset..offset + count];
                    src_line.clear();
                    mask_line.clear();
                    for column in 0..size.width {
                        src_line.extend_from_slice(&sample(column, row));
                        let mx = i64::from(x + column) - origin.0;
                        let my = i64::from(y + row) - origin.1;
                        mask_line.extend_from_slice(&transition.mask.pixel(mx, my).unwrap_or([0; 4]));
                    }
                    stream.blend_row_bgra_target(line, &src_line, &mask_line);
                }
                continue;
            }

            let mut stream = UnmaskedRowStream::new(UnmaskedRowParams {
                mode_code: mode.code(),
                job67: pixel_alpha,
                layer_a: i32::from(raw_alpha),
                build: KernelBuild::Game,
            });
            let unscaled = flip == (false, false) && extent == covered;
            let mut src_line = Vec::with_capacity(count);
            for row in 0..size.height {
                let offset = row_offset_base + (row as usize) * (dst.width as usize) * 4;
                let line = &mut dst.rgba[offset..offset + count];
                if let Source::Rows(pixels) = &source
                    && unscaled
                    && matches!(&surface, FrozenSurface::Asset(a) if a.origin == (0, 0) && a.canvas == a.covered)
                {
                    let start = row_slice_start(pixels.get(), sx, sy, x, y, row, origin);
                    stream.blend_row_bgra_target(line, &pixels.get().rgba[start..start + count], offset);
                    continue;
                }
                src_line.clear();
                match &source {
                    Source::Rows(pixels)
                        if unscaled
                            && matches!(&surface, FrozenSurface::Asset(a) if a.origin == (0, 0) && a.canvas == a.covered) =>
                    {
                        let start = row_slice_start(pixels.get(), sx, sy, x, y, row, origin);
                        src_line.extend_from_slice(&pixels.get().rgba[start..start + count]);
                    }
                    Source::Uniform(px) if unscaled => {
                        src_line.resize(count, 0);
                        for d in src_line.as_chunks_mut::<4>().0 {
                            d.copy_from_slice(px);
                        }
                    }
                    Source::Canvas(fill) if unscaled => {
                        for column in 0..size.width {
                            let px = if row < source_covered_h && column < source_covered_w {
                                fill.rgba
                            } else {
                                fill.padding
                            };
                            src_line.extend_from_slice(&px);
                        }
                    }
                    _ => {
                        for column in 0..size.width {
                            src_line.extend_from_slice(&sample(column, row));
                        }
                    }
                }
                stream.blend_row_bgra_target(line, &src_line, offset);
            }
        }
        bgra_swap_rb_in_place(&mut dst.rgba);
        dst
    }
}

enum Source<'a> {
    Rows(&'a Pixels),
    Uniform([u8; 4]),
    Canvas(&'a FrozenFill),
    Sampled,
}

fn row_slice_start(pixels: &Texture, sx: u32, sy: u32, x: u32, y: u32, row: u32, origin: (i64, i64)) -> usize {
    let source_x = sx + (i64::from(x) - origin.0) as u32;
    let source_y = sy + (i64::from(y + row) - origin.1) as u32;
    (source_y as usize * pixels.width as usize + source_x as usize) * 4
}
