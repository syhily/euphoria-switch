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
use crate::wgpu::passes::planner::draw::ExactLayerStyle;
use crate::wgpu::passes::planner::draw::QuadDrawDesc;
use crate::wgpu::passes::planner::draw::UvDrawDesc;
use crate::wgpu::passes::status_reason;
use crate::wgpu::pipelines::FilterKind;

struct LayerDrawPlace<'p> {
    pub explicit_size: Option<yu_gfx::SizeU32>,
    pub x: f64,
    pub y: f64,
    pub style: &'p LayerDrawStyle,
}

struct LayerDrawStyle {
    blend: BlendMode,
    kind: DrawKind,
    alpha: f32,
    scale_x: f64,
    scale_y: f64,
    exact: ExactLayerStyle,
}

impl LayerDrawStyle {
    fn of(textures: &mut crate::core::TextureStore, layer: &Layer, blend: BlendMode) -> Self {
        let (scale_x, scale_y) = layer.affine_scale();
        let pixel_alpha = layer.alpha_aware
            || match &layer.texture {
                TextureRef::Asset(key) => textures.resolved_alpha_channel(key),
                _ => false,
            };
        Self {
            blend,
            kind: DrawKind::Quad,
            alpha: fixed_pipeline_alpha(layer.alpha) as f32,
            scale_x,
            scale_y,
            exact: ExactLayerStyle {
                layer_a: layer.alpha,
                pixel_alpha,
                src_size: (0, 0),
            },
        }
    }
}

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
        let blend = layer.blend;
        let explicit_size = layer.image_size();
        let (x, y) = (layer.transform.x, layer.transform.y);
        let style = LayerDrawStyle::of(&mut *self.textures, layer, blend);
        self.trace_layer_geometry(layer, explicit_size, x, y);

        if let Some(content) = self.contents.for_layer(&layer.id, &layer.texture).cloned() {
            return self.plan_content_layer(
                op,
                out,
                &content,
                LayerDrawPlace {
                    explicit_size,
                    x,
                    y,
                    style: &style,
                },
            );
        }

        match &layer.texture {
            TextureRef::Movie { asset, frame } => {
                let resolved = self.gpu.ensure_movie(self.ctx, &mut *self.textures, asset, *frame);
                self.plan_texture_lookup(
                    op,
                    out,
                    resolved,
                    "uploaded movie frame exists",
                    LayerDrawPlace {
                        explicit_size,
                        x,
                        y,
                        style: &style,
                    },
                )
            }
            TextureRef::Asset(key) => {
                let resolved = self.gpu.ensure_asset(self.ctx, &mut *self.textures, key);
                self.plan_texture_lookup(
                    op,
                    out,
                    resolved,
                    "uploaded texture exists",
                    LayerDrawPlace {
                        explicit_size,
                        x,
                        y,
                        style: &style,
                    },
                )
            }
            TextureRef::SolidBlack1x1 => {
                let texture_id = self
                    .gpu
                    .ensure_solid_color(self.ctx, layer.fill.unwrap_or(SOLID_BLACK_PX))?;
                self.plan_texture_lookup(
                    op,
                    out,
                    Ok(texture_id),
                    "solid texture exists",
                    LayerDrawPlace {
                        explicit_size,
                        x,
                        y,
                        style: &style,
                    },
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
                let mut exact = style.exact;
                exact.src_size = (width, height);
                self.draw(
                    out,
                    style.blend,
                    QuadDrawDesc {
                        texture_id: target.id,
                        view: &view,
                        filter,
                        x,
                        y,
                        width: f64::from(width) * style.scale_x,
                        height: f64::from(height) * style.scale_y,
                        alpha: style.alpha,
                        kind: style.kind.clone(),
                        exact_style: Some(exact),
                    },
                )
            }
            TextureRef::Snapshot(copy_id) => self.plan_snapshot_layer(
                op,
                out,
                *copy_id,
                LayerDrawPlace {
                    explicit_size,
                    x,
                    y,
                    style: &style,
                },
            ),
            TextureRef::None => {
                self.skip(op, "texture.none");
                Ok(())
            }
        }
    }

    fn trace_layer_geometry(&self, layer: &Layer, explicit_size: Option<yu_gfx::SizeU32>, x: f64, y: f64) {
        if !self.trace_geometry {
            return;
        }
        let alpha = fixed_pipeline_alpha(layer.alpha) as f32;
        log::trace!(
            target: "yu-render",
            "[geo] f={} layer={} xy=({:.4},{:.4}) explicit_size={:?} content={} alpha={}",
            self.frame.frame,
            layer.id.display(),
            x,
            y,
            explicit_size.map(|s| (s.width, s.height)),
            self.contents
                .get(&layer.id).map_or_else(|| "base".to_string(), |c| format!(
                    "{}x{} uv=[{:.3},{:.3},{:.3},{:.3}] display={:?}",
                    c.width, c.height, c.uv[0], c.uv[1], c.uv[2], c.uv[3], c.display
                )),
            alpha,
        );
    }

    fn plan_content_layer(
        &mut self,
        op: &Op,
        out: &mut PlannedPass,
        content: &crate::wgpu::surfaces::Content,
        params: LayerDrawPlace<'_>,
    ) -> Result<(), Diag> {
        let LayerDrawPlace {
            explicit_size,
            x,
            y,
            style,
        } = params;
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
        let mut exact = style.exact;
        exact.src_size = (content.tex.width, content.tex.height);
        self.draw_uv(
            out,
            style.blend,
            content.tex.id,
            &content.tex.view,
            filter,
            UvDrawDesc {
                x,
                y,
                width: draw_w * style.scale_x,
                height: draw_h * style.scale_y,
                alpha: style.alpha,
                kind: style.kind.clone(),
                uv: content.uv,
                exact_style: Some(exact),
            },
        )
    }

    fn plan_texture_lookup(
        &mut self,
        op: &Op,
        out: &mut PlannedPass,
        resolved: Result<u64, Diag>,
        expect_msg: &str,
        params: LayerDrawPlace,
    ) -> Result<(), Diag> {
        let LayerDrawPlace {
            explicit_size,
            x,
            y,
            style,
        } = params;
        match resolved {
            Ok(texture_id) => {
                let texture = self.gpu.get(texture_id).expect(expect_msg);
                let (natural_width, natural_height) = (texture.width, texture.height);
                let view = texture.view.clone();
                let width = explicit_size.map_or(natural_width, |size| size.width);
                let height = explicit_size.map_or(natural_height, |size| size.height);
                let filter = pick_filter(self.frame, natural_width, natural_height, width, height);
                let mut exact = style.exact;
                exact.src_size = (texture.width, texture.height);
                self.draw(
                    out,
                    style.blend,
                    QuadDrawDesc {
                        texture_id,
                        view: &view,
                        filter,
                        x,
                        y,
                        width: f64::from(width) * style.scale_x,
                        height: f64::from(height) * style.scale_y,
                        alpha: style.alpha,
                        kind: style.kind.clone(),
                        exact_style: Some(exact),
                    },
                )
            }
            Err(diag) if diag.code.starts_with("asset.") => {
                self.skip(op, &diag);
                Ok(())
            }
            Err(diag) => Err(diag),
        }
    }

    fn plan_snapshot_layer(
        &mut self,
        op: &Op,
        out: &mut PlannedPass,
        copy_id: yu_gfx::CopyId,
        params: LayerDrawPlace,
    ) -> Result<(), Diag> {
        let LayerDrawPlace {
            explicit_size,
            x,
            y,
            style,
        } = params;
        if let Some(content) = self.targets.snapshot_content(copy_id).cloned() {
            let (draw_w, draw_h) = match explicit_size {
                Some(size) => (f64::from(size.width), f64::from(size.height)),
                None => (f64::from(content.width), f64::from(content.height)),
            };
            let mut exact = style.exact;
            exact.src_size = (content.tex.width, content.tex.height);
            return self.draw_uv(
                out,
                style.blend,
                content.tex.id,
                &content.tex.view,
                FilterKind::Point,
                UvDrawDesc {
                    x,
                    y,
                    width: draw_w * style.scale_x,
                    height: draw_h * style.scale_y,
                    alpha: style.alpha,
                    kind: style.kind.clone(),
                    uv: content.uv,
                    exact_style: Some(exact),
                },
            );
        }
        let Some(target) = self.targets.snapshot(copy_id) else {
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
        let mut exact = style.exact;
        exact.src_size = (natural_width, natural_height);
        self.draw(
            out,
            style.blend,
            QuadDrawDesc {
                texture_id: target.id,
                view: &view,
                filter,
                x,
                y,
                width: f64::from(width) * style.scale_x,
                height: f64::from(height) * style.scale_y,
                alpha: style.alpha,
                kind: style.kind.clone(),
                exact_style: Some(exact),
            },
        )
    }
}
