use std::sync::Arc;

use super::EngineValue;
use super::GfxState;
use super::ImageAction;
use super::ImageOp;
use super::LayerId;
use super::OpStatus;
use super::SizeU32;
use super::TextureRef;
use super::error;
impl GfxState {
    pub(crate) fn record_cgact_image_log(
        &mut self,
        seq: u64,
        source: &LayerId,
        target: &Option<LayerId>,
        source_texture: Option<TextureRef>,
        target_base: Option<crate::op::ImageTargetBase>,
        action: ImageAction,
        set: Option<EngineValue>,
        set2: Option<EngineValue>,
        set_str: Option<Vec<u8>>,
        sx: Option<f64>,
        sy: Option<f64>,
        x: Option<f64>,
        y: Option<f64>,
        x2: Option<f64>,
        y2: Option<f64>,
        region_from_fixed: bool,
        alpha_aware: bool,
        source_layer_alpha: i16,
        target_layer_alpha: i16,
        resize_base: Option<(u32, u32)>,
        status: OpStatus,
        flag_effect: Option<bool>,
        scaled_size: Option<SizeU32>,
        scale_source_alpha: bool,
        explicit_target: bool,
        executable: bool,
        image_action: &ImageAction,
    ) {
        let (texts, texts_signature) =
            if executable && explicit_target && target.as_ref() != Some(source) && image_action.reads_source_pixels() {
                self.source_text_snapshot(source)
            } else {
                (Vec::new(), 0)
            };
        self.push_image_log(ImageOp {
            seq,
            source: source.clone(),
            source2: None,
            source3: None,
            source_texture,
            target_base,
            target: target.clone(),
            texts,
            texts_signature,
            action,
            set,
            set2,
            set_str,
            sx,
            sy,
            x,
            y,
            x2,
            y2,
            region_from_fixed,
            alpha_aware,
            source_alpha: source_layer_alpha,
            target_alpha: target_layer_alpha,
            resize_base,
            status,
        });
        if image_action.is_meido() {
            let t = target.as_ref().unwrap_or(&source);
            if let Some(chain) = self.glyph_chains.get_mut(t) {
                chain.meido_seq = Some(seq);
            }
        }
        if let Some(value) = flag_effect {
            if let Some(node) = self.nodes.get_mut(source) {
                Arc::make_mut(&mut node.layer).alpha_aware = value;
            }
        }
        if let (Some(t), Some(size)) = (target.as_ref(), scaled_size) {
            if image_action.is_scale() {
                if let Some(node) = self.nodes.get_mut(t) {
                    Arc::make_mut(&mut node.layer).alpha_aware = scale_source_alpha;
                }
            }
            self.set_scaled_size(t, size);
        }
    }

    pub(crate) fn finish_cgact_image(
        &mut self,
        name: &str,
        executable: bool,
        color_only: bool,
        keeps_text_on_composite: bool,
        target: Option<LayerId>,
        status: OpStatus,
    ) {
        if !executable {
            let reason = match status {
                OpStatus::Unimplemented(reason) => reason,
                OpStatus::Executable => unreachable!(),
            };

            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::IMAGEOP_UNSUPPORTED,
                    format!(
                        "image op `{name}` not executed: {reason}; only the raw arguments are recorded,\
                                 keeping the layer's existing base image/processed result for drawing"
                    ),
                ),
            );
        } else {
            if color_only {
                return;
            }

            if keeps_text_on_composite {
                return;
            }
            if let Some(t) = target {
                self.clear_layer_texts(&t);
            }
        }
    }
}
