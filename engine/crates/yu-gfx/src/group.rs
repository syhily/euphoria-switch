use std::sync::Arc;

use crate::layer::Layer;

#[derive(Clone, Debug, PartialEq)]
pub struct GroupDraw {
   
    pub layer: Arc<Layer>,
   
    pub offscreen: crate::layer::LayerId,
}
