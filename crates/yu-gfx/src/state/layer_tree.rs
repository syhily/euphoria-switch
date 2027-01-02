use rustc_hash::FxHashMap;

use crate::layer::LayerId;
use crate::state::Node;

pub struct LayerTree {
    pub nodes: FxHashMap<LayerId, Node>,

    pub(super) roots: rustc_hash::FxHashSet<LayerId>,

    pub(super) frame_order: std::cell::RefCell<Option<Vec<LayerId>>>,

    pub(super) tree_scratch: std::cell::RefCell<crate::state::frame::tree::FrameTreeScratch>,

    pub(super) seq: u64,

    pub(super) texture_seq: u64,

    pub frame_start_seq: u64,

    pub(super) path_interner: crate::path::PathInterner,

    pub(super) recently_removed: rustc_hash::FxHashSet<LayerId>,
}
