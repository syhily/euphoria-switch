use crate::layer::LayerId;
use crate::op::Op;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clear {
    pub rgba: [u8; 4],
    pub source: ClearSource,
}

impl Clear {
    pub const fn default_black() -> Self {
        Self {
            rgba: [0, 0, 0, 255],
            source: ClearSource::EngineDefaultBlack,
        }
    }

    pub const fn explicit(rgba: [u8; 4]) -> Self {
        Self {
            rgba,
            source: ClearSource::Explicit,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearSource {
    EngineDefaultBlack,

    Explicit,
}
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
