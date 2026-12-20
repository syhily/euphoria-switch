use yu_gfx::BlendMode;
use yu_gfx::FilterMode;

use crate::core::Surface;
use crate::soft::render::ImageRef;
use crate::soft::render::TransitionMask;
use crate::soft::render::sample;
use crate::soft::render::sample::sample_subpixel;

pub struct DirectNormalDraw {
    pub left: i64,
    pub top: i64,
    pub layer_a: i16,
    pub pixel_alpha: bool,
    pub clip: (i64, i64, i64, i64),
}

pub struct DrawImageStyle {
    pub x: f64,
    pub y: f64,
    pub dest_width: f64,
    pub dest_height: f64,
    pub layer_a: i16,
    pub blend: BlendMode,
    pub filter: FilterMode,
    pub pixel_alpha: bool,
}

pub fn draw_image(
    dst: &mut Surface,
    image: ImageRef<'_>,
    params: DrawImageStyle,
    transition: Option<TransitionMask<'_>>,
) {
    let DrawImageStyle {
        x,
        y,
        dest_width,
        dest_height,
        layer_a,
        blend,
        filter,
        pixel_alpha,
    } = params;
    if layer_a <= 0 {
        return;
    }

    let has_mask_name = transition
        .as_ref()
        .is_some_and(|mask| mask.image.width > 0 && mask.image.height > 0);
    if has_mask_name && transition.as_ref().is_some_and(|mask| mask.t == 0) {
        return;
    }
    let transition = transition.filter(|mask| has_mask_name && mask.t < 256);

    if dest_width == 0.0
        || dest_height == 0.0
        || image.width == 0
        || image.height == 0
        || dst.width == 0
        || dst.height == 0
    {
        return;
    }

    let flip_x = dest_width < 0.0;
    let flip_y = dest_height < 0.0;
    let (left, top) = if flip_x { (x + dest_width, y) } else { (x, y) };
    let (left, top) = if flip_y { (left, top + dest_height) } else { (left, top) };
    let width = dest_width.abs();
    let height = dest_height.abs();

    let clip_x0 = (left.floor() as i64).max(0);
    let clip_y0 = (top.floor() as i64).max(0);
    let clip_x1 = ((left + width).ceil() as i64).min(i64::from(dst.width));
    let clip_y1 = ((top + height).ceil() as i64).min(i64::from(dst.height));
    if clip_x1 <= clip_x0 || clip_y1 <= clip_y0 {
        return;
    }
    let integral = left.fract() == 0.0 && top.fract() == 0.0 && width.fract() == 0.0 && height.fract() == 0.0;
    let dest_w_u = width as u32;
    let dest_h_u = height as u32;
    let direct = integral && dest_w_u == image.width && dest_h_u == image.height;
    if direct && transition.is_none() && blend == BlendMode::Normal {
        draw_direct_normal(
            dst,
            image,
            DirectNormalDraw {
                left: left as i64,
                top: top as i64,
                layer_a,
                pixel_alpha,
                clip: (clip_x0, clip_y0, clip_x1, clip_y1),
            },
            FlipMode::from_bools(flip_x, flip_y),
        );
        return;
    }

    let mode_code = blend.code();
    let mut unmasked_stream =
        yu_gfx::surface::engine_row::UnmaskedRowStream::new(yu_gfx::surface::engine_row::UnmaskedRowParams {
            mode_code,
            job67: pixel_alpha,
            layer_a: i32::from(layer_a),
            build: yu_gfx::surface::kernels::KernelBuild::Game,
        });
    let mut masked_stream = transition.map(|mask| {
        yu_gfx::surface::engine_row::MaskedRowStream::new(yu_gfx::surface::engine_row::MaskedRowParams::new(
            i32::from(mask.t),
            i32::from(mask.ta),
            i32::from(mask.layer_a),
            pixel_alpha,
            mode_code,
        ))
    });

    for py in clip_y0..clip_y1 {
        let row_start = (py * i64::from(dst.width) + clip_x0) as usize * 4;
        let row_len = (clip_x1 - clip_x0) as usize * 4;
        let dst_line = &mut dst.rgba[row_start..row_start + row_len];
        let mut src_line = Vec::with_capacity(row_len);
        let mut mask_line = Vec::with_capacity(row_len);
        for px in clip_x0..clip_x1 {
            let dxf = if flip_x {
                x - (px as f64 + 0.5)
            } else {
                (px as f64 + 0.5) - x
            };
            let dyf = if flip_y {
                y - (py as f64 + 0.5)
            } else {
                (py as f64 + 0.5) - y
            };
            let src = if direct {
                let sx = (dxf.max(0.0) as u32).min(image.width - 1);
                let sy = (dyf.max(0.0) as u32).min(image.height - 1);
                image.pixel(sx, sy)
            } else if integral {
                sample(
                    image,
                    dxf.max(0.0) as u32,
                    dyf.max(0.0) as u32,
                    dest_w_u,
                    dest_h_u,
                    filter,
                )
            } else {
                sample_subpixel(image, dxf, dyf, dest_width, dest_height, filter)
            };
            src_line.extend_from_slice(&src);

            if let (Some(mask), Some(_)) = (&transition, &masked_stream) {
                let mask_dxf = if mask.transform.flip_h { dest_width - dxf } else { dxf };
                let mask_dyf = if mask.transform.flip_v { dest_height - dyf } else { dyf };
                let mut mask_px = if integral && dest_w_u == mask.image.width && dest_h_u == mask.image.height {
                    let mx = (mask_dxf.max(0.0) as u32).min(mask.image.width - 1);
                    let my = (mask_dyf.max(0.0) as u32).min(mask.image.height - 1);
                    mask.image.pixel(mx, my)
                } else if integral {
                    sample(
                        mask.image,
                        mask_dxf.max(0.0) as u32,
                        mask_dyf.max(0.0) as u32,
                        dest_w_u,
                        dest_h_u,
                        filter,
                    )
                } else {
                    sample_subpixel(mask.image, mask_dxf, mask_dyf, dest_width, dest_height, filter)
                };
                if mask.transform.reverse {
                    for channel in mask_px.iter_mut().take(3) {
                        *channel = 255 - *channel;
                    }
                }
                mask_line.extend_from_slice(&mask_px);
            }
        }

        if let (Some(stream), Some(_)) = (masked_stream.as_mut(), transition.as_ref()) {
            stream.blend_row(dst_line, &src_line, &mask_line);
        } else {
            unmasked_stream.blend_row(dst_line, &src_line, row_start);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlipMode {
    None,
    Horizontal,
    Vertical,
    Both,
}

impl FlipMode {
    pub const fn from_bools(flip_x: bool, flip_y: bool) -> Self {
        match (flip_x, flip_y) {
            (false, false) => Self::None,
            (true, false) => Self::Horizontal,
            (false, true) => Self::Vertical,
            (true, true) => Self::Both,
        }
    }

    pub const fn axes(self) -> (bool, bool) {
        match self {
            Self::None => (false, false),
            Self::Horizontal => (true, false),
            Self::Vertical => (false, true),
            Self::Both => (true, true),
        }
    }
}

pub fn draw_direct_normal(dst: &mut Surface, image: ImageRef<'_>, params: DirectNormalDraw, flip: FlipMode) {
    let DirectNormalDraw {
        left,
        top,
        layer_a,
        pixel_alpha,
        clip,
    } = params;
    if layer_a <= 0 {
        return;
    }
    let (flip_x, flip_y) = flip.axes();
    let (clip_x0, clip_y0, clip_x1, clip_y1) = clip;
    if clip_x1 <= clip_x0 || clip_y1 <= clip_y0 {
        return;
    }
    let src_stride = image.width as usize;
    let dst_stride = dst.width as usize;
    let mut stream =
        yu_gfx::surface::engine_row::UnmaskedRowStream::new(yu_gfx::surface::engine_row::UnmaskedRowParams {
            mode_code: 0,
            job67: pixel_alpha,
            layer_a: i32::from(layer_a),
            build: yu_gfx::surface::kernels::KernelBuild::Game,
        });
    for py in clip_y0..clip_y1 {
        let sy = if flip_y {
            image.height as i64 - 1 - (py - top)
        } else {
            py - top
        };
        let dst_index = ((py as usize * dst_stride) + clip_x0 as usize) * 4;
        let count = (clip_x1 - clip_x0) as usize * 4;
        let dst_line = &mut dst.rgba[dst_index..dst_index + count];
        if flip_x {
            let mut src_line = Vec::with_capacity(count);
            for px in clip_x0..clip_x1 {
                let sx = image.width as i64 - 1 - (px - left);
                let src_index = ((sy as usize * src_stride) + sx as usize) * 4;
                src_line.extend_from_slice(&image.rgba[src_index..src_index + 4]);
            }
            stream.blend_row(dst_line, &src_line, dst_index);
        } else {
            let src_index = ((sy as usize * src_stride) + (clip_x0 - left) as usize) * 4;
            let src = &image.rgba[src_index..src_index + count];
            stream.blend_row(dst_line, src, dst_index);
        }
    }
}
