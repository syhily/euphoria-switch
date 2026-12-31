use crate::GlyphBitmap;
use crate::TextStyle;
use crate::image::GlyphImage;
use crate::render::CellRect;
use crate::render::paint::Blit;
use crate::render::paint::dilate;
use crate::render::paint::paint_gradient;
use crate::render::paint::paint_solid;
use crate::render::rotate_quarter;
use crate::style::Rotation;

#[must_use]
pub(crate) fn compose_glyph(
    base: &GlyphBitmap,
    style: &TextStyle,
    gradient_range: Option<(f32, f32)>,
    cell: CellRect,
) -> GlyphImage {
    if base.is_empty() {
        return GlyphImage::empty(base.advance);
    }
    let base_left = base.bearing_x;
    let base_top = -base.bearing_y;
    let base_w = base.width as i32;
    let base_h = base.height as i32;

    let outline_r = style.outline.map_or(0, |o| o.width as i32);
    let outline_rect = if outline_r > 0 {
        Some((
            base_left - outline_r,
            base_top - outline_r,
            base_w + outline_r * 2,
            base_h + outline_r * 2,
        ))
    } else {
        None
    };
    let silhouette_rect = style.shadow.map_or((base_left, base_top, base_w, base_h), |s| {
        if s.include_outline {
            outline_rect.unwrap_or((base_left, base_top, base_w, base_h))
        } else {
            (base_left, base_top, base_w, base_h)
        }
    });
    let shadow_rect = style.shadow.map(|s| {
        (
            silhouette_rect.0 + i32::from(s.dx),
            silhouette_rect.1 + i32::from(s.dy),
            silhouette_rect.2,
            silhouette_rect.3,
        )
    });

    let mut x0 = base_left;
    let mut y0 = base_top;
    let mut x1 = base_left + base_w;
    let mut y1 = base_top + base_h;
    if let Some((x, y, w, h)) = outline_rect {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x + w);
        y1 = y1.max(y + h);
    }
    if let Some((x, y, w, h)) = shadow_rect {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x + w);
        y1 = y1.max(y + h);
    }
    let width = (x1 - x0).max(1) as u32;
    let height = (y1 - y0).max(1) as u32;

    let mut fill = vec![0u8; (width as usize) * (height as usize)];
    Blit {
        dst: &mut fill,
        dw: width,
        dh: height,
        src: &base.coverage,
        sw: base_w,
        sh: base_h,
    }
    .at(base_left - x0, base_top - y0);

    let mut outline_cov: Option<Vec<u8>> = None;
    if let Some(o) = style.outline
        && o.width > 0
    {
        let (cov, _, _) = dilate(&base.coverage, base_w, base_h, o.width as i32);
        let ow = base_w + outline_r * 2;
        let oh = base_h + outline_r * 2;
        let mut placed = vec![0u8; (width as usize) * (height as usize)];
        Blit {
            dst: &mut placed,
            dw: width,
            dh: height,
            src: &cov,
            sw: ow,
            sh: oh,
        }
        .at(base_left - outline_r - x0, base_top - outline_r - y0);
        outline_cov = Some(placed);
    }

    let shadow_cov = style.shadow.and_then(|s| {
        if s.blur != 0 {
            return None;
        }
        let mut cov = vec![0u8; (width as usize) * (height as usize)];
        match (&outline_cov, s.include_outline) {
            (Some(o), true) => {
                Blit {
                    dst: &mut cov,
                    dw: width,
                    dh: height,
                    src: o,
                    sw: width as i32,
                    sh: height as i32,
                }
                .at(i32::from(s.dx), i32::from(s.dy));
            }
            _ => Blit {
                dst: &mut cov,
                dw: width,
                dh: height,
                src: &base.coverage,
                sw: base_w,
                sh: base_h,
            }
            .at(i32::from(s.dx) + (base_left - x0), i32::from(s.dy) + (base_top - y0)),
        }
        Some(cov)
    });

    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];

    if let (Some(s), Some(cov)) = (style.shadow, shadow_cov.as_ref()) {
        paint_solid(&mut rgba, width, height, cov, s.color);
    }
    if let (Some(o), Some(cov)) = (style.outline, outline_cov.as_ref()) {
        paint_solid(&mut rgba, width, height, cov, o.color);
    }
    paint_gradient(&mut rgba, width, height, &fill, style, y0, gradient_range);

    let mut image = GlyphImage {
        width,
        height,
        left: x0,
        top: y0,
        advance: base.advance,
        rgba,
    };
    if style.rotation == Rotation::QuarterClockwise {
        image = rotate_quarter(&image, cell);
    }
    image
}
