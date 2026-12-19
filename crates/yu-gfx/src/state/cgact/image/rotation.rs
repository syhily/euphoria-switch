use std::rc::Rc;

use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::op::ImageAction;
use crate::op::ImageOpInput;
use crate::state::GfxState;
use crate::state::cg::SurfaceEdit;

impl GfxState {
    pub(crate) fn try_fast_rotation(&mut self, input: &ImageOpInput<'_>, target: &Option<LayerId>) -> Option<()> {
        let action = &input.action;
        let set = &input.set;
        let set2 = &input.set2;
        let set_str = &input.set_str;
        let source = &input.source;
        let (sx, sy, x, x2, y, y2) = (input.sx, input.sy, input.x, input.x2, input.y, input.y2);
        if *action == ImageAction::Rotation
            && [sx, sy, x, y, x2, y2].iter().all(Option::is_none)
            && set2.is_none()
            && set_str.is_none()
            && !self.glyph_chains.contains_key(source)
            && let Some(degrees) = set.as_ref().and_then(EngineValue::as_int)
        {
            let reuse = target.as_ref() != Some(source);
            if self.update_surface(
                target.as_ref().unwrap(),
                None,
                SurfaceEdit::Rotation(source, degrees, reuse),
            ) {
                if let Some(node) = self.nodes.get_mut(target.as_ref().unwrap()) {
                    Rc::make_mut(&mut node.layer).alpha_aware = degrees % 180 != 0;
                }
                self.next_texture_seq();
                return None;
            }
        }
        Some(())
    }
}
