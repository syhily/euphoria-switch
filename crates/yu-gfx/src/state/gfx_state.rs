use super::*;

pub struct GfxState {
    pub(super) text_rasterizer: Option<TextRasterizer>,
    pub(super) glyph_loader: Option<GlyphLoader>,
    pub(super) asset_loader: Option<AssetLoader>,
    pub params: ParamTable,
    pub config: GfxConfig,

    pub(super) text_codec: Codec,

    pub nodes: FxHashMap<LayerId, Node>,
    pub(super) roots: rustc_hash::FxHashSet<LayerId>,
    pub(super) frame_order: std::cell::RefCell<Option<Vec<LayerId>>>,
    pub(super) seq: u64,
    pub(super) copy_seq: u64,

    pub(super) texture_seq: u64,

    pub frame_start_seq: u64,
    pub(super) frame: u64,

    pub style: TextStyle,

    pub(super) style_slots: [TextStyle; 8],

    pub(super) style_slot: usize,

    pub(super) text_pending: Option<TextPending>,

    pub(super) current_text: LayerId,

    pub(super) text_surface: TextSurface,

    pub(super) text_layout_cache: std::cell::RefCell<Option<(u64, TextLayoutFrame)>>,

    pub(super) text_revision_seq: u64,

    pub text_draws: BTreeMap<LayerId, LayerTexts>,

    pub(super) text_draws_rev: u64,

    pub(super) text_draws_cache:
        std::cell::RefCell<Option<(u64, std::sync::Arc<[crate::text::TextDraw]>)>>,

    pub(super) glyph_chains: BTreeMap<LayerId, GlyphChain>,
    pub resident_assets: crate::ResidentAssets,
    pub frozen_pixels: BTreeMap<CopyId, FrozenVersion>,
    pub copy_log: Vec<CopyOp>,
    pub image_log: Vec<ImageOp>,

    pub pending_removed: rustc_hash::FxHashSet<LayerId>,

    pub snapshot_reads: rustc_hash::FxHashMap<CopyId, smallvec::SmallVec<[(u64, u32); 2]>>,
    pub image_target_counts: rustc_hash::FxHashMap<LayerId, u32>,
    pub image_source_counts: rustc_hash::FxHashMap<LayerId, u32>,
    pub copy_dest_counts: rustc_hash::FxHashMap<LayerId, u32>,

    pub(super) layer_tail: rustc_hash::FxHashMap<LayerId, LayerTail>,

    pub(super) chain_diag_budget: u8,

    pub(super) copy_log_dropped: u64,
    pub(super) image_log_dropped: u64,

    pub diags: BTreeMap<std::rc::Rc<(String, String, String)>, error::FrameDiag>,

    pub(super) last_diag_key: Option<std::rc::Rc<(String, String, String)>>,

    pub(super) script_labels: rustc_hash::FxHashMap<u32, std::rc::Rc<str>>,

    pub(super) cur_call: Option<(u32, u32)>,

    pub(super) cur_call_cmd: String,

    pub cg_names: Vec<Option<std::rc::Rc<str>>>,

    pub(super) cgact_names: Vec<Option<std::rc::Rc<str>>>,
    pub cgend_names: Vec<Option<std::rc::Rc<str>>>,

    pub(super) path_interner: crate::path::PathInterner,

    pub(super) menu_names: Vec<Option<std::rc::Rc<str>>>,

    pub(super) idno_alias: bool,

    pub(super) menu: BTreeMap<Vec<u8>, MenuEntry>,

    pub windows: BTreeMap<u8, WindowState>,

    pub(super) asset_sizes: FxHashMap<Vec<u8>, SizeU32>,

    pub(super) movie_metas: FxHashMap<Vec<u8>, MovieInfo>,

    pub(super) movie_overlay: Option<MovieOverlay>,

    pub(super) subtitle_overlay: Option<SubtitleOverlay>,

    pub(super) font_families: Vec<Vec<u8>>,

    pub(super) font_default_name: Option<Vec<u8>>,

    pub(super) font_engine_families: Vec<Vec<u8>>,

    pub screen_snapshots: BTreeMap<CopyId, std::sync::Arc<crate::frame::ScreenSnapshot>>,

    pub(super) snapshot_layers_rev: u64,

    pub(super) snapshot_layers_cache:
        std::cell::RefCell<Option<(u64, std::rc::Rc<std::collections::HashSet<LayerId>>)>>,

