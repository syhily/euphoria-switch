use std::sync::Arc;

use super::EngineValue;
use super::GfxState;
use super::ImageAction;
use super::LayerId;
use super::SurfaceEdit;
impl GfxState {
    pub(crate) fn try_fast_rotation(
        &mut self,
        action: &ImageAction,
        set: &Option<EngineValue>,
        set2: &Option<EngineValue>,
        set_str: &Option<Vec<u8>>,
        source: &LayerId,
        sx: Option<f64>,
        sy: Option<f64>,
        target: &Option<LayerId>,
        x: Option<f64>,
        x2: Option<f64>,
        y: Option<f64>,
        y2: Option<f64>,
    ) -> Option<()> {
        if *action == ImageAction::Rotation
            && [sx, sy, x, y, x2, y2].iter().all(Option::is_none)
            && set2.is_none()
            && set_str.is_none()
            && !self.glyph_chains.contains_key(source)
        {
            if let Some(degrees) = set.as_ref().and_then(EngineValue::as_int) {
                let reuse = target.as_ref() != Some(source);
                if self.update_surface(
                    target.as_ref().unwrap(),
                    None,
                    SurfaceEdit::Rotation(source, degrees, reuse),
                ) {
                    if let Some(node) = self.nodes.get_mut(target.as_ref().unwrap()) {
                        Arc::make_mut(&mut node.layer).alpha_aware = degrees % 180 != 0;
                    }
                    self.next_texture_seq();
                    return None;
                }
            }
        }
        Some(())
    }
}
