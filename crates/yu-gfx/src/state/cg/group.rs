use std::sync::Arc;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::state::GfxState;
use crate::state::params::apply_layer_params;
impl GfxState {
    pub(super) fn apply_cg_group(
        &mut self,
        path: &LayerId,
        existing: Option<bool>,
        has_file: bool,
        params: &[(std::rc::Rc<str>, EngineValue, bool)],
        compound: &[(std::rc::Rc<str>, u8)],
    ) {
        if existing == Some(false) {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::LAYER_KIND,
                    format!(
                        "`{}` is already an image layer; cannot be used as a layer group",
                        path.display()
                    ),
                ),
            );
            return;
        }
        if has_file || params.iter().any(|(name, _, _)| &**name == "RID") {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::LAYER_KIND,
                    format!(
                        "`{}` is a layer group; FILE/RID is invalid on a group (engine error 0x18ba0)",
                        path.display()
                    ),
                ),
            );
            return;
        }
        if existing.is_none() {
            let creates_group = params.iter().any(|(name, _, _)| &**name == "Z")
                && params.iter().any(|(name, _, _)| &**name == "SX")
                && params.iter().any(|(name, _, _)| &**name == "SY");
            if !creates_group {
                return;
            }
            self.create_group(path);
        }
        let has_z = existing.is_some() && params.iter().any(|(name, _, _)| &**name == "Z");
        let (diags, prev_z, new_z, alpha_changed) = {
            let node = self.nodes.get_mut(path).expect("group just ensured");
            let prev = (node.layer.alpha > 0, node.layer.z);
            let diags = apply_layer_params(Arc::make_mut(&mut node.layer), params, compound, true, None);
            (diags, prev.1, node.layer.z, (node.layer.alpha > 0) != prev.0)
        };
        let z_reordered = has_z && self.reinsert_z_tail(path, prev_z, new_z);
        if alpha_changed || z_reordered || new_z != prev_z {
            self.invalidate_order(path);
        }
        for d in diags {
            self.push_diag("CG", d);
        }
        if params.iter().any(|(name, _, _)| matches!(&**name, "SX" | "SY")) {
            self.flush_pending_ea();
        }
        self.record_mask_op(path, params);
        return;
    }
}
