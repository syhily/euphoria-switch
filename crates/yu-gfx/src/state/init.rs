use std::collections::BTreeMap;
use std::collections::BTreeSet;

use rustc_hash::FxHashMap;
use yu_diag::Diag;
use yu_model::tables::BootTables;

use crate::error;
use crate::frame::Viewport;
use crate::frame::WindowState;
use crate::frame::probe_order_from_codes;
use crate::frame::probe_order_from_codes_v500;
use crate::layer::LayerId;
use crate::state::GfxConfig;
use crate::state::GfxState;
use crate::state::dispatch::alias_legacy_layer_names;
use crate::state::text::TextSurface;
use crate::table::ParamTable;
use crate::text::TextStyle;

impl GfxState {
    pub fn from_tables(boot: &BootTables, mut config: GfxConfig) -> Result<Self, Diag> {
        let params = ParamTable::from_tables(boot);
        params.validate()?;

        let order = if boot.yscm.version == 500 {
            probe_order_from_codes_v500(&boot.config.image_ext_order)
        } else {
            probe_order_from_codes(&boot.config.image_ext_order)
        };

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

        let cg_names = alias_legacy_layer_names(match params.names_for("CG") {
            Some(names) => names.to_vec(),
            None => Vec::new(),
        });
        let cgact_names = alias_legacy_layer_names(match params.names_for("CGACT") {
            Some(names) => names.to_vec(),
            None => Vec::new(),
        });
        let cgend_names = alias_legacy_layer_names(match params.names_for("CGEND") {
            Some(names) => names.to_vec(),
            None => Vec::new(),
        });
        let menu_names = match params.names_for("MENU") {
            Some(names) => names.to_vec(),
            None => Vec::new(),
        };
        let idno_alias = params.names_for("CGINFO").is_some_and(|names| {
            names.iter().flatten().any(|n| &**n == "NO") && !names.iter().flatten().any(|n| &**n == "IDNO")
        });
        let text_codec = config.display.default;
        let mut s = Self {
            text_rasterizer: None,
            glyph_loader: None,
            asset_loader: None,
            params,
            config,
            text_codec,
            nodes: FxHashMap::default(),
            roots: Default::default(),
            frame_order: Default::default(),
            seq: 0,
            copy_seq: 0,
            texture_seq: 0,
            frame_start_seq: 0,
            frame: 0,
            style: TextStyle::default(),
            style_slots: std::array::from_fn(|_| TextStyle::default()),
            style_slot: 0,
            text_pending: None,
            current_text: LayerId::new(Vec::new()),
            text_surface: TextSurface::default(),
            text_layout_cache: std::cell::RefCell::new(None),
            text_revision_seq: 0,
            text_draws: BTreeMap::new(),
            text_draws_rev: 0,
            text_draws_cache: std::cell::RefCell::new(None),
            pending_removed: rustc_hash::FxHashSet::default(),
            glyph_chains: BTreeMap::new(),
            resident_assets: Default::default(),
            frozen_pixels: BTreeMap::new(),
            copy_log: Vec::new(),
            image_log: Vec::new(),
            snapshot_reads: rustc_hash::FxHashMap::default(),
            image_target_counts: rustc_hash::FxHashMap::default(),
            image_source_counts: Default::default(),
            copy_dest_counts: rustc_hash::FxHashMap::default(),
            layer_tail: rustc_hash::FxHashMap::default(),
            chain_diag_budget: 8,
            copy_log_dropped: 0,
            image_log_dropped: 0,
            diags: BTreeMap::new(),
            last_diag_key: None,
            script_labels: rustc_hash::FxHashMap::default(),
            cur_call: None,
            cur_call_cmd: String::new(),
            cg_names,
            cgact_names,
            cgend_names,
            path_interner: Default::default(),
            menu_names,
            idno_alias,
            menu: BTreeMap::new(),
            windows,
            asset_sizes: FxHashMap::default(),
            movie_metas: FxHashMap::default(),
            movie_overlay: None,
            subtitle_overlay: None,
            font_families: Vec::new(),
            font_default_name: None,
            font_engine_families: Vec::new(),
            screen_snapshots: BTreeMap::new(),
            snapshot_layers_rev: 0,
            snapshot_layers_cache: std::cell::RefCell::new(None),
            #[cfg(feature = "capture-probe")]
            screen_probe: Default::default(),
            screen_snapshot_requests: 0,
            last_screen_key: std::cell::Cell::new(None),
            screen_contract_epoch: std::cell::Cell::new(0),
            screen_contract_cache: std::cell::RefCell::new(None),
            screen_contract_key_builds: std::cell::Cell::new(0),
            screen_contract_key_cache_hits: std::cell::Cell::new(0),
            last_screen_capture: None,
            windows_rev: 0,
            windows_cache: std::cell::RefCell::new(None),
            diags_rev: 0,
            diags_cache: std::cell::RefCell::new(None),
            baked_images: std::cell::RefCell::new(BTreeMap::new()),
            image_results: BTreeMap::new(),
            pending_baked: std::cell::RefCell::new(BTreeMap::new()),
            baked_copies: std::cell::RefCell::new(BTreeSet::new()),
            pending_copies: std::cell::RefCell::new(BTreeMap::new()),
            snapshot_sizes: BTreeMap::new(),
            snapshot_origins: BTreeMap::new(),
            snapshot_files: BTreeMap::new(),
            snapshot_sources: BTreeMap::new(),
            snapshot_regions: BTreeMap::new(),
            preload_pending: BTreeSet::new(),
            preloaded: BTreeSet::new(),
            pointer: (0, 0),
        };
        s.ensure_w0();
        s
    }
}
