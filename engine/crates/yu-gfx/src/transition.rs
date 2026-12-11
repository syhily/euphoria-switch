pub use crate::layer::Transition;

use std::sync::Arc;

use crate::layer::{Layer, LayerId, TextureRef};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MaskTransform {
   
    pub reverse: bool,
   
    pub flip_h: bool,
   
    pub flip_v: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TransitionDraw {
   
    pub layer: Arc<Layer>,
   
    pub from: TextureRef,
   
   
    pub to: Option<TextureRef>,
   
   
   
   
   
   
   
    pub to_base: Option<TextureRef>,
   
    pub fade: f64,
   
    pub t: i16,
   
    pub ta: i16,
   
    pub tid: Option<LayerId>,
   
   
   
   
   
    pub from_layer: Option<LayerId>,
   
    pub to_layer: Option<LayerId>,
   
   
   
   
    pub mask_transform: MaskTransform,
}

impl TransitionDraw {
   
    pub fn complete(&self) -> bool {
        self.t >= 256
    }
}
