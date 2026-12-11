use crate::frame::Clear;
use crate::layer::LayerId;
use crate::op::Op;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PassTarget {
   
    Screen,
   
    Offscreen(LayerId),
   
    Texture(LayerId),
}

impl PassTarget {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Offscreen(_) => "offscreen",
            Self::Texture(_) => "texture",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pass {
    pub target: PassTarget,
    pub ops: Vec<Op>,
   
    pub clear: Option<Clear>,
}

impl Pass {
    pub fn new(target: PassTarget) -> Self {
        Self {
            target,
            ops: Vec::new(),
            clear: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}
