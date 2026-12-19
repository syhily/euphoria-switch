use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::core::SOLID_BLACK_PX;
use crate::wgpu::passes::planner::Planner;
use crate::wgpu::passes::view_by_id;
impl Planner<'_> {
    pub(crate) fn view_of(&self, id: u64) -> Option<&wgpu::TextureView> {
        self.views.get(&id).or_else(|| view_by_id(self.gpu, self.targets, id))
    }

    pub(crate) fn transition_source(
        &mut self,
        id: Option<&LayerId>,
        fallback: &TextureRef,
    ) -> Result<(u64, u32, u32, [f32; 4], wgpu::TextureView), String> {
        if let Some(id) = id {
            if let Some(content) = self.contents.for_layer(id, fallback).cloned() {
                return Ok((
                    content.tex.id,
                    content.tex.width,
                    content.tex.height,
                    content.uv,
                    content.tex.view.clone(),
                ));
            }
            return match self.layer_image(id, Some(fallback)) {
                Ok((tex_id, width, height)) => {
                    let view = self
                        .view_of(tex_id)
                        .cloned()
                        .ok_or_else(|| "transition.source_missing".to_string())?;
                    Ok((tex_id, width, height, [0.0, 0.0, 1.0, 1.0], view))
                }
                Err(reason) => Err(reason),
            };
        }
        let (tex_id, width, height) = self.image_ref(fallback)?;
        let view = self
            .view_of(tex_id)
            .cloned()
            .ok_or_else(|| "transition.source_missing".to_string())?;
        Ok((tex_id, width, height, [0.0, 0.0, 1.0, 1.0], view))
    }

    pub(crate) fn group_image(&self, id: &LayerId) -> Result<(u64, u32, u32), String> {
        let target = self
            .targets
            .offscreen(id)
            .ok_or_else(|| "gfx.copy.source.offscreen_missing".to_string())?;
        Ok((target.id, target.width, target.height))
    }

    pub(crate) fn layer_image(
        &mut self,
        id: &LayerId,
        fallback: Option<&TextureRef>,
    ) -> Result<(u64, u32, u32), String> {
        let identity_ok = fallback.is_none_or(|base| self.contents.base_matches(id, Some(base)));
        if identity_ok {
            if let Some(content) = self.contents.get(id) {
                return Ok((content.tex.id, content.width, content.height));
            }
        }
        let layer = self.layers.get(id).copied();
        if layer.is_some_and(|layer| layer.is_group()) {
            return self.group_image(id);
        }

        let texture = match (identity_ok, layer) {
            (true, Some(layer)) => &layer.texture,
            _ => fallback.ok_or_else(|| "gfx.copy.source.gone".to_string())?,
        };
        if matches!(texture, TextureRef::None) {
            return Err("gfx.copy.source.texture_none".to_string());
        }
        let tex = crate::wgpu::plan::resolve_ref(
            self.ctx,
            self.textures,
            self.gpu,
            self.targets,
            id,
            texture,
            layer.and_then(|layer| layer.fill),
            SOLID_BLACK_PX,
            self.bases,
        )?;
        Ok((tex.id, tex.width, tex.height))
    }
}