    #[cfg(feature = "capture-probe")]
    pub(super) screen_probe: std::cell::RefCell<Option<(LayerId, Option<crate::FrozenSurface>)>>,
    pub(super) screen_snapshot_requests: u64,
    pub(super) last_screen_key: std::cell::Cell<Option<u64>>,
    pub(super) screen_contract_epoch: std::cell::Cell<u64>,
    pub(super) screen_contract_cache: std::cell::RefCell<Option<(u64, u64)>>,
    pub(super) screen_contract_key_builds: std::cell::Cell<u64>,
    pub(super) screen_contract_key_cache_hits: std::cell::Cell<u64>,

    pub(super) last_screen_capture: Option<(u64, std::sync::Arc<crate::frame::ScreenSnapshot>)>,

    pub(super) windows_rev: u64,
    pub(super) windows_cache: std::cell::RefCell<Option<(u64, Vec<WindowState>)>>,

    pub(super) diags_rev: u64,
    pub(super) diags_cache: std::cell::RefCell<Option<(u64, Vec<error::FrameDiag>)>>,

    pub baked_images: std::cell::RefCell<BTreeMap<LayerId, (TextureRef, i16, u64)>>,

    pub(super) image_results: BTreeMap<LayerId, ImageResult>,

    pub(super) pending_baked: std::cell::RefCell<BTreeMap<LayerId, (TextureRef, i16, u64)>>,

    pub baked_copies: std::cell::RefCell<BTreeSet<CopyId>>,

    pub(super) pending_copies: std::cell::RefCell<BTreeMap<CopyId, LayerId>>,

    pub(super) snapshot_sizes: BTreeMap<CopyId, SizeU32>,

    pub(super) snapshot_origins: BTreeMap<CopyId, (i64, i64)>,

    pub(super) snapshot_files: BTreeMap<CopyId, Vec<u8>>,

    pub(super) snapshot_sources: BTreeMap<CopyId, CopyId>,

    pub snapshot_regions: BTreeMap<CopyId, CopyRegion>,

    pub(super) pointer: (i64, i64),

    pub preload_pending: BTreeSet<Vec<u8>>,

    pub(super) preloaded: BTreeSet<Vec<u8>>,
}

impl GfxState {
    pub fn from_tables(tables: &TableSet, mut config: GfxConfig) -> Result<Self, Diag> {
        let params = ParamTable::from_tables(tables);
        params.validate()?;

        let order = if tables.boot.yscm.version == 500 {
            probe_order_from_codes_v500(&tables.boot.config.image_ext_order)
        } else {
            probe_order_from_codes(&tables.boot.config.image_ext_order)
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
        let cfg = &tables.boot.config;
        if cfg.width != 0 && cfg.height != 0 {
            config.viewport = Viewport::new(cfg.width, cfg.height);
        }
        if config.window_title.is_empty() && !cfg.title.is_empty() {
            config.window_title = cfg.title.clone();
        }
        Ok(Self::new(params, config))
    }
    pub fn new(params: ParamTable, config: GfxConfig) -> Self {
        let mut windows = BTreeMap::new();
        let mut main_win = WindowState::new(0, Some(config.main_layer_set.clone()));
        main_win.caption = config.window_title.clone();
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
            names.iter().flatten().any(|n| &**n == "NO")
                && !names.iter().flatten().any(|n| &**n == "IDNO")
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
    pub fn config(&self) -> &GfxConfig {
        &self.config
    }
    pub fn set_viewport(&mut self, viewport: Viewport) {
        self.invalidate_frame();
        self.config.viewport = viewport;
        if let Some(w0) = self.nodes.get_mut(&Self::w0()) {
            Arc::make_mut(&mut w0.layer).kind = LayerKind::Group {
                size: Some(viewport_to_size(viewport)),
            };
        }
    }
    pub fn set_filter(&mut self, filter: TextureFilter) {
        self.invalidate_frame();
        self.config.filter = filter;
    }
    pub fn set_dx_mode(&mut self, dx_mode: u32) {
        self.invalidate_frame();
        self.config.dx_mode = dx_mode;
    }
    pub fn pointer(&self) -> (i64, i64) {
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
    pub fn dropped_ops(&self) -> (u64, u64) {
        (self.copy_log_dropped, self.image_log_dropped)
    }
    pub fn copies(&self) -> &[CopyOp] {
        &self.copy_log
    }
    pub fn images(&self) -> &[ImageOp] {
        &self.image_log
    }
    pub(super) fn payload_codec(&self, _bytes: &[u8]) -> Codec {
        self.text_codec
    }
    pub fn consume_events(&mut self, events: &[VmEvent]) {
        for ev in events {
            self.on_event(ev);
        }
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
        self.script_labels
            .insert(script, std::rc::Rc::clone(&label));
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
                format!(
                    "argument `{name}` expects {expected}, got {}",
                    value.type_name()
                ),
            ),
        );
    }
}
