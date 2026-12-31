use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::rc::Rc;

use rustc_hash::FxHashMap;
use yu_model::value::Value;

use crate::error;
use crate::frame::TextureFilter;
use crate::frame::Viewport;
use crate::frame::WindowState;
use crate::layer::CopyId;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::layer::MovieInfo;
use crate::layer::MovieOverlay;
use crate::layer::SizeU32;
use crate::layer::SubtitleOverlay;
use crate::layer::TextureRef;
use crate::op::CopyOp;
use crate::op::CopyRegion;
use crate::op::ImageOp;
use crate::state::AssetLoader;
use crate::state::FrozenVersion;
use crate::state::GfxConfig;
use crate::state::GlyphLoader;
use crate::state::LayerTexts;
use crate::state::Node;
use crate::state::TextRasterizer;
use crate::state::cg::ImageResult;
use crate::state::node::LayerTail;
use crate::state::node::MenuEntry;
use crate::state::query::viewport_to_size;
use crate::state::text::GlyphChain;
use crate::state::text::TextPending;
use crate::state::text::TextSurface;
use crate::table::ParamTable;
use crate::text::TextLayoutFrame;
use crate::text::TextStyle;

pub struct SnapshotMeta {
    pub(super) size: Option<SizeU32>,
    pub(super) origin: (i64, i64),
    pub(super) file: Option<std::sync::Arc<[u8]>>,
    pub(super) source: Option<CopyId>,
    pub(super) region: CopyRegion,
}

pub struct GfxState {
    pub(super) text_rasterizer: std::cell::RefCell<Option<TextRasterizer>>,
    pub(super) glyph_loader: Option<GlyphLoader>,
    pub(super) asset_loader: Option<AssetLoader>,
    pub params: ParamTable,
    pub config: GfxConfig,
    pub nodes: FxHashMap<LayerId, Node>,
    pub(super) roots: rustc_hash::FxHashSet<LayerId>,
    pub(super) frame_order: std::cell::RefCell<Option<Vec<LayerId>>>,
    pub(super) tree_scratch: std::cell::RefCell<crate::state::frame::tree::FrameTreeScratch>,
    pub(super) seq: u64,
    pub(super) copy_seq: u64,
    pub(super) texture_seq: u64,
    pub frame_start_seq: u64,
    pub(super) frame: u64,
    pub style: TextStyle,
    pub(super) style_slots: [TextStyle; 8],
    pub(super) style_slot: usize,
    pub(super) vertical_text: bool,
    pub(super) text_pending: Option<TextPending>,
    pub(super) current_text: LayerId,
    pub(super) text_surface: TextSurface,
    pub(super) text_layout_cache: std::cell::RefCell<Option<(u64, TextLayoutFrame)>>,
    pub(super) text_revision_seq: u64,
    pub text_draws: BTreeMap<LayerId, LayerTexts>,
    pub(super) text_draws_rev: u64,
    pub(super) text_draws_cache: std::cell::RefCell<Option<(u64, std::sync::Arc<[crate::text::TextDraw]>)>>,
    pub(super) glyph_chains: BTreeMap<LayerId, GlyphChain>,
    pub resident_assets: crate::ResidentAssets,
    pub frozen_pixels: BTreeMap<CopyId, FrozenVersion>,
    pub copy_log: Vec<CopyOp>,
    pub image_log: Vec<ImageOp>,
    pub pending_removed: rustc_hash::FxHashSet<LayerId>,
    pub snapshot_reads: rustc_hash::FxHashMap<CopyId, smallvec::SmallVec<[(u64, u32); 2]>>,
    pub image_target_counts: rustc_hash::FxHashMap<LayerId, u32>,
    pub image_source_counts: rustc_hash::FxHashMap<LayerId, u32>,
    pub(crate) image_source2_3_counts: rustc_hash::FxHashMap<LayerId, u32>,
    pub copy_dest_counts: rustc_hash::FxHashMap<LayerId, u32>,
    pub(super) layer_tail: rustc_hash::FxHashMap<LayerId, LayerTail>,
    pub(super) chain_diag_budget: u8,
    pub(super) copy_log_dropped: u64,
    pub diags: BTreeMap<std::rc::Rc<(String, String, String)>, error::FrameDiag>,
    pub(super) last_diag_key: Option<std::rc::Rc<(String, String, String)>>,
    pub(super) script_labels: rustc_hash::FxHashMap<u32, std::rc::Rc<str>>,
    pub(super) cur_call: Option<(u32, u32)>,
    pub(super) cur_call_cmd: String,
    pub cg_names: Vec<Option<std::rc::Rc<str>>>,
    pub(super) cgact_names: Vec<Option<std::rc::Rc<str>>>,
    pub(super) cgact_slot_plan: Vec<Option<crate::state::cgact::CgActSlot>>,
    pub cgend_names: Vec<Option<std::rc::Rc<str>>>,
    pub(super) path_interner: crate::path::PathInterner,
    pub(super) menu_names: Vec<Option<std::rc::Rc<str>>>,
    pub(super) menu: BTreeMap<Vec<u8>, MenuEntry>,
    pub(super) menu_popup_requests: Vec<(Option<Vec<u8>>, i64)>,
    pub(super) tray: crate::frame::TrayState,
    pub windows: BTreeMap<u8, WindowState>,
    pub(super) asset_sizes: FxHashMap<Vec<u8>, SizeU32>,
    pub(super) movie_metas: FxHashMap<Vec<u8>, MovieInfo>,
    pub(super) ymv_info: Option<MovieInfo>,
    pub(super) movie_overlay: Option<MovieOverlay>,
    pub(super) subtitle_overlay: Option<SubtitleOverlay>,
    pub(super) font_families: Vec<Vec<u8>>,
    pub(super) font_default_name: Option<Vec<u8>>,
    pub(super) font_engine_families: Vec<Vec<u8>>,
    pub screen_snapshots: BTreeMap<CopyId, Rc<crate::frame::ScreenSnapshot>>,
    pub(super) snapshot_layers_rev: u64,
    pub(super) snapshot_layers_cache:
        std::cell::RefCell<Option<(u64, std::rc::Rc<std::collections::HashSet<LayerId>>)>>,

