use std::collections::BTreeMap;
use std::collections::BTreeSet;

use rustc_hash::FxHashMap;
use yu_diag::Diag;
use yu_model::tables::BootTables;

use crate::error;
use crate::frame::Viewport;
use crate::frame::WindowState;
use crate::frame::probe_order_from_codes;
use crate::layer::LayerId;
use crate::state::GfxConfig;
use crate::state::GfxState;
use crate::state::assets_state::Assets;
use crate::state::catch_up_state::CatchUpState;
use crate::state::chrome::Chrome;
use crate::state::diagnostics::Diagnostics;
use crate::state::layer_tree::LayerTree;
use crate::state::pointer_state::PointerState;
use crate::state::script_meta::ScriptMeta;
use crate::state::surface_registry::SurfaceRegistry;
use crate::state::text::TextSurface;
use crate::state::text_runtime::TextRuntime;
use crate::state::windows_state::WindowsState;
use crate::table::ParamTable;
use crate::text::TextStyle;

impl GfxState {
    pub fn from_tables(boot: &BootTables, mut config: GfxConfig) -> Result<Self, Diag> {
        let params = ParamTable::from_tables(boot);
        params.validate()?;

        let order = probe_order_from_codes(&boot.config.image_ext_order);

        if !order.is_empty() {
            config.image_probe_order = order;
        }
        if config.image_probe_order.is_empty() {
            return Err(error::fatal(
                error::code::CONFIG_PROBE_ORDER_MISSING,
                "the project's yscfg image_ext_order is empty and the host did not inject a probe order; refusing to start per A5 (no built-in fallback table)",
            )
            .at_table("yscfg"));
        }
        let cfg = &boot.config;
        if cfg.width != 0 && cfg.height != 0 {
            config.viewport = Viewport::new(cfg.width, cfg.height);
        }
        if config.window_title.is_empty() && !cfg.title.is_empty() {
            config.window_title.clone_from(&cfg.title);
        }
        Ok(Self::new(params, config))
    }
    pub fn new(params: ParamTable, config: GfxConfig) -> Self {
        let mut windows = BTreeMap::new();
        let mut main_win = WindowState::new(0, Some(config.main_layer_set.clone()));
        main_win.caption.clone_from(&config.window_title);
        windows.insert(0, main_win);

        let names_of = |cmd: &str| params.names_for(cmd).map_or_default(<[_]>::to_vec);
        let cg_names = names_of("CG");
        let cgact_names = names_of("CGACT");
        let cgact_slot_plan = cgact_names
            .iter()
            .map(|name| name.as_deref().map(crate::state::cgact::classify_cgact_slot))
            .collect();
        let cgend_names = names_of("CGEND");
        let menu_names = match params.names_for("MENU") {
            Some(names) => names.to_vec(),
            None => Vec::new(),
        };
        let mut s = Self {
            catch_up: CatchUpState {
                catch_up_cache: std::cell::RefCell::new(Default::default()),
                catch_up_counters: Default::default(),
                catch_up_reported: std::cell::RefCell::new(Default::default()),
                catch_up_diags: std::cell::RefCell::new(std::collections::VecDeque::new()),
                image_results: BTreeMap::new(),
            },
            diag: Diagnostics {
                diags: BTreeMap::new(),
                last_diag_key: None,
                diags_rev: 0,
                diags_cache: std::cell::RefCell::new(None),
            },
            surfaces: SurfaceRegistry {
                surfaces: std::cell::RefCell::new(Default::default()),
                frozen_pixels: BTreeMap::new(),
                gpu_snapshot_budget: crate::state::snapshots::DEFAULT_SNAPSHOT_BUDGET_BYTES,
                cpu_pixel_cap: crate::state::snapshots::CPU_PIXEL_BUDGET_CAP_BYTES,
                cpu_pinned_budget: None,
                hot_window: Default::default(),
                cpu_warm_ticks: crate::surface::composite::DEFAULT_PIXEL_WARM_TICKS,
                cpu_pixel_evictions: 0,
                copy_seq: 0,
                surface_edit_on_gpu: std::cell::Cell::new(false),
                deferred_ops: Vec::new(),
            },
            tree: LayerTree {
                nodes: FxHashMap::default(),
                roots: Default::default(),
                frame_order: Default::default(),
                tree_scratch: Default::default(),
                seq: 0,
                path_interner: Default::default(),
                recently_removed: rustc_hash::FxHashSet::default(),
                texture_seq: 0,
                frame_start_seq: 0,
            },
            assets: Assets {
                resident_assets: Default::default(),
                asset_sizes: FxHashMap::default(),
                movie_metas: FxHashMap::default(),
                ymv_info: None,
                movie_overlay: None,
                subtitle_overlay: None,
                asset_loader: None,
                alpha_prober: None,
                movie_loader: None,
                preload_pending: BTreeSet::new(),
                preloaded: BTreeSet::new(),
            },
            script: ScriptMeta {
                params,
                cg_names,
                cgact_names,
                cgact_slot_plan,
                cgend_names,
                menu_names,
                script_labels: rustc_hash::FxHashMap::default(),
                cur_call: None,
                cur_call_cmd: String::new(),
            },
            text: TextRuntime {
                style: TextStyle::default(),
                style_slots: std::array::from_fn(|_| TextStyle::default()),
                style_slot: 0,
                vertical_text: false,
                text_pending: None,
                current_text: LayerId::new(Vec::new()),
                text_surface: TextSurface::default(),
                text_layout_cache: std::cell::RefCell::new(None),
                text_revision_seq: 0,
                text_draws: BTreeMap::new(),
                text_draws_rev: 0,
                text_draws_cache: std::cell::RefCell::new(None),
                glyph_chains: BTreeMap::new(),
                chain_diag_budget: 8,
                text_rasterizer: std::cell::RefCell::new(None),
                glyph_loader: None,
                font_families: Vec::new(),
                font_default_name: None,
                font_engine_families: Vec::new(),
            },
            chrome: Chrome {
                menu: BTreeMap::new(),
                menu_popup_requests: Vec::new(),
                tray: crate::frame::TrayState::default(),
            },
            pointer_state: PointerState {
                mouse_cursor_kind: 0,
                mouse_cursor_asset: Vec::new(),
                mouse_cursor_hotspot: (0, 0),
                custom_cursor_bitmap: None,
                custom_cursor_dirty: false,
                mouse_warp_req: (None, None),
                pointer: (0, 0),
            },
            windows_state: WindowsState {
                windows,
                windows_rev: 0,
                script_windows_rev: 0,
                window_active: true,
                background_exec: true,
                windows_cache: std::cell::RefCell::new(None),
                screen_contract_epoch: std::cell::Cell::new(0),
            },
            config,
            frame: 0,
        };
        s.ensure_w0();
        s
    }
}
