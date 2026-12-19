use yu_gfx::BlendMode;
use yu_gfx::FilterMode;
use yu_gfx::surface::composite::blend_pixel_shader;
use yu_gfx::surface::composite::layer_alpha;
use yu_gfx::surface::composite::mul255;
use yu_gfx::surface::kernels::RowKernel;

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
    if layer_a == 0 {
        return;
    }

    if transition.as_ref().is_some_and(|mask| mask.t <= 0) {
        return;
    }
    let transition = transition.filter(|mask| mask.t < 256);

    let alpha = if transition.is_some() {
        ((f64::from(layer_a.clamp(0, 256)) * 255.0) / 256.0).round() as u8
    } else {
        layer_alpha(layer_a)
    };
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

    let shader_stage = transition.is_some();

    let mut mm3 = [0; 4];
    for py in clip_y0..clip_y1 {
        let mut kernel = RowKernel::new(
            blend,
            layer_a,
            pixel_alpha,
            ((py * i64::from(dst.width) + clip_x0) * 4) as usize,
            (clip_x1 - clip_x0) as usize,
        )
        .with_mm3(mm3);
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
            let mut mask_pixel = [0u8; 4];
            let alpha = match transition {
                Some(mask) => {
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
                    mask_pixel = mask_px;

                    yu_gfx::mask_transition_alpha(mask_px[2], mask.t, mask.ta, mask.layer_a)
                }
                None => alpha,
            };
            let src_alpha = mul255(src[3], alpha);
            let dst_x = px as u32;
            let dst_y = py as u32;
            let dst_px = dst.pixel(dst_x, dst_y).expect("clipped destination is inside surface");
            let out = if let Some(mask) = &transition {
                let per_channel = !pixel_alpha && mask.layer_a >= 256 && mask.ta > 0 && mask.ta < 256;
                let exact = if blend.engine_effective() == BlendMode::Normal {
                    yu_gfx::mask_transition_normal(dst_px, src, mask_pixel, mask.t, mask.ta, mask.layer_a, pixel_alpha)
                } else {
                    None
                };
                if let Some(out) = exact {
                    out
                } else {
                    let mut out = dst_px;
                    for c in 0..3 {
                        let engine_byte = if per_channel { c } else { 2 };
                        let coverage = mul255(
                            src[3],
                            yu_gfx::mask_transition_alpha(mask_pixel[engine_byte], mask.t, mask.ta, mask.layer_a),
                        );
                        out[c] = yu_gfx::surface::composite::blend_channel_shader(dst_px[c], src[c], coverage, blend);
                    }
                    out
                }
            } else if shader_stage {
                blend_pixel_shader(dst_px, src, src_alpha, blend)
            } else {
                kernel.blend(dst_px, src)
            };
            dst.set_pixel(dst_x, dst_y, out);
        }
        mm3 = kernel.mm3();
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
    let (flip_x, flip_y) = flip.axes();
    let (clip_x0, clip_y0, clip_x1, clip_y1) = clip;
    let src_stride = image.width as usize;
    let dst_stride = dst.width as usize;
    let mut mm3 = [0; 4];
    for py in clip_y0..clip_y1 {
        let sy = if flip_y {
            image.height as i64 - 1 - (py - top)
        } else {
            py - top
        };
        let mut kernel = RowKernel::new(
            BlendMode::Normal,
            layer_a,
            pixel_alpha,
            ((py * i64::from(dst.width) + clip_x0) * 4) as usize,
            (clip_x1 - clip_x0) as usize,
        )
        .with_mm3(mm3);
        if flip_x {
            for px in clip_x0..clip_x1 {
                let sx = image.width as i64 - 1 - (px - left);
                let src_index = ((sy as usize * src_stride) + sx as usize) * 4;
                let dst_index = ((py as usize * dst_stride) + px as usize) * 4;
                let src = image.rgba[src_index..src_index + 4].try_into().unwrap();
                let out = kernel.blend(dst.rgba[dst_index..dst_index + 4].try_into().unwrap(), src);
                dst.rgba[dst_index..dst_index + 4].copy_from_slice(&out);
            }
        } else {
            let src_index = ((sy as usize * src_stride) + (clip_x0 - left) as usize) * 4;
            let src = &image.rgba[src_index..src_index + (clip_x1 - clip_x0) as usize * 4];
            let dst_index = ((py as usize * dst_stride) + clip_x0 as usize) * 4;
            kernel.blend_row(&mut dst.rgba[dst_index..dst_index + src.len()], src);
        }
        mm3 = kernel.mm3();
    }
}
