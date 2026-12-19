use yu_diag::Diag;
use yu_gfx::BlendMode;
use yu_gfx::TextureRef;

use crate::wgpu::device::code;
use crate::wgpu::passes::Draw;
use crate::wgpu::passes::DrawKind;
use crate::wgpu::passes::PlannedPass;
use crate::wgpu::passes::planner::Planner;
use crate::wgpu::passes::push_quad_uv;
use crate::wgpu::pipelines::FilterKind;
impl Planner<'_> {
    pub(crate) fn image_ref(&mut self, texture: &TextureRef) -> Result<(u64, u32, u32), String> {
        match texture {
            TextureRef::Movie { asset, frame } => {
                let gpu = &mut *self.gpu;
                let textures = &mut *self.textures;
                let id = gpu
                    .ensure_movie(self.ctx, textures, asset, *frame)
                    .map_err(|diag| diag.code.to_string())?;
                let t = gpu.get(id).expect("uploaded movie frame exists");
                Ok((id, t.width, t.height))
            }
            TextureRef::Asset(_) | TextureRef::SolidBlack1x1 => {
                let layer_like = TextureRef::SolidBlack1x1;
                let _ = layer_like;
                match texture {
                    TextureRef::Asset(key) => {
                        let gpu = &mut *self.gpu;
                        let textures = &mut *self.textures;
                        let id = gpu
                            .ensure_asset(self.ctx, textures, key)
                            .map_err(|diag| diag.code.to_string())?;
                        let t = gpu.get(id).expect("uploaded asset exists");
                        Ok((id, t.width, t.height))
                    }
                    _ => {
                        let id = self
                            .gpu
                            .ensure_solid_black(self.ctx)
                            .map_err(|diag| diag.code.to_string())?;
                        Ok((id, 1, 1))
                    }
                }
            }
            TextureRef::Offscreen(id) => self.group_image(id),
            TextureRef::Snapshot(copy_id) => {
                let target = self
                    .targets
                    .snapshot(*copy_id)
                    .ok_or_else(|| "snapshot.unsupported".to_string())?;
                Ok((target.id, target.width, target.height))
            }
            TextureRef::None => Err("texture.none".to_string()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &mut self,
        out: &mut PlannedPass,
        blend: BlendMode,
        texture_id: u64,
        view: &wgpu::TextureView,
        filter: FilterKind,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        alpha: f32,
        kind: DrawKind,
    ) -> Result<(), Diag> {
        self.draw_uv(
            out,
            blend,
            texture_id,
            view,
            filter,
            (x, y),
            (width, height),
            alpha,
            kind,
            [0.0, 0.0, 1.0, 1.0],
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_uv(
        &mut self,
        out: &mut PlannedPass,
        blend: BlendMode,
        texture_id: u64,
        view: &wgpu::TextureView,
        filter: FilterKind,
        (x, y): (f64, f64),
        (width, height): (f64, f64),
        alpha: f32,
        kind: DrawKind,
        uv: [f32; 4],
    ) -> Result<(), Diag> {
        let opaque_tex = matches!(kind, DrawKind::GroupQuad);
        let ready = if matches!(kind, DrawKind::QuadPixel) {
            self.pipelines.ensure_normal_pixel_pipeline(self.ctx)?
        } else {
            self.pipelines.ensure_pipeline(self.ctx, blend, opaque_tex)?
        };
        if !ready {
            return Err(Diag::fatal(code::TARGET, yu_diag::Boundary::Platform)
                .with_detail(format!("no pipeline built for blend {}", blend.name())));
        }
        self.pipelines.ensure_bind_group(self.ctx, texture_id, view, filter)?;
        if width != 0.0 && height != 0.0 {
            let alpha = if matches!(kind, DrawKind::QuadPixel) {
                alpha.min(0.999_999) + self.dst_width as f32
            } else {
                alpha
            };
            push_quad_uv(
                self.vertices,
                self.dst_width,
                self.dst_height,
                x,
                y,
                width,
                height,
                alpha,
                uv,
            );
            out.draws.push(Draw {
                blend,
                texture_id,
                filter,
                kind,
            });
        }
        self.drawn();
        Ok(())
    }
}
