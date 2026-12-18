mod gfx_state;

use super::*;

pub(crate) struct OwnedArg {
    pub(super) name: Option<std::rc::Rc<str>>,
    pub(super) slot: u8,
    pub(super) value: Value,
}

pub const MAX_OP_LOG: usize = 16_384;

pub fn cg_file_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("YU_CG_FILE_TRACE").is_some())
}

pub fn glyph_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("YU_GLYPH_TRACE").is_some())
}

pub fn gfx_cmd_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("YU_GFX_CMD_TRACE").is_some())
}

pub struct Node {
    pub layer: Arc<Layer>,
    pub parent: Option<LayerId>,

    pub(super) children: rustc_hash::FxHashSet<LayerId>,

    pub(super) order: std::cell::RefCell<Option<std::rc::Rc<[LayerId]>>>,
    pub(super) composite: crate::surface::composite::PendingCache,
}

impl Node {
    #[inline]
    pub(super) fn accepts_fast_cg(&self, is_dir: bool) -> bool {
        self.layer.is_group() == is_dir
            && self.layer.param_status == LayerStatus::Executable
            && self.layer.transition.is_none()
            && !self.layer.extra.contains_key("MODE")
            && !matches!(
                self.layer.blend.confidence(),
                BlendConfidence::Unverified | BlendConfidence::Unimplemented
            )
    }

    #[inline]
    pub(super) fn set_number(&mut self, name: &std::rc::Rc<str>, value: i64) -> FastCg {
        let number = EngineValue::Int(value);
        if self.layer.extra.get(name) == Some(&number) {
            return FastCg::NoOp;
        }
        Arc::make_mut(&mut self.layer)
            .extra
            .insert(std::rc::Rc::clone(name), number);
        FastCg::Changed
    }

    pub(super) fn hidden_leaf(&self) -> bool {
        self.layer.alpha <= 0 && self.children.is_empty() && !self.layer.is_group()
    }
}

#[derive(Clone, Debug)]
pub struct FrozenVersion {
    pub owner: LayerId,
    pub surface: crate::FrozenSurface,
    pub tinted_glyph: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LayerTail {
    pub(super) last_non_meido_seq: u64,

    pub(super) last_meido: Option<(u64, Option<u32>)>,
}

pub fn decrement_layer_count(counts: &mut rustc_hash::FxHashMap<LayerId, u32>, id: &LayerId) {
    let Some(count) = counts.get_mut(id) else {
        return;
    };
    *count = count.saturating_sub(1);
    if *count == 0 {
        counts.remove(id);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuEntry {
    pub(super) name: Option<Vec<u8>>,

    pub(super) enabled: Option<i64>,

    pub(super) alpha: Option<i64>,

    pub(super) z: Option<i64>,

    pub(super) check: Option<i64>,

    pub(super) code: Option<i64>,
}
