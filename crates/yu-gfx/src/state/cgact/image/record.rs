use std::rc::Rc;

use crate::error;
use crate::layer::LayerId;
use crate::op::ImageOp;
use crate::op::ImageOpLogMeta;
use crate::op::OpStatus;
use crate::state::GfxState;

impl GfxState {
    pub(crate) fn record_cgact_image_log(&mut self, op: &ImageOp, meta: &ImageOpLogMeta) {
        let seq = op.seq;
        let source = &op.source;
        let target = &op.target;
        let action = &op.action;
        let set = &op.set;
        let set2 = &op.set2;
        let set_str = &op.set_str;
        let (sx, sy, x, y, x2, y2, region_from_fixed) = (op.sx, op.sy, op.x, op.y, op.x2, op.y2, op.region_from_fixed);
        let (alpha_aware, source_layer_alpha, target_layer_alpha, resize_base, status) = (
            op.alpha_aware,
            op.source_alpha,
            op.target_alpha,
            op.resize_base,
            op.status,
        );
        let ImageOpLogMeta {
            explicit_target,
            executable,
            flag_effect,
            scaled_size,
            scale_source_alpha,
        } = *meta;
        let (source_texture, target_base) = (op.source_texture.clone(), op.target_base.clone());
        let image_action = action;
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
            action: action.clone(),
            set: set.clone(),
            set2: set2.clone(),
            set_str: set_str.clone(),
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
            let t = target.as_ref().unwrap_or(source);
            if let Some(chain) = self.glyph_chains.get_mut(t) {
                chain.meido_seq = Some(seq);
            }
        }
        if executable {
            let flag = flag_effect.or_else(|| {
                let copies_source_filter_flag = matches!(
                    image_action,
                    crate::op::ImageAction::Horizontal
                        | crate::op::ImageAction::Vertical
                        | crate::op::ImageAction::Reverse
                        | crate::op::ImageAction::Trim
                ) || (image_action.is_in_place_filter()
                    && !matches!(image_action, crate::op::ImageAction::Rotation));
                (explicit_target && target.as_ref() != Some(source) && copies_source_filter_flag).then_some(alpha_aware)
            });
            if let Some(value) = flag
                && let Some(node) = self.nodes.get_mut(target.as_ref().unwrap_or(source))
            {
                Rc::make_mut(&mut node.layer).alpha_aware = value;
            }
        }
        if let (Some(t), Some(size)) = (target.as_ref(), scaled_size) {
            if let Some(scale_alpha) = scale_source_alpha.filter(|_| image_action.is_scale())
                && let Some(node) = self.nodes.get_mut(t)
            {
                Rc::make_mut(&mut node.layer).alpha_aware = scale_alpha;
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
