use yu_diag::Diag;
use yu_gfx::BlendMode;
use yu_gfx::Layer;
use yu_gfx::Op;
use yu_gfx::fixed_pipeline_alpha;

use crate::core::SOLID_BLACK_PX;
use crate::wgpu::passes::DrawKind;
use crate::wgpu::passes::PlannedPass;
use crate::wgpu::passes::TextureRef;
use crate::wgpu::passes::pick_filter;
use crate::wgpu::passes::planner::Planner;
use crate::wgpu::passes::status_reason;
use crate::wgpu::passes::supported_blend;
use crate::wgpu::pipelines::FilterKind;
impl Planner<'_> {
    pub(crate) fn plan_layer(&mut self, op: &Op, layer: &Layer, out: &mut PlannedPass) -> Result<(), Diag> {
        if !layer.visible {
            self.skip(op, "invisible");
            return Ok(());
        }
        if let Some(why) = status_reason(op) {
            self.skip(op, why);
            return Ok(());
        }
        if !layer.parts.is_empty() {
            self.skip(op, "gfx.parts.unsupported");
            return Ok(());
        }
        let Some(blend) = supported_blend(layer.blend) else {
            self.skip(op, format!("blend.{}", layer.blend.name()));
            return Ok(());
        };
        let explicit_size = layer.image_size();
        let (x, y) = (layer.transform.x, layer.transform.y);

        let (scale_x, scale_y) = layer.affine_scale();
        let alpha = fixed_pipeline_alpha(layer.alpha) as f32;
        let kind = if layer.alpha_aware && blend == BlendMode::Normal {
            DrawKind::QuadPixel
        } else {
            DrawKind::Quad
        };
        if self.trace_geometry {
            log::trace!(
                target: "yu-render",
                "[geo] f={} layer={} xy=({:.4},{:.4}) explicit_size={:?} content={} alpha={}",
                self.frame.frame,
                layer.id.display(),
                x,
                y,
                explicit_size.map(|s| (s.width, s.height)),
                self.contents
                    .get(&layer.id)
                    .map(|c| format!(
                        "{}x{} uv=[{:.3},{:.3},{:.3},{:.3}] display={:?}",
                        c.width, c.height, c.uv[0], c.uv[1], c.uv[2], c.uv[3], c.display
                    ))
                    .unwrap_or_else(|| "base".to_string()),
                alpha,
            );
        }

        if let Some(content) = self.contents.for_layer(&layer.id, &layer.texture).cloned() {
            if content.width == 0 || content.height == 0 {
                self.skip(op, "layer.size.zero");
                return Ok(());
            }
            let (draw_w, draw_h) = match content.display {
                Some((w, h)) => (w, h),
                None => match explicit_size {
                    Some(size) => (f64::from(size.width), f64::from(size.height)),
                    None => (f64::from(content.width), f64::from(content.height)),
                },
            };
            let filter = if content.display.is_some() {
                if content.bilinear {
                    FilterKind::Linear
                } else {
                    FilterKind::Point
                }
            } else if !content.is_identity() {
                FilterKind::Point
            } else {
                pick_filter(
                    self.frame,
                    content.width,
                    content.height,
                    draw_w.round() as u32,
                    draw_h.round() as u32,
                )
            };
            let tex_id = content.tex.id;
            let view = content.tex.view.clone();
            return self.draw_uv(
                out,
                blend,
                tex_id,
                &view,
                filter,
                (x, y),
                (draw_w * scale_x, draw_h * scale_y),
                alpha,
                kind,
                content.uv,
            );
        }

        match &layer.texture {
            TextureRef::Movie { asset, frame } => {
                let gpu = &mut *self.gpu;
                let textures = &mut *self.textures;
                let resolved = gpu.ensure_movie(self.ctx, textures, asset, *frame);
                match resolved {
                    Ok(texture_id) => {
                        let texture = gpu.get(texture_id).expect("uploaded movie frame exists");
                        let (natural_width, natural_height) = (texture.width, texture.height);
                        let view = texture.view.clone();
                        let width = explicit_size.map_or(natural_width, |size| size.width);
                        let height = explicit_size.map_or(natural_height, |size| size.height);
                        let filter = pick_filter(self.frame, natural_width, natural_height, width, height);
                        self.draw(
                            out,
                            blend,
                            texture_id,
                            &view,
                            filter,
                            x,
                            y,
                            f64::from(width) * scale_x,
                            f64::from(height) * scale_y,
                            alpha,
                            kind,
                        )
                    }
                    Err(diag) if diag.code.starts_with("asset.") => {
                        self.skip(op, diag.code.to_string());
                        Ok(())
                    }
                    Err(diag) => Err(diag),
                }
            }
            TextureRef::Asset(key) => {
                let gpu = &mut *self.gpu;
                let textures = &mut *self.textures;
                match gpu.ensure_asset(self.ctx, textures, key) {
                    Ok(texture_id) => {
                        let texture = gpu.get(texture_id).expect("uploaded texture exists");
                        let (natural_width, natural_height) = (texture.width, texture.height);
                        let view = texture.view.clone();

                        let width = explicit_size.map_or(natural_width, |size| size.width);
                        let height = explicit_size.map_or(natural_height, |size| size.height);
                        let filter = pick_filter(self.frame, natural_width, natural_height, width, height);
                        self.draw(
                            out,
                            blend,
                            texture_id,
                            &view,
                            filter,
                            x,
                            y,
                            f64::from(width) * scale_x,
                            f64::from(height) * scale_y,
                            alpha,
                            kind,
                        )
                    }
                    Err(diag) if diag.code.starts_with("asset.") => {
                        self.skip(op, diag.code.to_string());
                        Ok(())
                    }
                    Err(diag) => Err(diag),
                }
            }
            TextureRef::SolidBlack1x1 => {
                let texture_id = self
                    .gpu
                    .ensure_solid_color(self.ctx, layer.fill.unwrap_or(SOLID_BLACK_PX))?;
                let texture = self.gpu.get(texture_id).expect("solid texture exists");
                let (natural_width, natural_height) = (texture.width, texture.height);
                let view = texture.view.clone();
                let width = explicit_size.map_or(natural_width, |size| size.width);
                let height = explicit_size.map_or(natural_height, |size| size.height);
                let filter = pick_filter(self.frame, natural_width, natural_height, width, height);
                self.draw(
                    out,
                    blend,
                    texture_id,
                    &view,
                    filter,
                    x,
                    y,
                    f64::from(width) * scale_x,
                    f64::from(height) * scale_y,
                    alpha,
                    kind,
                )
            }
            TextureRef::Offscreen(id) => {
                let Some(target) = self.targets.offscreen(id) else {
                    self.skip(op, "offscreen.missing");
                    return Ok(());
                };
                let (width, height) = (target.width, target.height);
                let view = target.view.clone();
                let filter = FilterKind::from_mode(self.frame.filter.mag);
                self.draw(
                    out,
                    blend,
                    target.id,
                    &view,
                    filter,
                    x,
                    y,
                    f64::from(width) * scale_x,
                    f64::from(height) * scale_y,
                    alpha,
                    kind,
                )
            }
            TextureRef::Snapshot(copy_id) => {
                if let Some(content) = self.targets.snapshot_content(*copy_id).cloned() {
                    let (draw_w, draw_h) = match explicit_size {
                        Some(size) => (f64::from(size.width), f64::from(size.height)),
                        None => (f64::from(content.width), f64::from(content.height)),
                    };
                    let view = content.tex.view.clone();
                    return self.draw_uv(
                        out,
                        blend,
                        content.tex.id,
                        &view,
                        FilterKind::Point,
                        (x, y),
                        (draw_w * scale_x, draw_h * scale_y),
                        alpha,
                        kind,
                        content.uv,
                    );
                }
                let Some(target) = self.targets.snapshot(*copy_id) else {
                    self.skip(op, "snapshot.unsupported");
                    return Ok(());
                };
                let (natural_width, natural_height) = (target.width, target.height);
                let (width, height) = match explicit_size {
                    Some(size) => (size.width, size.height),
                    None => (natural_width, natural_height),
                };
                let view = target.view.clone();
                let filter = pick_filter(self.frame, natural_width, natural_height, width, height);
                self.draw(
                    out,
                    blend,
                    target.id,
                    &view,
                    filter,
                    x,
                    y,
                    f64::from(width) * scale_x,
                    f64::from(height) * scale_y,
                    alpha,
                    kind,
                )
            }
            TextureRef::None => {
                self.skip(op, "texture.none");
                Ok(())
            }
        }
    }
}
