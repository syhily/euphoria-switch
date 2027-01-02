use yu_diag::Diag;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;
use yu_gfx::error::code;

use crate::core::SOLID_BLACK_PX;
use crate::core::report::code_diag;
use crate::wgpu::frame::ResolveRefRequest;
use crate::wgpu::frame::passes::planner::Planner;
use crate::wgpu::frame::passes::view_by_id;

impl Planner<'_> {
    pub(crate) fn view_of(&self, id: u64) -> Option<&wgpu::TextureView> {
        self.views.get(&id).or_else(|| view_by_id(self.gpu, self.targets, id))
    }

    pub(crate) fn transition_source(
        &mut self,
        id: Option<&LayerId>,
        fallback: &TextureRef,
    ) -> Result<(u64, u32, u32, [f32; 4], wgpu::TextureView), Diag> {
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
                        .ok_or_else(|| code_diag("transition.source_missing"))?;
                    Ok((tex_id, width, height, [0.0, 0.0, 1.0, 1.0], view))
                }
                Err(reason) => Err(reason),
            };
        }
        let (tex_id, width, height) = self.image_ref(fallback)?;
        let view = self
            .view_of(tex_id)
            .cloned()
            .ok_or_else(|| code_diag("transition.source_missing"))?;
        Ok((tex_id, width, height, [0.0, 0.0, 1.0, 1.0], view))
    }

    pub(crate) fn group_image(&self, id: &LayerId) -> Result<(u64, u32, u32), Diag> {
        let target = self
            .targets
            .offscreen(id)
            .ok_or_else(|| code_diag("gfx.copy.source.offscreen_missing"))?;
        Ok((target.id, target.width, target.height))
    }

    pub(crate) fn layer_image(&mut self, id: &LayerId, fallback: Option<&TextureRef>) -> Result<(u64, u32, u32), Diag> {
        let identity_ok = fallback.is_none_or(|base| self.contents.base_matches(id, Some(base)));
        if identity_ok && let Some(content) = self.contents.get(id) {
            return Ok((content.tex.id, content.width, content.height));
        }
        let layer = self.layers.get(id).copied();
        if layer.is_some_and(|layer| layer.is_group()) {
            return self.group_image(id);
        }

        let texture = match (identity_ok, layer) {
            (true, Some(layer)) => &layer.texture,
            _ => fallback.ok_or_else(|| code_diag(code::COPY_SOURCE_GONE))?,
        };
        if matches!(texture, TextureRef::None) {
            return Err(code_diag("gfx.copy.source.texture_none"));
        }
        let tex = crate::wgpu::frame::resolve_ref(
            self.ctx,
            yu_gfx::HoldKind::Transient,
            self.textures,
            self.gpu,
            self.targets,
            ResolveRefRequest {
                id,
                texture,
                fill: layer.and_then(|layer| layer.fill),
                blank: SOLID_BLACK_PX,
            },
            self.bases,
        )?;
        Ok((tex.id, tex.width, tex.height))
    }
}