    pub(super) last_screen_key: std::cell::Cell<Option<u64>>,
    pub(super) screen_contract_epoch: std::cell::Cell<u64>,
    pub(super) screen_contract_cache: std::cell::RefCell<Option<(u64, u64)>>,
    pub(super) last_screen_capture: Option<(u64, Rc<crate::frame::ScreenSnapshot>)>,
    pub(super) windows_rev: u64,
    pub(super) script_windows_rev: u64,
    pub(super) window_active: bool,
    pub(super) background_exec: bool,
    pub(super) mouse_cursor_kind: i64,
    pub(super) mouse_cursor_asset: Vec<u8>,
    pub(super) mouse_cursor_hotspot: (u32, u32),
    pub(super) custom_cursor_bitmap: Option<(u32, u32, Vec<u8>, u32, u32)>,
    pub(super) custom_cursor_dirty: bool,
    pub(super) mouse_warp_req: (Option<i64>, Option<i64>),
    pub(super) windows_cache: std::cell::RefCell<Option<(u64, Vec<WindowState>)>>,
    pub(super) diags_rev: u64,
    pub(super) diags_cache: std::cell::RefCell<Option<(u64, Vec<error::FrameDiag>)>>,
    pub baked_images: std::cell::RefCell<BTreeMap<LayerId, (TextureRef, i16, u64)>>,
    pub(super) image_results: BTreeMap<LayerId, ImageResult>,
    pub(super) pending_baked: std::cell::RefCell<BTreeMap<LayerId, (TextureRef, i16, u64)>>,
    pub baked_copies: std::cell::RefCell<BTreeSet<CopyId>>,
    pub(super) pixel_last_seq: rustc_hash::FxHashMap<LayerId, u64>,
    pub(super) pixel_history_lost: rustc_hash::FxHashSet<LayerId>,
    pub(super) catch_up_cache: std::cell::RefCell<crate::state::catch_up::CatchUpCache>,
    pub(super) surface_edit_on_gpu: std::cell::Cell<bool>,
    pub(super) surfaces: std::cell::RefCell<crate::surface::SurfaceStore>,
    pub(super) catch_up_counters: crate::state::catch_up::CatchUpCounters,
    pub(super) catch_up_reported: std::cell::RefCell<crate::state::catch_up::CatchUpReported>,
    pub(super) catch_up_diags: std::cell::RefCell<std::collections::VecDeque<yu_diag::Diag>>,
    pub(super) pending_copies: std::cell::RefCell<BTreeMap<CopyId, LayerId>>,
    pub snapshot_meta: BTreeMap<CopyId, SnapshotMeta>,
    pub(super) pointer: (i64, i64),
    pub preload_pending: BTreeSet<Vec<u8>>,
    pub(super) preloaded: BTreeSet<Vec<u8>>,
}

impl GfxState {
    pub fn set_viewport(&mut self, viewport: Viewport) {
        self.invalidate_frame();
        self.config.viewport = viewport;
        if let Some(w0) = self.nodes.get_mut(&Self::w0()) {
            Rc::make_mut(&mut w0.layer).kind = LayerKind::Group {
                size: Some(viewport_to_size(viewport)),
            };
        }
    }
    pub fn set_filter(&mut self, filter: TextureFilter) {
        self.invalidate_frame();
        self.config.filter = filter;
    }
    pub(crate) fn pointer(&self) -> (i64, i64) {
        self.pointer
    }
    pub fn set_pointer(&mut self, x: i64, y: i64) {
        self.pointer = (x, y);
    }
    pub fn layer(&self, id: &LayerId) -> Option<&Layer> {
        self.nodes.get(id).map(|n| n.layer.as_ref())
    }
    pub fn set_resident_assets(&mut self, assets: crate::ResidentAssets) {
        self.resident_assets = assets;
    }
    pub fn diagnostics(&self) -> Vec<error::FrameDiag> {
        self.diags.values().cloned().collect()
    }
    pub fn copies(&self) -> &[CopyOp] {
        &self.copy_log
    }
    pub fn images(&self) -> &[ImageOp] {
        &self.image_log
    }
    pub(super) fn invalidate_frame(&self) {
        self.screen_contract_epoch
            .set(self.screen_contract_epoch.get().wrapping_add(1));
        self.pending_baked.borrow_mut().clear();
        self.pending_copies.borrow_mut().clear();
    }
    pub(super) fn script_label(&mut self, script: u32) -> std::rc::Rc<str> {
        if let Some(hit) = self.script_labels.get(&script) {
            return std::rc::Rc::clone(hit);
        }
        let label: std::rc::Rc<str> = std::rc::Rc::from(format!("s{script}").as_str());
        self.script_labels.insert(script, std::rc::Rc::clone(&label));
        label
    }
    pub(super) fn arg_slot_missing(&mut self, command: &str, slot: u8) {
        self.push_diag(
            command,
            error::unimplemented(
                error::code::ARG_MISSING,
                format!("slot {slot} is not in `{command}`'s ysc argument table"),
            ),
        );
    }
    pub(super) fn arg_type(&mut self, command: &str, name: &str, expected: &str, value: &Value) {
        self.push_diag(
            command,
            error::recoverable(
                error::code::ARG_TYPE,
                format!("argument `{name}` expects {expected}, got {}", value.type_name()),
            ),
        );
    }
}
