mod frame_group;
mod gfx_state;
mod group;
mod layer;
mod transition;

use super::*;

impl GfxState {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FastCg {
    Miss,
    NoOp,
    Changed,
}

#[derive(Default)]
pub struct ProbeCache<'a> {
    pub(super) sorted: rustc_hash::FxHashMap<Option<&'a LayerId>, std::rc::Rc<[&'a LayerId]>>,

    pub(super) visible: rustc_hash::FxHashMap<&'a LayerId, bool>,

    pub(super) mask_base: rustc_hash::FxHashMap<&'a LayerId, Option<TextureRef>>,

    pub(super) mask_transform: rustc_hash::FxHashMap<&'a LayerId, MaskTransform>,
}

pub trait TextureSampler {
    fn size(&mut self, texture: &TextureRef) -> Option<SizeU32>;

    fn sample(&mut self, texture: &TextureRef, x: i64, y: i64) -> Option<[u8; 4]>;
}
