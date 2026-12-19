use std::sync::Arc;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::layer::LayerStatus;
use crate::layer::TextureRef;
use crate::op::ImageAction;
use crate::op::ImageOp;
use crate::op::OpStatus;
use crate::state::GfxState;
impl GfxState {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn cgact_transition(
        &mut self,
        from: &LayerId,
        to: Option<LayerId>,
        dst: Option<LayerId>,

        mask: Option<LayerId>,
        blend: i64,

        blend2: Option<i64>,
        x: Option<f64>,
        y: Option<f64>,

        is_t2: bool,
    ) {
        let action = if is_t2 {
            ImageAction::Other("transition2")
        } else {
            ImageAction::Other("transition")
        };
        let label = if is_t2 { "TRANSITION2" } else { "TRANSITION" };
        let dst_slot = if is_t2 { "ID4" } else { "ID3" };
        let Some(to) = to else {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::ARG_MISSING,
                    format!("{label} missing ID2 (the second source)"),
                ),
            );
            return;
        };
        let Some(dst) = dst else {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::ARG_MISSING,
                    format!("{label} missing {dst_slot} (the output layer)"),
                ),
            );
            return;
        };
        if is_t2 && mask.is_none() {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::ARG_MISSING,
                    "TRANSITION2 missing ID3 (the mask); no downgrade to TRANSITION",
                ),
            );
            return;
        }

        let sources = {
            let mut sources = vec![from, &to];
            if let Some(mask) = &mask {
                sources.push(mask);
            }
            sources
        };
        for id in &sources {
            if !self.nodes.contains_key(*id) {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("{label} source `{}` does not exist", id.display()),
                    ),
                );
                return;
            }
        }
        if !self.nodes.contains_key(&dst) {
            if !self.create_cgact_target(&dst, TextureRef::None, None) {
                return;
            }
        }
        if self.nodes.get(&dst).is_some_and(|n| n.layer.is_group()) {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::IMAGEOP_UNSUPPORTED,
                    format!("{label} output is a layer group: write-to-composite-texture semantics are not evidenced"),
                ),
            );
            return;
        }

        for id in &sources {
            let ok = self.nodes.get(*id).is_some_and(|n| {
                !n.layer.is_group()
                    && matches!(
                        n.layer.texture,
                        TextureRef::Asset(_)
                            | TextureRef::Snapshot(_)
                            | TextureRef::SolidBlack1x1
                            | TextureRef::Movie { .. }
                    )
                    && n.layer.texture_status == LayerStatus::Executable
                    && match &n.layer.texture {
                        TextureRef::Snapshot(sid) => self.snapshot_materializable(*sid, 8),
                        _ => true,
                    }
            });
            if !ok {
                let why = "gfx.imageop.copy_source.unsupported";
                if let Some(node) = self.nodes.get_mut(*id) {
                    Arc::make_mut(&mut node.layer).set_texture_status(LayerStatus::Unimplemented(why));
                }
                self.push_diag(
                    "CGACT",
                    error::unimplemented(
                        error::code::IMAGEOP_UNSUPPORTED,
                        format!("{label} source `{}` pixels cannot be resolved: {why}", id.display()),
                    ),
                );
                return;
            }
        }
        let seq = self.next_texture_seq();
        let target_base = self.image_target_base(&dst);
        let (texts, texts_signature) = if from != &dst {
            self.source_text_snapshot(from)
        } else {
            (Vec::new(), 0)
        };

        self.push_image_log(ImageOp {
            seq,
            source: from.clone(),
            source2: Some(to.clone()),
            source3: mask.clone(),
            source_texture: None,
            target_base,
            target: Some(dst.clone()),
            texts,
            texts_signature,
            action,
            set: Some(EngineValue::Int(blend.clamp(0, 256))),
            set2: blend2.map(|v| EngineValue::Int(v.clamp(0, 256))),
            set_str: None,
            sx: None,
            sy: None,
            x,
            y,
            x2: None,
            y2: None,
            region_from_fixed: false,
            alpha_aware: false,

            source_alpha: 256,
            target_alpha: 256,
            resize_base: None,
            status: OpStatus::Executable,
        });
    }
}
