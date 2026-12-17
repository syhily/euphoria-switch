use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rustc_hash::FxHashMap;

use yu_format::text::DisplayConfig;
use yu_format::Codec;
use yu_log::Diag;
use yu_rt::event::{ArgValue, Domain, VmEvent};
use yu_rt::tables::TableSet;
use yu_rt::value::Value;

use crate::frame::{
    probe_order_from_codes, probe_order_from_codes_v500, Clear, ColorSpace, CompositorFrame,
    TextureFilter, Viewport, WindowState,
};
use crate::layer::{
    BlendConfidence, BlendMode, CopyId, EngineValue, ImageFormat, Layer, LayerId, LayerKind,
    LayerStatus, MovieInfo, MovieOverlay, MovieState, SizeU32, SubtitleOverlay, TextureRef,
    Transition,
};
use crate::op::{
    CopyKind, CopyOp, CopyRegion, CopySource, CopyTiming, ImageAction, ImageOp, ImageTargetBase,
    Op, OpStatus,
};
use crate::pass::{Pass, PassTarget};
use crate::table::ParamTable;
use crate::text::{
    TextDraw, TextDrawKey, TextFlagsSource, TextGlyph, TextGlyphStyle, TextLayoutFrame, TextRun,
    TextStyle, MAX_TEXT_DRAWS_PER_LAYER,
};
use crate::transition::{MaskTransform, TransitionDraw};
use crate::{error, path};

struct OwnedArg {
    name: Option<std::rc::Rc<str>>,
    slot: u8,
    value: Value,
}

#[derive(Clone, Debug)]
pub struct GfxConfig {
    pub viewport: Viewport,
    pub clear: Clear,
    pub filter: TextureFilter,

    pub image_probe_order: Vec<ImageFormat>,

    pub dx_mode: u32,

    pub main_layer_set: LayerId,

    pub display: DisplayConfig,

    pub cg_timing: bool,

    pub button_number_info: bool,

    pub scale_profile: crate::ScaleProfile,

    pub compact_image_log: bool,

    pub window_title: Vec<u8>,
}

impl GfxConfig {
    pub fn new(viewport: Viewport) -> Self {
        Self {
            viewport,
            clear: Clear::default_black(),
            filter: TextureFilter::unknown(),

            image_probe_order: Vec::new(),
            dx_mode: 0,
            main_layer_set: LayerId::new(b":/W0".to_vec()),
            display: DisplayConfig::default(),
            cg_timing: false,
            button_number_info: false,
            scale_profile: crate::ScaleProfile::default(),
            compact_image_log: false,
            window_title: Vec::new(),
        }
    }

    pub fn with_display(mut self, display: DisplayConfig) -> Self {
        self.display = display;
        self
    }

    pub fn with_image_probe_order(mut self, order: Vec<ImageFormat>) -> Self {
        self.image_probe_order = order;
        self
    }

    pub fn with_button_number_info(mut self, enabled: bool) -> Self {
        self.button_number_info = enabled;
        self
    }

    pub fn with_scale_profile(mut self, profile: crate::ScaleProfile) -> Self {
        self.scale_profile = profile;
        self
    }

    pub fn with_compact_image_log(mut self, enabled: bool) -> Self {
        self.compact_image_log = enabled;
        self
    }

    pub fn with_dx_mode(mut self, dx_mode: u32) -> Self {
        self.dx_mode = dx_mode;
        self
    }
}

const MAX_OP_LOG: usize = 16_384;

fn cg_file_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("YU_CG_FILE_TRACE").is_some())
}

fn glyph_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("YU_GLYPH_TRACE").is_some())
}

fn gfx_cmd_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("YU_GFX_CMD_TRACE").is_some())
}

fn trace_domain_call(
    domain: Domain,
    name: &str,
    args: &[ArgValue],
    frame: u64,
    call: Option<(u32, u32)>,
) {
    if !gfx_cmd_trace() || !matches!(domain, Domain::Graphics | Domain::Window | Domain::Movie) {
        return;
    }
    let (sid, pc) = call.map_or((-1, -1), |(sid, pc)| (i64::from(sid), i64::from(pc)));
    let mut line = String::with_capacity(64 + args.len() * 16);
    use std::fmt::Write as _;
    let _ = write!(line, "[gfxcmd] f={frame} s={sid} pc={pc} {name}");
    for a in args {
        let _ = match &a.value {
            Value::Int(v) => write!(line, " {}:{v}", a.slot),
            Value::Float(v) => write!(line, " {}:{v}", a.slot),

            Value::Str(bytes) => {
                write!(line, " {}:{}", a.slot, String::from_utf8_lossy(bytes))
            }
        };
    }
    eprintln!("{line}");
}
struct Node {
    layer: Arc<Layer>,
    parent: Option<LayerId>,

    children: rustc_hash::FxHashSet<LayerId>,

    order: std::cell::RefCell<Option<std::rc::Rc<[LayerId]>>>,
    composite: crate::surface::composite::PendingCache,
}

impl Node {
    #[inline]
    fn accepts_fast_cg(&self, is_dir: bool) -> bool {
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
    fn set_number(&mut self, name: &std::rc::Rc<str>, value: i64) -> FastCg {
        let number = EngineValue::Int(value);
        if self.layer.extra.get(name) == Some(&number) {
            return FastCg::NoOp;
        }
        Arc::make_mut(&mut self.layer)
            .extra
            .insert(std::rc::Rc::clone(name), number);
        FastCg::Changed
    }

    fn hidden_leaf(&self) -> bool {
        self.layer.alpha <= 0 && self.children.is_empty() && !self.layer.is_group()
    }
}

#[derive(Clone, Debug, Default)]
struct LayerTexts {
    draws: std::collections::VecDeque<TextDraw>,

    seen: rustc_hash::FxHashMap<u64, Vec<TextDrawKey>>,
    dropped: u64,

    revision: u64,
}

impl LayerTexts {
    fn push(&mut self, draw: TextDraw) -> bool {
        let fp = draw.fingerprint();
        if self
            .seen
            .get(&fp)
            .is_some_and(|bucket| bucket.iter().any(|key| key.matches_draw(&draw)))
        {
            return false;
        }
        if self.draws.len() >= MAX_TEXT_DRAWS_PER_LAYER {
            let oldest = self.draws.pop_front().expect("len >= cap");
            let ofp = oldest.fingerprint();
            if let Some(bucket) = self.seen.get_mut(&ofp) {
                if let Some(pos) = bucket.iter().position(|key| key.matches_draw(&oldest)) {
                    bucket.remove(pos);
                }
                if bucket.is_empty() {
                    self.seen.remove(&ofp);
                }
            }
            self.dropped += 1;
        }
        self.seen.entry(fp).or_default().push(draw.dedup_key());
        self.draws.push_back(draw);
        true
    }
}

#[derive(Clone, Debug)]
struct FrozenVersion {
    owner: LayerId,
    surface: crate::FrozenSurface,
    tinted_glyph: bool,
}

#[derive(Clone, Debug)]
struct GlyphChain {
    asset: Vec<u8>,

    cell: Option<(u32, u32, u32, u32)>,
    width: u32,
    height: u32,
    tint: Option<u32>,

    copy_id: Option<CopyId>,

    meido_seq: Option<u64>,

    merged: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct LayerTail {
    last_non_meido_seq: u64,

    last_meido: Option<(u64, Option<u32>)>,
}

fn decrement_layer_count(counts: &mut rustc_hash::FxHashMap<LayerId, u32>, id: &LayerId) {
    let Some(count) = counts.get_mut(id) else {
        return;
    };
    *count = count.saturating_sub(1);
    if *count == 0 {
        counts.remove(id);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct MenuEntry {
    name: Option<Vec<u8>>,

    enabled: Option<i64>,

    alpha: Option<i64>,

    z: Option<i64>,

    check: Option<i64>,

    code: Option<i64>,
}

type PixelPaint<'a> = dyn Fn(&mut [u8], u32, u32) + 'a;
pub type TextPaint = Box<PixelPaint<'static>>;
type TextRasterizer = Box<dyn FnMut(&TextDraw) -> Option<TextPaint>>;
type GlyphLoader = Box<dyn Fn(&[u8]) -> Option<std::rc::Rc<crate::surface::Texture>>>;
type AssetLoader = Box<dyn Fn(&[u8]) -> Option<std::rc::Rc<crate::surface::Texture>>>;

pub struct GfxState {
    text_rasterizer: Option<TextRasterizer>,
    glyph_loader: Option<GlyphLoader>,
    asset_loader: Option<AssetLoader>,
    params: ParamTable,
    config: GfxConfig,

    text_codec: Codec,

    nodes: FxHashMap<LayerId, Node>,
    roots: rustc_hash::FxHashSet<LayerId>,
    frame_order: std::cell::RefCell<Option<Vec<LayerId>>>,
    seq: u64,
    copy_seq: u64,

    texture_seq: u64,

    frame_start_seq: u64,
    frame: u64,

    style: TextStyle,

    style_slots: [TextStyle; 8],

    style_slot: usize,

    text_pending: Option<TextPending>,

    current_text: LayerId,

    text_surface: TextSurface,

    text_layout_cache: std::cell::RefCell<Option<(u64, TextLayoutFrame)>>,

    text_revision_seq: u64,

    text_draws: BTreeMap<LayerId, LayerTexts>,

    text_draws_rev: u64,

    text_draws_cache: std::cell::RefCell<Option<(u64, std::sync::Arc<[crate::text::TextDraw]>)>>,

    glyph_chains: BTreeMap<LayerId, GlyphChain>,
    resident_assets: crate::ResidentAssets,
    frozen_pixels: BTreeMap<CopyId, FrozenVersion>,
    copy_log: Vec<CopyOp>,
    image_log: Vec<ImageOp>,

    pending_removed: rustc_hash::FxHashSet<LayerId>,

    snapshot_reads: rustc_hash::FxHashMap<CopyId, smallvec::SmallVec<[(u64, u32); 2]>>,
    image_target_counts: rustc_hash::FxHashMap<LayerId, u32>,
    image_source_counts: rustc_hash::FxHashMap<LayerId, u32>,
    copy_dest_counts: rustc_hash::FxHashMap<LayerId, u32>,

    layer_tail: rustc_hash::FxHashMap<LayerId, LayerTail>,

    chain_diag_budget: u8,

    copy_log_dropped: u64,
    image_log_dropped: u64,

    diags: BTreeMap<std::rc::Rc<(String, String, String)>, error::FrameDiag>,

    last_diag_key: Option<std::rc::Rc<(String, String, String)>>,

    script_labels: rustc_hash::FxHashMap<u32, std::rc::Rc<str>>,

    cur_call: Option<(u32, u32)>,

    cur_call_cmd: String,

    cg_names: Vec<Option<std::rc::Rc<str>>>,

    cgact_names: Vec<Option<std::rc::Rc<str>>>,
    cgend_names: Vec<Option<std::rc::Rc<str>>>,

    path_interner: crate::path::PathInterner,

    menu_names: Vec<Option<std::rc::Rc<str>>>,

    idno_alias: bool,

    menu: BTreeMap<Vec<u8>, MenuEntry>,

    windows: BTreeMap<u8, WindowState>,

    asset_sizes: FxHashMap<Vec<u8>, SizeU32>,

    movie_metas: FxHashMap<Vec<u8>, MovieInfo>,

    movie_overlay: Option<MovieOverlay>,

    subtitle_overlay: Option<SubtitleOverlay>,

    font_families: Vec<Vec<u8>>,

    font_default_name: Option<Vec<u8>>,

    font_engine_families: Vec<Vec<u8>>,

    screen_snapshots: BTreeMap<CopyId, std::sync::Arc<crate::frame::ScreenSnapshot>>,

    snapshot_layers_rev: u64,

    snapshot_layers_cache:
        std::cell::RefCell<Option<(u64, std::rc::Rc<std::collections::HashSet<LayerId>>)>>,

    #[cfg(feature = "capture-probe")]
    screen_probe: std::cell::RefCell<Option<(LayerId, Option<crate::FrozenSurface>)>>,
    screen_snapshot_requests: u64,
    last_screen_key: std::cell::Cell<Option<u64>>,
    screen_contract_epoch: std::cell::Cell<u64>,
    screen_contract_cache: std::cell::RefCell<Option<(u64, u64)>>,
    screen_contract_key_builds: std::cell::Cell<u64>,
    screen_contract_key_cache_hits: std::cell::Cell<u64>,

    last_screen_capture: Option<(u64, std::sync::Arc<crate::frame::ScreenSnapshot>)>,

    windows_rev: u64,
    windows_cache: std::cell::RefCell<Option<(u64, Vec<WindowState>)>>,

    diags_rev: u64,
    diags_cache: std::cell::RefCell<Option<(u64, Vec<error::FrameDiag>)>>,

    baked_images: std::cell::RefCell<BTreeMap<LayerId, (TextureRef, i16, u64)>>,

    image_results: BTreeMap<LayerId, ImageResult>,

    pending_baked: std::cell::RefCell<BTreeMap<LayerId, (TextureRef, i16, u64)>>,

    baked_copies: std::cell::RefCell<BTreeSet<CopyId>>,

    pending_copies: std::cell::RefCell<BTreeMap<CopyId, LayerId>>,

    snapshot_sizes: BTreeMap<CopyId, SizeU32>,

    snapshot_origins: BTreeMap<CopyId, (i64, i64)>,

    snapshot_files: BTreeMap<CopyId, Vec<u8>>,

    snapshot_sources: BTreeMap<CopyId, CopyId>,

    snapshot_regions: BTreeMap<CopyId, CopyRegion>,

    pointer: (i64, i64),

    preload_pending: BTreeSet<Vec<u8>>,

    preloaded: BTreeSet<Vec<u8>>,
}

pub type TextView<'a> = (&'a [u8], Option<&'a [u8]>, &'a TextStyle, (i64, i64));

#[derive(Clone, Debug, Default)]
struct TextPending {
    bytes: Vec<u8>,

    flags: Option<Vec<u8>>,
    style: TextStyle,
    frame: u64,
}

#[derive(Clone, Debug, Default)]
struct TextSurface {
    layer: Option<LayerId>,
    page_seq: u64,

    applied: usize,
    glyphs: Vec<TextGlyph>,

    rev: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FastCg {
    Miss,
    NoOp,
    Changed,
}

#[derive(Default)]
struct ProbeCache<'a> {
    sorted: rustc_hash::FxHashMap<Option<&'a LayerId>, std::rc::Rc<[&'a LayerId]>>,

    visible: rustc_hash::FxHashMap<&'a LayerId, bool>,

    mask_base: rustc_hash::FxHashMap<&'a LayerId, Option<TextureRef>>,

    mask_transform: rustc_hash::FxHashMap<&'a LayerId, MaskTransform>,
}

pub trait TextureSampler {
    fn size(&mut self, texture: &TextureRef) -> Option<SizeU32>;

    fn sample(&mut self, texture: &TextureRef, x: i64, y: i64) -> Option<[u8; 4]>;
}

fn buffer_sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

fn alias_legacy_layer_names(names: Vec<Option<std::rc::Rc<str>>>) -> Vec<Option<std::rc::Rc<str>>> {
    let has = |target: &str| names.iter().flatten().any(|n| &**n == target);
    let idno = has("IDNO");
    let tidno = has("TIDNO");
    names
        .into_iter()
        .map(|slot| {
            slot.map(|name| {
                let mapped = match &*name {
                    "NO" if !idno => Some("IDNO"),
                    "NO2" if !idno => Some("IDNO2"),
                    "NO3" if !idno => Some("IDNO3"),
                    "TNO" if !tidno => Some("TIDNO"),
                    _ => None,
                };
                mapped.map_or(name, std::rc::Rc::from)
            })
        })
        .collect()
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

    pub fn set_asset_size(&mut self, key: &[u8], size: SizeU32) {
        self.invalidate_frame();
        self.asset_sizes.insert(key.to_vec(), size);
        if size.width == 0 || size.height == 0 {
            return;
        }

        let pending: Vec<(CopyId, CopyRegion)> = self
            .snapshot_files
            .iter()
            .filter(|(id, file)| file.as_slice() == key && !self.snapshot_sizes.contains_key(id))
            .map(|(id, _)| {
                (
                    *id,
                    self.snapshot_regions
                        .get(id)
                        .copied()
                        .unwrap_or(CopyRegion::Full),
                )
            })
            .collect();
        for (id, region) in pending {
            if let Some((display, origin)) = snapshot_region_display(size, region) {
                self.snapshot_sizes.insert(id, display);
                if let Some(origin) = origin {
                    self.snapshot_origins.insert(id, origin);
                }
            }
        }
    }

    fn snapshot_display_size(&self, id: CopyId) -> Option<SizeU32> {
        let mut current = id;
        let mut regions: Vec<CopyRegion> = Vec::new();
        for _ in 0..64 {
            let mut base = None;
            if let Some(surface) = self.frozen_surface(current) {
                base = Some(surface.size());
            } else if let Some(size) = self.snapshot_sizes.get(&current) {
                base = Some(*size);
            } else if let Some(file) = self.snapshot_files.get(&current) {
                if let Some(size) = self.asset_sizes.get(file) {
                    let region = self
                        .snapshot_regions
                        .get(&current)
                        .copied()
                        .unwrap_or(CopyRegion::Full);
                    base = snapshot_region_display(*size, region).map(|(display, _)| display);
                }
            }
            if let Some(mut size) = base {
                for region in regions.iter().rev() {
                    size = snapshot_region_display(size, *region)?.0;
                }
                return Some(size);
            }
            let source = self.snapshot_sources.get(&current)?;
            regions.push(
                self.snapshot_regions
                    .get(&current)
                    .copied()
                    .unwrap_or(CopyRegion::Full),
            );
            current = *source;
        }
        None
    }

    pub fn set_movie_meta(&mut self, key: &[u8], info: MovieInfo) {
        self.invalidate_frame();
        self.movie_metas.insert(key.to_vec(), info);
    }

    pub fn movie_meta(&self, key: &[u8]) -> Option<MovieInfo> {
        self.movie_metas.get(key).copied()
    }

    pub fn set_movie_overlay(&mut self, overlay: Option<MovieOverlay>) {
        if self.movie_overlay == overlay {
            return;
        }

        let leaving_movie = self.movie_overlay.is_some() && overlay.is_none();
        self.movie_overlay = overlay;
        if leaving_movie {
            self.baked_copies.borrow_mut().clear();
        }
        self.invalidate_frame();
    }

    pub fn movie_overlay(&self) -> Option<&MovieOverlay> {
        self.movie_overlay.as_ref()
    }

    pub fn set_subtitle_overlay(&mut self, overlay: Option<SubtitleOverlay>) {
        if self.subtitle_overlay == overlay {
            return;
        }
        self.subtitle_overlay = overlay;
        self.invalidate_frame();
    }

    pub fn subtitle_overlay(&self) -> Option<&SubtitleOverlay> {
        self.subtitle_overlay.as_ref()
    }

    pub fn set_layer_asset(&mut self, id: &LayerId, key: Vec<u8>, size: SizeU32) -> bool {
        self.invalidate_frame();
        self.asset_sizes.insert(key.clone(), size);

        let mut created = false;
        if !self.nodes.contains_key(id) {
            if !self.parent_group_exists(id) {
                self.push_diag(
                    "LOAD",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "LOAD layer `{}`'s parent set does not exist or is not a layer group (engine error 0x18786): layer not created",
                            id.display()
                        ),
                    ),
                );
                return false;
            }
            self.create_image(id, TextureRef::Asset(key.clone()), Some(size));
            created = true;
        }
        self.push_diag(
            "LOAD",
            error::verbose(
                error::code::TEXTURE_MISSING,
                format!(
                    "LOAD[ID] layer `{}` image {}x{} (created={created})",
                    id.display(),
                    size.width,
                    size.height
                ),
            ),
        );
        let Some(node) = self.nodes.get_mut(id) else {
            return false;
        };
        let layer = Arc::make_mut(&mut node.layer);
        layer.texture = TextureRef::Asset(key);

        layer.display_rect = None;
        layer.kind = LayerKind::Image { size: Some(size) };
        layer.fill = None;

        layer.alpha = 256;
        layer.pending_alpha = 0;
        layer.pending_alpha_dirty = false;
        layer.visible = true;
        layer.pending_visible = false;
        layer.pending_visible_dirty = false;
        layer.reset_status();
        self.invalidate_order(id);
        true
    }

    pub fn set_font_families(&mut self, families: Vec<Vec<u8>>) {
        self.invalidate_frame();
        self.font_families = families;
    }

    pub fn set_font_selection_meta(
        &mut self,
        default_name: Option<Vec<u8>>,
        engine_families: Vec<Vec<u8>>,
    ) {
        self.font_default_name = default_name;
        self.font_engine_families = engine_families;
    }

    pub fn pointer(&self) -> (i64, i64) {
        self.pointer
    }

    pub fn set_pointer(&mut self, x: i64, y: i64) {
        self.pointer = (x, y);
    }

    pub fn asset_size(&self, key: &[u8]) -> Option<SizeU32> {
        self.asset_sizes.get(key).copied()
    }

    pub fn layer(&self, id: &LayerId) -> Option<&Layer> {
        self.nodes.get(id).map(|n| n.layer.as_ref())
    }

    pub fn set_text_rasterizer(
        &mut self,
        rasterize: impl FnMut(&TextDraw) -> Option<TextPaint> + 'static,
    ) {
        self.text_rasterizer = Some(Box::new(rasterize));
    }

    pub fn set_glyph_loader(
        &mut self,
        load: impl Fn(&[u8]) -> Option<std::rc::Rc<crate::surface::Texture>> + 'static,
    ) {
        self.glyph_loader = Some(Box::new(load));
    }

    /// A synchronous loader for layer assets that are not resident when a command reads
    /// their pixels. The engine loads a `FILE` image before the next command runs, so a
    /// command-time read must not wait for the renderer; the loaded pixels are published
    /// into the resident set, where the renderer's store adopts them without decoding again.
    pub fn set_asset_loader(
        &mut self,
        load: impl Fn(&[u8]) -> Option<std::rc::Rc<crate::surface::Texture>> + 'static,
    ) {
        self.asset_loader = Some(Box::new(load));
    }

    fn resident_asset(&self, key: &[u8]) -> Option<crate::FrozenAsset> {
        if let Some(asset) = self.resident_assets.freeze(key) {
            return Some(asset);
        }
        if self.resident_assets.is_missing(key) {
            return None;
        }
        let pixels = self.asset_loader.as_ref()?(key)?;
        self.resident_assets
            .publish(std::rc::Rc::from(key), &pixels);
        self.resident_assets.freeze(key)
    }

    pub fn set_resident_assets(&mut self, assets: crate::ResidentAssets) {
        self.resident_assets = assets;
    }

    pub fn resident_assets(&self) -> crate::ResidentAssets {
        self.resident_assets.clone()
    }

    pub fn frozen_surface(&self, id: CopyId) -> Option<&crate::FrozenSurface> {
        self.frozen_pixels.get(&id).map(|version| &version.surface)
    }

    fn indirect_readers<'a>(
        screens: &'a BTreeMap<CopyId, Arc<crate::frame::ScreenSnapshot>>,
        copies: &'a [CopyOp],
        images: &'a [ImageOp],
    ) -> impl Iterator<Item = CopyId> + 'a {
        let bases = copies
            .iter()
            .filter_map(|op| op.dest_texture_before.as_ref())
            .chain(
                images
                    .iter()
                    .filter_map(|op| op.target_base.as_ref().map(|base| &base.texture)),
            );
        screens
            .values()
            .flat_map(|snap| snap.snapshot_textures.iter().copied())
            .chain(bases.filter_map(|texture| match texture {
                TextureRef::Snapshot(id) => Some(*id),
                _ => None,
            }))
    }

    fn retire_orphan_copies(&mut self) {
        let mut orphaned: rustc_hash::FxHashSet<_> = self
            .copy_log
            .iter()
            .filter(|op| {
                !self.nodes.contains_key(&op.dest) && !self.snapshot_reads.contains_key(&op.id)
            })
            .map(|op| op.id)
            .collect();
        if orphaned.is_empty() {
            return;
        }
        for id in Self::indirect_readers(&self.screen_snapshots, &self.copy_log, &self.image_log) {
            orphaned.remove(&id);
        }
        if orphaned.is_empty() {
            return;
        }
        for node in self.nodes.values() {
            if let TextureRef::Snapshot(id) = node.layer.texture {
                orphaned.remove(&id);
            }
            if let Some(id) = node.layer.display_rect {
                orphaned.remove(&id);
            }
        }
        if !orphaned.is_empty() {
            self.prune_copy_log(|op| orphaned.contains(&op.id));
        }
    }

    fn retire_frozen_pixels(&mut self) {
        if self.frozen_pixels.is_empty() {
            self.image_results.clear();
            return;
        }
        let mut pinned = None;
        self.frozen_pixels.retain(|id, version| {
            if self
                .nodes
                .get(&version.owner)
                .is_some_and(|node| node.layer.texture == TextureRef::Snapshot(*id))
                || self.snapshot_reads.contains_key(id)
            {
                return true;
            }
            pinned
                .get_or_insert_with(|| {
                    Self::indirect_readers(&self.screen_snapshots, &self.copy_log, &self.image_log)
                        .collect::<rustc_hash::FxHashSet<_>>()
                })
                .contains(id)
        });
        self.image_results
            .retain(|_, result| self.frozen_pixels.contains_key(&result.result));
    }

    pub fn layer_fill(&self, id: &LayerId) -> Option<crate::FrozenFill> {
        match self.layer_surface(id)? {
            crate::FrozenSurface::Fill(fill) => Some(fill),
            _ => None,
        }
    }

    pub fn layer_surface(&self, id: &LayerId) -> Option<crate::FrozenSurface> {
        self.layer_surface_with(id, None)
    }

    fn surface_has_pending_draws(&self, id: &LayerId) -> bool {
        self.image_target_counts.contains_key(id)
            || self.baked_images.borrow().contains_key(id)
            || self.text_draws.get(id).is_some_and(|t| !t.draws.is_empty())
            || self.text_surface.layer.as_ref() == Some(id) && !self.text_surface.glyphs.is_empty()
    }

    fn layer_surface_with(
        &self,
        id: &LayerId,
        edit: Option<&SurfaceEdit<'_>>,
    ) -> Option<crate::FrozenSurface> {
        let layer = self.layer(id)?;
        if self.surface_has_pending_draws(id) {
            return None;
        }
        match &layer.texture {
            TextureRef::SolidBlack1x1 => crate::FrozenFill::new(
                layer.image_size().unwrap_or(SizeU32 {
                    width: 1,
                    height: 1,
                }),
                match edit {
                    Some(SurfaceEdit::Draw(_) | SurfaceEdit::Merge(..))
                        if layer.image_size().is_some() =>
                    {
                        layer.fill.unwrap_or([0, 0, 0, 255])
                    }
                    _ => layer.fill?,
                },
            )
            .map(crate::FrozenSurface::Fill),
            TextureRef::Asset(key) => match self.resident_asset(key) {
                Some(asset) => Some(crate::FrozenSurface::Asset(asset)),
                None if self.resident_assets.is_missing(key) => crate::FrozenFill::new(
                    SizeU32 {
                        width: 1,
                        height: 1,
                    },
                    [128, 128, 128, 0],
                )
                .map(crate::FrozenSurface::Fill),
                None => None,
            },
            TextureRef::Snapshot(id) => self.frozen_surface(*id).cloned(),
            _ => None,
        }
    }

    #[must_use]
    pub fn logical_layer_count(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub fn path_intern_stats(&self) -> (u64, u64, usize) {
        self.path_interner.stats()
    }

    #[must_use]
    pub fn hidden_leaf_count(&self) -> usize {
        self.nodes
            .values()
            .filter(|node| node.hidden_leaf())
            .count()
    }

    #[must_use]
    pub fn layer_snapshot(&self) -> Vec<(String, i64, i16, bool, f64, f64)> {
        let mut out: Vec<(String, i64, i16, bool, f64, f64)> = self
            .nodes
            .values()
            .map(|n| {
                (
                    n.layer.id.display(),
                    n.layer.z,
                    n.layer.alpha,
                    n.layer.visible,
                    n.layer.transform.x,
                    n.layer.transform.y,
                )
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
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

    #[must_use]
    pub fn snapshot_meta_len(&self) -> (usize, usize) {
        (self.snapshot_sizes.len(), self.snapshot_files.len())
    }

    pub fn images(&self) -> &[ImageOp] {
        &self.image_log
    }

    fn payload_codec(&self, _bytes: &[u8]) -> Codec {
        self.text_codec
    }

    fn current_text_codec(&self) -> yu_format::Codec {
        self.text_codec
    }

    pub fn set_text_codec(&mut self, codec: Codec) {
        if self.text_codec == codec {
            return;
        }
        self.text_codec = codec;
        self.text_layout_cache.replace(None);
        self.text_draws_cache.replace(None);
        self.invalidate_frame();
    }

    pub fn apply_text_frame(&mut self, frame: &yu_rt::text::TextFrame) {
        let id = text_layer_path(&frame.layer_id);
        let changed = self.text_surface.layer.as_ref() != Some(&id)
            || self.text_surface.page_seq != frame.page_clear_seq;
        let pending_style = self.style.clone();
        let pending_changed = self.text_pending.as_ref().is_none_or(|p| {
            p.bytes != frame.bytes
                || p.flags.as_deref() != Some(frame.flags.as_slice())
                || p.style != pending_style
        });
        if !changed && !pending_changed && frame.steps.is_empty() && self.current_text == id {
            return;
        }
        self.invalidate_frame();
        if changed {
            let rev = self.text_surface.rev.wrapping_add(1);
            self.text_surface = TextSurface {
                layer: Some(id.clone()),
                page_seq: frame.page_clear_seq,
                rev,
                ..TextSurface::default()
            };
        }
        self.current_text = id;

        if pending_changed {
            self.text_pending = Some(TextPending {
                bytes: frame.bytes.clone(),
                flags: Some(frame.flags.clone()),
                style: pending_style,
                frame: self.frame,
            });
        }

        let mut skip = 0usize;
        if frame.first_step < self.text_surface.applied {
            skip = self.text_surface.applied - frame.first_step;
        }
        for step in frame.steps.iter().skip(skip) {
            match step {
                yu_rt::text::TextStep::Glyph(g) => {
                    self.text_surface.glyphs.push(text_glyph_from_draw(g));
                }
                yu_rt::text::TextStep::PageClear => {
                    self.text_surface.glyphs.clear();
                    let layer = self.text_surface.layer.clone();
                    if let Some(layer) = layer {
                        if !self.update_surface(&layer, None, SurfaceEdit::PageClear) {
                            self.push_diag(
                                "TEXT",
                                error::recoverable(
                                    error::code::TEXTURE_MISSING,
                                    format!(
                                        "PageClear could not publish a zero surface for `{}`",
                                        layer.display()
                                    ),
                                ),
                            );
                        }
                    }
                }
            }
        }
        self.text_surface.applied = frame.first_step + frame.steps.len();

        if changed || !frame.steps.is_empty() {
            self.text_surface.rev = self.text_surface.rev.wrapping_add(1);
        }
    }

    pub fn text_layer_surface(&self, raw_id: &[u8]) -> Option<(i64, i64)> {
        if raw_id.is_empty() {
            return None;
        }
        let id = text_layer_path(raw_id);
        let node = self.nodes.get(&id)?;
        let size = node.layer.image_size()?;
        if size.width == 0 || size.height == 0 {
            return None;
        }
        Some((i64::from(size.width), i64::from(size.height)))
    }

    pub fn clear_text_pending(&mut self) {
        if self.text_pending.is_none() {
            return;
        }
        self.invalidate_frame();
        self.text_pending = None;
    }

    pub fn clear_text(&mut self) {
        self.invalidate_frame();
        self.text_pending = None;
        let rev = self.text_surface.rev.wrapping_add(1);
        self.text_surface = TextSurface {
            rev,
            ..TextSurface::default()
        };
        self.current_text = LayerId::new(Vec::new());
    }

    pub fn text_state(&self) -> TextView<'_> {
        match &self.text_pending {
            Some(b) => (&b.bytes, b.flags.as_deref(), &b.style, (0, 0)),
            None => (&[], None, &self.style, (0, 0)),
        }
    }

    pub fn consume_events(&mut self, events: &[VmEvent]) {
        for ev in events {
            self.on_event(ev);
        }
    }

    fn invalidate_frame(&self) {
        self.screen_contract_epoch
            .set(self.screen_contract_epoch.get().wrapping_add(1));
        self.pending_baked.borrow_mut().clear();
        self.pending_copies.borrow_mut().clear();
    }

    pub fn on_domain(
        &mut self,
        domain: Domain,
        name: &str,
        args: &[ArgValue],
        frame: u64,
        script: Option<u32>,
        pc: Option<u32>,
    ) {
        self.invalidate_frame();
        self.frame = frame;

        self.cur_call = script.zip(pc);
        self.cur_call_cmd.clear();
        self.cur_call_cmd.push_str(name);
        trace_domain_call(domain, name, args, frame, self.cur_call);
        match domain {
            Domain::Graphics => self.dispatch(name, args),
            Domain::Window => self.dispatch_window(name, args),
            Domain::Movie => self.dispatch_movie(name, args),
            Domain::Menu => self.dispatch_menu(name, args),
            _ => {}
        }
        self.cur_call = None;
    }

    fn flush_pending_ea(&mut self) {
        let mut changed = Vec::new();
        for node in self.nodes.values_mut() {
            if !node.layer.has_pending_ea() {
                continue;
            }
            let layer = Arc::make_mut(&mut node.layer);
            if layer.flush_pending_ea() {
                changed.push(layer.id.clone());
            }
        }
        for id in changed {
            self.invalidate_order(&id);
        }
    }

    pub fn on_event(&mut self, ev: &VmEvent) {
        self.invalidate_frame();
        match ev {
            VmEvent::FrameStart { frame } => {
                self.frame = *frame;
                self.frame_start_seq = self.texture_seq;

                self.diags.clear();
                self.last_diag_key = None;
                self.diags_rev = self.diags_rev.wrapping_add(1);

                self.last_screen_capture = None;

                if self.config.compact_image_log {
                    self.compact_baked_image_log();
                }
                self.retry_deferred_image_ops();
            }
            VmEvent::FrameEnd { frame } => {
                self.frame = *frame;
                self.flush_pending_ea();
                self.flush_pending_removals();
                self.retire_orphan_copies();
                self.retire_frozen_pixels();
            }
            VmEvent::Text { frame, id, bytes } => {
                self.frame = *frame;
                self.current_text = text_layer_path(id);
                let pending = self.text_pending.get_or_insert_with(TextPending::default);
                pending.bytes.extend_from_slice(bytes);

                pending.flags = None;
                pending.style = self.style.clone();
                pending.frame = *frame;
            }
            VmEvent::DomainCall {
                frame,
                domain,
                name,
                args,
                script,
                pc,
            } => {
                self.frame = *frame;

                self.cur_call = script.zip(*pc);
                self.cur_call_cmd.clear();
                self.cur_call_cmd.push_str(name);
                trace_domain_call(*domain, name, args, *frame, self.cur_call);
                match domain {
                    Domain::Graphics => self.dispatch(name, args),
                    Domain::Window => self.dispatch_window(name, args),
                    Domain::Movie => self.dispatch_movie(name, args),

                    _ => {}
                }
                self.cur_call = None;
            }
            _ => {}
        }
    }

    fn subtitle_layer_arc(overlay: &SubtitleOverlay) -> Arc<Layer> {
        Arc::new(Layer {
            id: LayerId::new(b":/SUBTITLE".to_vec()),
            seq: 0,
            z: i64::MAX,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Image {
                size: Some(SizeU32 {
                    width: overlay.rect.width.max(1) as u32,
                    height: overlay.rect.height.max(1) as u32,
                }),
            },
            texture: TextureRef::Asset(overlay.asset.clone()),
            display_rect: None,
            fill: None,
            parts: Vec::new(),
            transform: crate::layer::Transform {
                x: overlay.rect.x as f64,
                y: overlay.rect.y as f64,
                affine: Default::default(),
            },
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        })
    }

    fn movie_only_frame(&self, overlay: &MovieOverlay) -> CompositorFrame {
        let mut f = CompositorFrame::new(self.frame, self.config.viewport);
        f.clear = Clear::default_black();
        f.dx_mode = self.config.dx_mode;
        f.filter = self.config.filter;
        f.image_probe_order
            .clone_from(&self.config.image_probe_order);
        f.color_space = ColorSpace::GammaEncodedSrgb8;
        let layer = Arc::new(Layer {
            id: LayerId::new(b":/MOVIE".to_vec()),
            seq: 0,
            z: 0,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Image {
                size: Some(SizeU32 {
                    width: overlay.rect.width.max(1) as u32,
                    height: overlay.rect.height.max(1) as u32,
                }),
            },
            texture: TextureRef::Asset(overlay.asset.clone()),
            display_rect: None,
            fill: None,
            parts: Vec::new(),
            transform: crate::layer::Transform {
                x: overlay.rect.x as f64,
                y: overlay.rect.y as f64,
                affine: Default::default(),
            },
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        });
        f.layers.push(Arc::clone(&layer));
        let mut pass = Pass::new(PassTarget::Screen);
        pass.ops.push(Op::Layer(layer));

        if let Some(sub) = &self.subtitle_overlay {
            let sub_layer = Self::subtitle_layer_arc(sub);
            f.layers.push(Arc::clone(&sub_layer));
            pass.ops.push(Op::Layer(sub_layer));
        }
        f.passes.push(pass);
        f
    }

    fn trace_layer_size(&self, id: &LayerId, layer: &Layer) -> SizeU32 {
        if layer.is_group() {
            return self.set_canvas_size(id, layer);
        }
        if let (Ok(width), Ok(height)) = (
            self.query_layer_size(layer, true),
            self.query_layer_size(layer, false),
        ) {
            if width > 0 || height > 0 {
                return SizeU32 {
                    width: u32::try_from(width).unwrap_or(0),
                    height: u32::try_from(height).unwrap_or(0),
                };
            }
        }
        match &layer.texture {
            TextureRef::Asset(key) => self
                .resident_assets
                .freeze(key)
                .map(|asset| crate::FrozenSurface::Asset(asset).size()),
            _ => None,
        }
        .or_else(|| layer.image_size())
        .unwrap_or(SizeU32 {
            width: 1,
            height: 1,
        })
    }

    pub fn trace_snapshot(&self) -> String {
        let mut out = String::from("{\"kind\":\"gfx_snapshot\",\"layers\":[");
        self.trace_layers_into(&mut out);
        out.push_str("]}");
        out
    }

    fn trace_layers_into(&self, out: &mut String) {
        let mut ids: Vec<&LayerId> = self.nodes.keys().collect();
        ids.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        for (i, id) in ids.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            self.trace_row_into(id, out);
        }
    }

    pub fn trace_state_snapshot(&self) -> String {
        use std::fmt::Write as _;
        let style = &self.style;
        let color2 = style.color2.map_or(-1, |c| i64::from(c as i32));
        let mut out = String::from("{\"layers\":[");
        self.trace_layers_into(&mut out);
        let _ = write!(
            out,
            "],\"text\":{{\"size_x\":{},\"size_y\":{},\"color\":{},\"color2\":{},\"bold\":{},\"antialias\":{},\"draw_mode\":{},\"gradation\":{},\"rotation\":{}}},",
            style.size_x,
            style.size_y,
            style.color,
            color2,
            u8::from(style.bold),
            u8::from(style.antialias),
            style.draw_mode,
            style.gradation,
            style.rotation,
        );
        out.push_str("\"buffers\":{");
        let mut ids: Vec<&LayerId> = self.nodes.keys().collect();
        ids.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        let mut first = true;
        for id in ids {
            let layer = &self.nodes[id].layer;
            let summary = if layer.is_group() {
                None
            } else {
                self.layer_surface(id).map(|surface| {
                    let texture = surface.to_texture();
                    (
                        texture.width,
                        texture.height,
                        buffer_sha256_hex(&texture.rgba),
                    )
                })
            };
            if let Some((width, height, hash)) = summary {
                if !first {
                    out.push(',');
                }
                first = false;
                yu_rt::json::push_json_bytes(&mut out, id.as_bytes());
                let _ = write!(out, ":{{\"w\":{width},\"h\":{height},\"hash\":\"{hash}\"}}");
            }
        }
        out.push_str("}}");
        out
    }

    /// The `trace_snapshot` rows of the layers a layer command names, in the port's own
    /// resolution (`IDNO`s included): CG `ID`, CGEND `ID`, CGACT `ID`/`ID2`/`ID3`/`ID4`; an
    /// absent layer is `null`, a command naming no layer is `null`.
    pub fn trace_command_rows(
        &mut self,
        name: &str,
        args: &[ArgValue],
        direct: Option<(&[u8], Option<i64>)>,
    ) -> String {
        let (table, count) = match name {
            "CG" => (&self.cg_names, 1usize),
            "CGACT" => (&self.cgact_names, 4),
            "CGEND" => (&self.cgend_names, 1),
            _ => return String::from("null"),
        };
        let mut ids: [Option<&[u8]>; 4] = [None; 4];
        let mut idnos: [Option<i64>; 4] = [None; 4];
        let mut any = false;
        for a in args {
            let key = self.keyword_name(table, a.slot);
            if table.is_empty() && usize::from(a.slot) < count {
                if let Value::Str(b) = &a.value {
                    ids[usize::from(a.slot)] = Some(b.as_slice());
                    any = true;
                }
                continue;
            }
            let Some(key) = key else {
                continue;
            };
            let index = match key.as_ref() {
                "ID" => 0,
                "ID2" => 1,
                "ID3" => 2,
                "ID4" => 3,
                "IDNO" | "IDNO2" | "IDNO3" | "IDNO4" => {
                    let i = match key.as_ref() {
                        "IDNO" => 0,
                        "IDNO2" => 1,
                        "IDNO3" => 2,
                        _ => 3,
                    };
                    if let Value::Int(n) = &a.value {
                        idnos[i] = Some(*n);
                    }
                    continue;
                }
                _ => continue,
            };
            if index < count {
                if let Value::Str(b) = &a.value {
                    ids[index] = Some(b.as_slice());
                    any = true;
                }
            }
        }
        if let Some((id, idno)) = direct {
            ids[0] = Some(id);
            idnos[0] = idno;
            any = true;
        }
        if !any {
            return String::from("null");
        }
        let last = (0..count).rev().find(|&i| ids[i].is_some()).unwrap_or(0);
        let mut out = String::from("[");
        for i in 0..=last {
            if i > 0 {
                out.push(',');
            }
            match ids[i] {
                Some(id) => {
                    let path = self
                        .path_interner
                        .normalize(id, idnos[i], id.ends_with(b"/"))
                        .path;
                    match self.nodes.get(&path) {
                        Some(_) => self.trace_row_into(&path, &mut out),
                        None => out.push_str("null"),
                    }
                }
                None => out.push_str("null"),
            }
        }
        out.push(']');
        out
    }

    fn keyword_name(
        &self,
        table: &[Option<std::rc::Rc<str>>],
        slot: u8,
    ) -> Option<std::rc::Rc<str>> {
        table.get(usize::from(slot)).cloned().flatten()
    }

    pub(crate) fn nodes_contains(&self, id: &LayerId) -> bool {
        self.nodes.contains_key(id)
    }

    pub(crate) fn trace_row_public(&self, id: &LayerId, out: &mut String) {
        self.trace_row_into(id, out);
    }

    fn trace_row_into(&self, id: &LayerId, out: &mut String) {
        use std::fmt::Write as _;
        let layer = &self.nodes[id].layer;
        let size = self.trace_layer_size(id, layer);
        let alpha_aware = self.layer_pixel_alpha(layer);
        let mut texture: Vec<u8> = Vec::new();
        match &layer.texture {
            TextureRef::Asset(name) => {
                texture.extend_from_slice(b"asset:");
                texture.extend_from_slice(name);
            }
            TextureRef::SolidBlack1x1 => texture.extend_from_slice(b"black"),
            TextureRef::Offscreen(owner) => {
                texture.extend_from_slice(format!("offscreen:{}", owner.display()).as_bytes());
            }
            TextureRef::Snapshot(_) => texture.extend_from_slice(b"snapshot"),
            TextureRef::Movie { asset, frame } => {
                texture.extend_from_slice(b"movie:");
                texture.extend_from_slice(asset);
                texture.extend_from_slice(format!("@{frame}").as_bytes());
            }
            TextureRef::None => texture.extend_from_slice(b"none"),
        }
        out.push('[');
        yu_rt::json::push_json_bytes(out, id.as_bytes());
        out.push_str(",\"");
        out.push_str(match layer.kind {
            LayerKind::Image { .. } => "image",
            LayerKind::Group { .. } => "group",
        });
        out.push_str("\",");
        let _ = write!(
            out,
            "{},{},{},{},{},{},{},{},{},{},",
            layer.z,
            layer.alpha,
            layer.pending_alpha,
            u8::from(layer.visible),
            u8::from(layer.pending_visible),
            layer.blend as u8,
            layer.transform.x,
            layer.transform.y,
            size.width,
            size.height,
        );
        yu_rt::json::push_json_bytes(out, &texture);
        write!(out, ",{},", u8::from(alpha_aware)).ok();
        match layer.mask.as_ref() {
            None => out.push_str("null"),
            Some(m) => yu_rt::json::push_json_bytes(out, m.as_bytes()),
        }
        out.push(']');
    }

    pub fn frame(&self) -> CompositorFrame {
        if let Some(overlay) = &self.movie_overlay {
            return self.movie_only_frame(overlay);
        }
        let mut f = CompositorFrame::new(self.frame, self.config.viewport);
        f.dx_mode = self.config.dx_mode;
        f.clear = self.config.clear;
        f.filter = self.config.filter;

        f.image_probe_order
            .clone_from(&self.config.image_probe_order);
        f.color_space = ColorSpace::GammaEncodedSrgb8;
        f.image_prefixes
            .extend(
                self.baked_images
                    .borrow()
                    .iter()
                    .filter_map(|(id, (texture, alpha, seq))| {
                        let layer = &self.nodes.get(id)?.layer;
                        (&layer.texture == texture && layer.alpha == *alpha)
                            .then(|| (id.clone(), *seq))
                    }),
            );

        let mut passes = Vec::new();

        let pin_snap_tex = self.snapshot_texture_ids();
        let baked_copies = self.baked_copies.borrow();
        let mut consumed_snapshots = rustc_hash::FxHashSet::default();
        let mut needed_snapshots = rustc_hash::FxHashSet::default();
        for node in self.nodes.values() {
            if let TextureRef::Snapshot(id) = node.layer.texture {
                needed_snapshots.insert(id);
                if self.screen_snapshots.contains_key(&id) && !baked_copies.contains(&id) {
                    consumed_snapshots.insert(id);
                }
            }
        }

        let old_copy_base = |op: &ImageOp| {
            let target = op.target.as_ref().unwrap_or(&op.source);
            if target != &op.source {
                return None;
            }
            let Some(TextureRef::Snapshot(id)) = &op.source_texture else {
                return None;
            };
            let layer = &self.nodes.get(target)?.layer;
            (layer.texture != TextureRef::Snapshot(*id)).then_some(*id)
        };
        needed_snapshots.extend(self.image_log.iter().filter_map(|i| {
            if old_copy_base(i).is_some() {
                return None;
            }

            let target = i.target.as_ref().unwrap_or(&i.source);

            let node = self.nodes.get(target)?;

            let baked =
                self.baked_images
                    .borrow()
                    .get(target)
                    .is_some_and(|(texture, alpha, seq)| {
                        *texture == node.layer.texture
                            && *alpha == node.layer.alpha
                            && i.seq <= *seq
                    });
            if baked {
                return None;
            }
            match &i.source_texture {
                Some(TextureRef::Snapshot(id)) => Some(*id),
                _ => None,
            }
        }));
        needed_snapshots.extend(pin_snap_tex.iter().copied());

        let mut pending: Vec<CopyId> = needed_snapshots.iter().copied().collect();
        while let Some(id) = pending.pop() {
            let Ok(index) = self.copy_log.binary_search_by_key(&id, |c| c.id) else {
                continue;
            };
            let Some(TextureRef::Snapshot(parent)) = &self.copy_log[index].source_texture else {
                continue;
            };
            if needed_snapshots.insert(*parent) {
                pending.push(*parent);
            }
        }

        for copy in &self.copy_log {
            if let Some(TextureRef::Snapshot(id)) = &copy.source_texture {
                if (self.nodes.contains_key(&copy.dest) || needed_snapshots.contains(&copy.id))
                    && self.screen_snapshots.contains_key(id)
                    && !baked_copies.contains(id)
                {
                    consumed_snapshots.insert(*id);
                }
            }
        }
        let snapshot_layers: rustc_hash::FxHashSet<LayerId> = if consumed_snapshots.is_empty() {
            rustc_hash::FxHashSet::default()
        } else {
            consumed_snapshots
                .iter()
                .filter_map(|id| self.screen_snapshots.get(id))
                .flat_map(|snap| snap.layer_ids.iter().cloned())
                .collect()
        };

        let mut skipped_copies: rustc_hash::FxHashSet<CopyId> = rustc_hash::FxHashSet::default();
        let mut copy_overrides: rustc_hash::FxHashMap<LayerId, (CopyId, TextureRef)> =
            rustc_hash::FxHashMap::default();
        for c in &self.copy_log {
            if c.status != OpStatus::Executable
                || !matches!(c.kind, CopyKind::Copy | CopyKind::Copy2)
            {
                continue;
            }
            let dest_holds = self
                .nodes
                .get(&c.dest)
                .is_some_and(|n| matches!(n.layer.texture, TextureRef::Snapshot(x) if x == c.id));
            if !dest_holds {
                continue;
            }
            if self.copy_source_unresolvable(c) {
                let prev_has_pixels = matches!(
                    &c.dest_texture_before,
                    Some(TextureRef::Asset(_) | TextureRef::Snapshot(_) | TextureRef::Movie { .. })
                );
                if prev_has_pixels {
                    skipped_copies.insert(c.id);
                    if let Some(prev) = &c.dest_texture_before {
                        copy_overrides.insert(c.dest.clone(), (c.id, prev.clone()));
                    }
                }
            }
        }

        let mut copy_reads: rustc_hash::FxHashSet<LayerId> = rustc_hash::FxHashSet::default();
        let mut texture_ops: Vec<(u64, Op)> = Vec::new();
        for c in &self.copy_log {
            if matches!(c.kind, CopyKind::TexCopy | CopyKind::TexSsCopy) {
                continue;
            }
            if skipped_copies.contains(&c.id) {
                let source = match &c.source {
                    CopySource::Layer(id) | CopySource::Group(id) | CopySource::Screen(id) => {
                        id.display().to_string()
                    }
                };
                f.diagnostics.push(crate::error::FrameDiag::new(
                    error::code::COPY_SNAPSHOT_MISSING,
                    yu_log::Severity::Verbose,
                    "CGACT",
                    format!(
                        "skipped non-materializable copy #{}: `{}` ← `{}`; target keeps its pixels",
                        c.id.0,
                        c.dest.display(),
                        source
                    ),
                ));
                continue;
            }

            let dest_holds = self
                .nodes
                .get(&c.dest)
                .is_some_and(|n| matches!(n.layer.texture, TextureRef::Snapshot(id) if id == c.id));
            let dest_live = match self.nodes.get(&c.dest) {
                Some(_) => dest_holds || needed_snapshots.contains(&c.id),
                None => needed_snapshots.contains(&c.id) || snapshot_layers.contains(&c.dest),
            };
            if !dest_live {
                continue;
            }

            if dest_holds && self.baked_copies.borrow().contains(&c.id) {
                continue;
            }
            let source_live = match &c.source {
                CopySource::Layer(id) | CopySource::Group(id) => self.nodes.contains_key(id),

                CopySource::Screen(_) => true,
            };
            if c.status == OpStatus::Executable && !source_live && c.source_texture.is_none() {
                continue;
            }
            if c.status == OpStatus::Executable {
                self.pending_copies
                    .borrow_mut()
                    .insert(c.id, c.dest.clone());
            }

            match &c.source {
                CopySource::Layer(id) | CopySource::Group(id) => {
                    copy_reads.insert(id.clone());
                }
                CopySource::Screen(_) => {}
            }
            texture_ops.push((c.seq, Op::Copy(c.clone())));
        }

        let mut needed_sources: rustc_hash::FxHashSet<LayerId> = copy_reads.clone();

        let text_layout_now = self.text_layout_now();
        let text_draws_now = self.text_draws_now();

        let mut read_groups: rustc_hash::FxHashSet<LayerId> = rustc_hash::FxHashSet::default();
        for copy in &self.copy_log {
            if copy.status != OpStatus::Executable {
                continue;
            }
            if let CopySource::Group(id) = &copy.source {
                if self.nodes.get(id).is_some_and(|n| n.layer.is_group()) {
                    read_groups.insert(id.clone());
                }
            }
        }
        for op in &self.image_log {
            if op.status != OpStatus::Executable {
                continue;
            }
            for source in std::iter::once(&op.source)
                .chain(op.source2.iter())
                .chain(op.source3.iter())
            {
                if self.nodes.get(source).is_some_and(|n| n.layer.is_group()) {
                    read_groups.insert(source.clone());
                }
            }
        }
        for id in &snapshot_layers {
            if self.nodes.get(id).is_some_and(|n| n.layer.is_group()) {
                read_groups.insert(id.clone());
            }
        }

        let mut window_roots: Vec<LayerId> = Vec::new();
        if self.windows.get(&0).is_none_or(|w| w.visible) {
            let main = self
                .windows
                .get(&0)
                .and_then(|w| w.layer_set.clone())
                .unwrap_or_else(|| self.config.main_layer_set.clone());
            window_roots.push(main);
        }
        for (no, window) in &self.windows {
            if *no == 0 || !window.visible {
                continue;
            }
            if let Some(set) = &window.layer_set {
                window_roots.push(set.clone());
            }
        }
        let mut probe = ProbeCache::default();
        let mut readers = self.collect_composited(&window_roots, &mut probe);
        readers.extend(copy_reads.iter().cloned());
        readers.extend(snapshot_layers.iter().cloned());
        for id in self.text_draws.keys() {
            readers.insert(id.clone());
        }
        if let Some(target) = text_layout_now.as_ref().and_then(|l| l.target.clone()) {
            readers.insert(target);
        }
        {
            let roots: Vec<LayerId> = read_groups.iter().cloned().collect();
            readers.extend(self.collect_composited(&roots, &mut probe));
        }

        let mut queue: Vec<LayerId> = readers.iter().cloned().collect();
        while let Some(id) = queue.pop() {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            let mut cross: Vec<LayerId> = Vec::new();
            if let Some(tid) = node.layer.transition.as_ref().and_then(|t| t.tid.as_ref()) {
                cross.push(tid.clone());
            }
            if let Some(mask) = &node.layer.mask {
                cross.push(mask.clone());
            }
            for other in cross {
                let is_group = self.nodes.get(&other).is_some_and(|n| n.layer.is_group());
                if readers.insert(other.clone()) {
                    queue.push(other.clone());
                }
                if is_group && read_groups.insert(other.clone()) {
                    let more = self.collect_composited(std::slice::from_ref(&other), &mut probe);
                    for id in more {
                        if readers.insert(id.clone()) {
                            queue.push(id);
                        }
                    }
                }
            }
        }
        let baked_flags: Vec<bool> = {
            let baked = self.baked_images.borrow();
            self.image_log
                .iter()
                .map(|i| {
                    let target = i.target.as_ref().unwrap_or(&i.source);

                    match self.nodes.get(target) {
                        Some(node) => baked.get(target).is_some_and(|(texture, alpha, seq)| {
                            *texture == node.layer.texture
                                && *alpha == node.layer.alpha
                                && i.seq <= *seq
                        }),
                        None => {
                            !snapshot_layers.contains(target)
                                && !needed_sources.contains(target)
                                && baked.get(target).is_some_and(|(_, _, seq)| i.seq <= *seq)
                        }
                    }
                })
                .collect()
        };
        let mut emit_flags: Vec<bool> = vec![false; self.image_log.len()];
        for (idx, i) in self.image_log.iter().enumerate().rev() {
            if baked_flags[idx] {
                continue;
            }
            let target = i.target.as_ref().unwrap_or(&i.source);
            if old_copy_base(i).is_some_and(|id| !needed_snapshots.contains(&id))
                && !snapshot_layers.contains(target)
            {
                continue;
            }

            let target_live = snapshot_layers.contains(target)
                || readers.contains(target)
                || needed_sources.contains(target);
            let replayable = self.nodes.contains_key(&i.source) || i.source_texture.is_some();

            let base_ok = target_live
                || i.target_base.is_some()
                || (target == &i.source && i.source_texture.is_some());
            if replayable && base_ok && (target_live || needed_sources.contains(target)) {
                emit_flags[idx] = true;
                needed_sources.insert(i.source.clone());
                if let Some(source2) = &i.source2 {
                    needed_sources.insert(source2.clone());
                }
            }
        }
        for (idx, i) in self.image_log.iter().enumerate() {
            let target = i.target.as_ref().unwrap_or(&i.source);

            if baked_flags[idx] {
                continue;
            }
            if emit_flags[idx] {
                let op = i.clone();
                if let Some(node) = self.nodes.get(target) {
                    self.pending_baked.borrow_mut().insert(
                        target.clone(),
                        (node.layer.texture.clone(), node.layer.alpha, op.seq),
                    );
                }
                texture_ops.push((op.seq, Op::Image(op)));
            }
        }

        if !self.screen_snapshots.is_empty() {
            let emitted: rustc_hash::FxHashSet<CopyId> = texture_ops
                .iter()
                .filter_map(|(_, op)| match op {
                    Op::Copy(copy) => Some(copy.id),
                    _ => None,
                })
                .collect();

            let by_id: std::collections::HashMap<CopyId, &CopyOp> =
                self.copy_log.iter().map(|copy| (copy.id, copy)).collect();
            for (id, snapshot) in &self.screen_snapshots {
                if snapshot.frame != self.frame || emitted.contains(id) {
                    continue;
                }
                let Some(original) = by_id.get(id) else {
                    continue;
                };
                let mut synthetic = (*original).clone();

                let mut name = format!("__copy_screen_snapshot_{}", id.0);
                while self.nodes.contains_key(name.as_bytes())
                    || snapshot.layer_ids.contains(name.as_bytes())
                {
                    name.push('_');
                }
                synthetic.dest = LayerId::new(name.into_bytes());
                texture_ops.push((synthetic.seq, Op::Copy(synthetic)));
            }
        }

        texture_ops.sort_unstable_by_key(|(seq, _)| *seq);
        for (_, op) in texture_ops {
            let target = match &op {
                Op::Copy(c) => c.dest.clone(),
                Op::Image(i) => i.target.clone().unwrap_or_else(|| i.source.clone()),
                _ => unreachable!("texture ops are copy/image"),
            };
            passes.push(Pass {
                target: PassTarget::Texture(target),
                ops: vec![op],
                clear: None,
            });
        }

        let mut emitted_groups = rustc_hash::FxHashSet::default();

        let produced = self.surface_producers();

        self.build_group_passes(&mut passes, &mut emitted_groups, &produced, &mut probe);

        let mut screen_ops = Vec::new();
        if self.windows.get(&0).is_none_or(|w| w.visible) {
            let main = self
                .windows
                .get(&0)
                .and_then(|w| w.layer_set.as_ref())
                .unwrap_or(&self.config.main_layer_set);
            if self.nodes.get(main).is_some_and(|n| n.layer.is_group()) {
                self.emit_children_ops(
                    main,
                    &mut screen_ops,
                    &emitted_groups,
                    &produced,
                    &mut probe,
                );
            } else {
                self.emit_node_ops(
                    main,
                    &mut screen_ops,
                    &emitted_groups,
                    &produced,
                    &mut probe,
                );
            }
        }

        let subtitle_layer = self.subtitle_overlay.as_ref().map(Self::subtitle_layer_arc);
        if let Some(sub_layer) = &subtitle_layer {
            screen_ops.push(Op::Layer(Arc::clone(sub_layer)));
        }
        passes.push(Pass {
            target: PassTarget::Screen,
            ops: screen_ops,
            clear: Some(self.config.clear),
        });

        f.passes = passes;

        let mut active_ids = readers;
        for pass in &f.passes {
            if let PassTarget::Offscreen(id) = &pass.target {
                active_ids.insert(id.clone());
            }
            for op in &pass.ops {
                Self::for_each_op_layer(op, |id| {
                    active_ids.insert(id.clone());
                });
            }
        }
        for draw in text_draws_now.iter() {
            active_ids.insert(draw.target.clone());
        }
        if let Some(target) = text_layout_now.as_ref().and_then(|l| l.target.clone()) {
            active_ids.insert(target);
        }
        active_ids.insert(self.current_text.clone());

        let mut pending: Vec<LayerId> = active_ids.iter().cloned().collect();
        while let Some(id) = pending.pop() {
            let Some(parent) = self.nodes.get(&id).and_then(|n| n.parent.clone()) else {
                continue;
            };
            if active_ids.insert(parent.clone()) {
                pending.push(parent);
            }
        }

        {
            let mut cache = self.windows_cache.borrow_mut();
            if cache
                .as_ref()
                .is_none_or(|(rev, _)| *rev != self.windows_rev)
            {
                let view: Vec<WindowState> = self.windows.values().cloned().collect();
                *cache = Some((self.windows_rev, view));
            }
            f.windows.clone_from(
                &cache
                    .as_ref()
                    .expect("the window projection cache was already filled per generation above")
                    .1,
            );
        }

        let mut order = self.frame_order.borrow_mut();
        let ordered = order.get_or_insert_with(|| {
            let mut keys: Vec<_> = self
                .nodes
                .values()
                .filter(|node| !node.hidden_leaf())
                .map(|n| (n.layer.z, n.layer.seq, n.layer.id.clone()))
                .collect();
            keys.sort_unstable();
            keys.into_iter().map(|(_, _, id)| id).collect()
        });
        let project = |node: &Node| {
            let mut layer = Arc::clone(&node.layer);
            if let Some((skip_id, prev)) = copy_overrides.get(&layer.id) {
                if matches!(&layer.texture, TextureRef::Snapshot(x) if x == skip_id) {
                    Arc::make_mut(&mut layer).texture = prev.clone();
                }
            }
            layer
        };
        f.layers = ordered.iter().map(|id| project(&self.nodes[id])).collect();
        let baked = self.baked_images.borrow();
        let copies = self.baked_copies.borrow();
        let mut extra = rustc_hash::FxHashSet::default();
        for id in active_ids.iter().chain(baked.keys()).chain(
            self.copy_log
                .iter()
                .filter(|c| copies.contains(&c.id))
                .map(|c| &c.dest),
        ) {
            if let Some(node) = self.nodes.get(id) {
                if node.hidden_leaf() && extra.insert(id) {
                    f.layers.push(project(node));
                }
            }
        }
        if let Some(sub_layer) = subtitle_layer {
            f.layers.push(sub_layer);
        }
        if f.layers.len() != ordered.len() {
            f.layers
                .sort_unstable_by(|a, b| (a.z, a.seq, &a.id).cmp(&(b.z, b.seq, &b.id)));
        }
        drop(order);
        f.active_layers = Some(
            f.layers
                .iter()
                .filter(|layer| active_ids.contains(&layer.id))
                .cloned()
                .collect(),
        );
        f.text = self
            .text_pending
            .as_ref()
            .filter(|b| !b.bytes.is_empty())
            .map(|b| {
                vec![TextRun {
                    id: self.current_text.clone(),
                    bytes: b.bytes.clone(),
                    flags: b.flags.clone(),
                    style: b.style.clone(),
                    origin: Some((0, 0)),
                    atlas: None,
                    frame: b.frame,
                }]
            })
            .unwrap_or_default();

        f.text_layout = text_layout_now;
        f.text_draws = text_draws_now;
        f.text_revisions = self.text_revisions_now();

        {
            let mut cache = self.diags_cache.borrow_mut();
            if cache.as_ref().is_none_or(|(rev, _)| *rev != self.diags_rev) {
                let view: Vec<error::FrameDiag> = {
                    let mut view: Vec<error::FrameDiag> = self.diags.values().cloned().collect();
                    view.sort_by(|a, b| {
                        (&a.code, &a.command, &a.detail).cmp(&(&b.code, &b.command, &b.detail))
                    });
                    view
                };
                *cache = Some((self.diags_rev, view));
            }
            f.diagnostics.clone_from(
                &cache
                    .as_ref()
                    .expect(
                        "the diagnostic projection cache was already filled per generation above",
                    )
                    .1,
            );
        }

        let mut extra_diags = false;
        for (id, texts) in &self.text_draws {
            let images = texts
                .draws
                .iter()
                .filter(|draw| draw.image.is_some())
                .count();
            if images > 0 {
                extra_diags = true;
                f.diagnostics.push(crate::error::FrameDiag::new(
                    "gfx.text.image_draws",
                    yu_log::Severity::Verbose,
                    "CGACT",
                    format!(
                        "text layer {} carries {} image glyphs (of {} total)",
                        id.display(),
                        images,
                        texts.draws.len()
                    ),
                ));
            }
        }

        if extra_diags {
            f.diagnostics.sort_by(|a, b| {
                (&a.code, &a.command, &a.detail).cmp(&(&b.code, &b.command, &b.detail))
            });
        }
        f.frozen_pixels.extend(
            self.frozen_pixels
                .iter()
                .map(|(&id, version)| (id, version.surface.clone())),
        );
        f.screen_snapshots = self.screen_snapshots.clone();

        self.last_screen_key
            .set(Some(self.cached_screen_contract_key()));
        f
    }

    fn retry_deferred_image_ops(&mut self) {
        let touches = |op: &ImageOp| {
            let mut reads = vec![op.source.clone()];
            reads.extend(op.source2.iter().cloned());
            reads.extend(op.source3.iter().cloned());
            let writes = vec![op.target.clone().unwrap_or_else(|| op.source.clone())];
            (reads, writes)
        };
        let overlaps = |a: &(Vec<LayerId>, Vec<LayerId>), b: (Vec<LayerId>, Vec<LayerId>)| {
            a.0.iter()
                .chain(&a.1)
                .any(|layer| b.0.contains(layer) || b.1.contains(layer))
        };

        let mut blocked: Vec<(Vec<LayerId>, Vec<LayerId>)> = Vec::new();
        let mut index = 0;
        while index < self.image_log.len() {
            let op = self.image_log[index].clone();
            let retryable = op.status == OpStatus::Executable
                && self.nodes.contains_key(&op.source)
                && op
                    .target
                    .as_ref()
                    .is_none_or(|t| self.nodes.contains_key(t));
            if !retryable {
                index += 1;
                continue;
            }
            let layers = touches(&op);
            if blocked
                .iter()
                .any(|earlier| overlaps(earlier, touches(&op)))
            {
                blocked.push(layers);
                index += 1;
                continue;
            }
            let target = op.target.clone().unwrap_or_else(|| op.source.clone());
            let mut later: Vec<ImageOp> = Vec::new();
            let mut position = index + 1;
            while position < self.image_log.len() {
                let candidate = touches(&self.image_log[position]);
                if overlaps(&layers, candidate) {
                    let deferred = self.image_log.remove(position);
                    self.index_forget_image(&deferred);
                    later.push(deferred);
                } else {
                    position += 1;
                }
            }
            let removed = self.image_log.remove(index);
            self.index_forget_image(&removed);
            let max_seq = self.image_log.iter().map(|op| op.seq).max().unwrap_or(0);

            let baked = self.baked_images.borrow_mut().remove(&target);
            self.cgact_image(
                "CGACT",
                op.action,
                &op.source,
                op.target.clone(),
                op.set.clone(),
                op.set2.clone(),
                op.set_str.clone(),
                op.sx,
                op.sy,
                op.x,
                op.y,
                op.x2,
                op.y2,
                op.region_from_fixed,
            );
            let mut requeued = false;
            while self.image_log.last().is_some_and(|op| op.seq > max_seq) {
                let requeued_op = self.image_log.pop().expect("re-queued operation");
                self.index_forget_image(&requeued_op);
                requeued = true;
            }
            if requeued {
                self.baked_images
                    .borrow_mut()
                    .extend(baked.map(|entry| (target, entry)));
                later.push(removed);
                blocked.push(layers);
            }
            later.sort_by_key(|op| op.seq);
            for deferred in later {
                let position = self.image_log[index..]
                    .iter()
                    .position(|next| next.seq > deferred.seq)
                    .map_or(self.image_log.len(), |at| index + at);
                self.image_log.insert(position, deferred);
                let restored = self.image_log[position].clone();
                self.index_note_image(&restored);
            }
        }
    }

    fn compact_baked_image_log(&mut self) {
        const COMPACT_MIN: usize = 4_096;
        if self.image_log.len() < COMPACT_MIN || self.frame % 60 != 0 {
            return;
        }
        let protected: rustc_hash::FxHashSet<LayerId> = self
            .nodes
            .values()
            .filter_map(|n| n.layer.transition.as_ref().and_then(|t| t.tid.clone()))
            .collect();
        let baked: rustc_hash::FxHashMap<LayerId, (TextureRef, i16, u64)> = self
            .baked_images
            .borrow()
            .iter()
            .map(|(id, (tex, alpha, seq))| (id.clone(), (tex.clone(), *alpha, *seq)))
            .collect();
        let mut log = std::mem::take(&mut self.image_log);
        let before = log.len();
        log.retain(|op| {
            let target = op.target.as_ref().unwrap_or(&op.source);

            let Some(node) = self.nodes.get(target) else {
                return true;
            };
            if protected.contains(target) {
                return true;
            }
            !baked.get(target).is_some_and(|(tex, alpha, seq)| {
                *tex == node.layer.texture && *alpha == node.layer.alpha && op.seq <= *seq
            })
        });
        self.image_log = log;
        if self.image_log.len() != before {
            self.rebuild_log_indices();
        }
    }

    pub fn commit_baked(&self, failed_targets: &[Vec<u8>]) {
        let pending = std::mem::take(&mut *self.pending_baked.borrow_mut());
        let pending_copies = std::mem::take(&mut *self.pending_copies.borrow_mut());
        if pending.is_empty() && pending_copies.is_empty() {
            return;
        }
        let failed: BTreeSet<&[u8]> = failed_targets.iter().map(Vec::as_slice).collect();
        {
            let mut baked = self.baked_images.borrow_mut();
            for (target, entry) in pending {
                if failed.contains(target.as_bytes()) {
                    continue;
                }
                baked.insert(target, entry);
            }
        }
        {
            let mut baked = self.baked_copies.borrow_mut();
            for (id, dest) in pending_copies {
                if failed.contains(dest.as_bytes()) {
                    continue;
                }
                baked.insert(id);
            }
        }
    }

    pub fn discard_baked(&self) {
        self.pending_baked.borrow_mut().clear();
        self.pending_copies.borrow_mut().clear();
    }

    fn text_layout_now(&self) -> Option<TextLayoutFrame> {
        let layer = self.text_surface.layer.as_ref()?;
        if self.text_surface.glyphs.is_empty() {
            return None;
        }

        if !self.nodes.contains_key(layer) {
            return None;
        }
        let rev = self.text_surface.rev;
        if let Some((cached_rev, cached)) = self.text_layout_cache.borrow().as_ref() {
            if *cached_rev == rev {
                return Some(cached.clone());
            }
        }
        let frame = TextLayoutFrame {
            target: Some(layer.clone()),
            origin: (0, 0),
            style: self.style.clone(),
            glyphs: self.text_surface.glyphs.clone(),
            line_height: self.style.line_height(),
            chars: self.text_surface.glyphs.len(),
            flags_source: TextFlagsSource::TextFlag,
        };
        *self.text_layout_cache.borrow_mut() = Some((rev, frame.clone()));
        Some(frame)
    }

    fn text_draws_now(&self) -> std::sync::Arc<[crate::text::TextDraw]> {
        if let Some((rev, cached)) = self.text_draws_cache.borrow().as_ref() {
            if *rev == self.text_draws_rev {
                return std::sync::Arc::clone(cached);
            }
        }
        let draws: std::sync::Arc<[crate::text::TextDraw]> = self
            .text_draws
            .values()
            .flat_map(|t| t.draws.iter().cloned())
            .collect::<Vec<_>>()
            .into();
        *self.text_draws_cache.borrow_mut() =
            Some((self.text_draws_rev, std::sync::Arc::clone(&draws)));
        draws
    }

    fn bump_text_draws(&mut self) {
        self.text_draws_rev = self.text_draws_rev.wrapping_add(1);
    }

    fn text_revisions_now(&self) -> BTreeMap<LayerId, u64> {
        self.text_draws
            .iter()
            .map(|(id, t)| (id.clone(), t.revision))
            .collect()
    }

    #[cfg(feature = "capture-probe")]
    pub fn watch_screen_copy(&self, dest: LayerId) {
        self.screen_probe.replace(Some((dest, None)));
    }

    #[cfg(feature = "capture-probe")]
    pub fn take_screen_copy(&self) -> Option<crate::FrozenSurface> {
        self.screen_probe.take()?.1
    }

    pub fn screen_snapshot_requests(&self) -> u64 {
        self.screen_snapshot_requests
    }

    #[must_use]
    pub fn screen_contract_key_builds(&self) -> u64 {
        self.screen_contract_key_builds.get()
    }

    #[must_use]
    pub fn screen_contract_key_cache_hits(&self) -> u64 {
        self.screen_contract_key_cache_hits.get()
    }

    fn capture_screen_snapshot(&mut self) -> Option<std::sync::Arc<crate::frame::ScreenSnapshot>> {
        self.screen_snapshot_requests += 1;
        let mut passes = Vec::new();
        let mut emitted_groups = rustc_hash::FxHashSet::default();
        let produced = self.surface_producers();
        let mut probe = ProbeCache::default();
        self.build_group_passes(&mut passes, &mut emitted_groups, &produced, &mut probe);
        let mut screen_ops = Vec::new();
        if self.windows.get(&0).is_none_or(|w| w.visible) {
            let main = self
                .windows
                .get(&0)
                .and_then(|w| w.layer_set.as_ref())
                .unwrap_or(&self.config.main_layer_set);
            if self.nodes.get(main).is_some_and(|n| n.layer.is_group()) {
                self.emit_children_ops(
                    main,
                    &mut screen_ops,
                    &emitted_groups,
                    &produced,
                    &mut probe,
                );
            } else {
                self.emit_node_ops(
                    main,
                    &mut screen_ops,
                    &emitted_groups,
                    &produced,
                    &mut probe,
                );
            }
        }
        passes.push(Pass {
            target: PassTarget::Screen,
            ops: screen_ops,
            clear: Some(self.config.clear),
        });

        let text_draws = self.text_draws_now();
        let text_revisions = self.text_revisions_now();
        let text_layout = self.text_layout_now();
        let contract_key = self.cached_screen_contract_key();
        if self.last_screen_key.get() == Some(contract_key) {
            return None;
        }
        if let Some((cached_key, cached)) = &self.last_screen_capture {
            if *cached_key == contract_key {
                return Some(std::sync::Arc::clone(cached));
            }
        }
        let layers = self.nodes.values().map(|n| Arc::clone(&n.layer)).collect();

        let mut snapshot_textures = BTreeSet::new();
        let mut add = |texture: &TextureRef| {
            if let TextureRef::Snapshot(id) = texture {
                snapshot_textures.insert(*id);
            }
        };
        for pass in &passes {
            for op in &pass.ops {
                match op {
                    Op::Layer(layer) => add(&layer.texture),
                    Op::Group(group) => add(&group.layer.texture),
                    Op::Transition(t) => {
                        add(&t.from);
                        if let Some(to) = &t.to {
                            add(to);
                        }
                    }
                    Op::Mask(mask) => add(&mask.layer.texture),
                    Op::Copy(_) | Op::Image(_) => {}
                }
            }
        }

        let mut layer_ids: BTreeSet<LayerId> = BTreeSet::new();
        for pass in &passes {
            if let PassTarget::Offscreen(id) = &pass.target {
                layer_ids.insert(id.clone());
            }
            for op in &pass.ops {
                Self::for_each_op_layer(op, |id| {
                    layer_ids.insert(id.clone());
                });
            }
        }
        for draw in text_draws.iter() {
            layer_ids.insert(draw.target.clone());
        }
        if let Some(target) = text_layout.as_ref().and_then(|l| l.target.clone()) {
            layer_ids.insert(target);
        }
        Some(std::sync::Arc::new(crate::frame::ScreenSnapshot {
            layers,
            passes,
            text_draws,
            text_revisions,
            text_layout,
            snapshot_textures,
            layer_ids,
            contract_key,
            frame: self.frame,
        }))
    }

    fn cached_screen_contract_key(&self) -> u64 {
        let epoch = self.screen_contract_epoch.get();
        if let Some((cached_epoch, key)) = *self.screen_contract_cache.borrow() {
            if cached_epoch == epoch {
                self.screen_contract_key_cache_hits
                    .set(self.screen_contract_key_cache_hits.get() + 1);
                return key;
            }
        }
        self.screen_contract_key_builds
            .set(self.screen_contract_key_builds.get() + 1);
        let key = epoch;
        self.screen_contract_cache.replace(Some((epoch, key)));
        key
    }

    fn snapshot_texture_ids(&self) -> BTreeSet<CopyId> {
        self.screen_snapshots
            .values()
            .filter(|snap| snap.frame.saturating_add(1) >= self.frame)
            .flat_map(|snap| snap.snapshot_textures.iter().copied())
            .collect()
    }

    pub fn query_info(&self, command: &str, args: &[ArgValue]) -> Result<Value, Diag> {
        self.query_info_with(command, args, None)
    }

    pub fn query_info_with(
        &self,
        command: &str,
        args: &[ArgValue],
        sampler: Option<&mut dyn TextureSampler>,
    ) -> Result<Value, Diag> {
        match command {
            "CGINFO" => self.query_cginfo(args, sampler),
            "FONTINFO" => self.query_fontinfo(args),
            "WINDOWINFO" => self.query_windowinfo(args),
            "YMVINFO" => self.query_ymvinfo(args),
            other => Err(error::unimplemented(
                error::code::INFO_UNSUPPORTED,
                format!("unknown INFO command `{other}`"),
            )),
        }
    }

    fn query_ymvinfo(&self, args: &[ArgValue]) -> Result<Value, Diag> {
        let resolved = self.params.resolve("YMVINFO", args);
        let mut id: Option<Vec<u8>> = None;
        let mut idno: Option<i64> = None;
        let mut flags: BTreeMap<&str, i64> = BTreeMap::new();
        for r in resolved {
            match r.name {
                Some("ID") => match r.value {
                    Value::Str(b) => id = Some(b.clone()),
                    _ => return Err(arg_type_diag("YMVINFO", "ID", "string")),
                },
                Some("IDNO") => match int_arg(r.value) {
                    Some(n) => idno = Some(n),
                    None => return Err(arg_type_diag("YMVINFO", "IDNO", "integer")),
                },

                Some("LET") => {}
                Some(name) => {
                    let Some(v) = int_arg(r.value) else {
                        return Err(arg_type_diag("YMVINFO", name, "integer"));
                    };
                    if v != 0 {
                        flags.insert(name, v);
                    }
                }
                None => {
                    return Err(error::unimplemented(
                        error::code::ARG_MISSING,
                        format!("YMVINFO slot {} is not in the ysc argument table", r.slot),
                    ));
                }
            }
        }

        let flag = ["NUM", "SX", "SY", "FPS"]
            .into_iter()
            .find(|name| flags.contains_key(name));
        let Some(flag) = flag else {
            return Err(error::unimplemented(
                error::code::INFO_MULTI,
                "YMVINFO given no query field",
            ));
        };
        let Some(id) = id else {
            return Err(error::recoverable(
                error::code::ARG_MISSING,
                "YMVINFO missing ID",
            ));
        };

        let value = self
            .nodes
            .get(&path::normalize(&id, idno, false).path)
            .and_then(|n| n.layer.movie.as_ref())
            .map_or(0i64, |m| match flag {
                "NUM" => i64::from(m.info.frames),
                "SX" => i64::from(m.info.width),
                "SY" => i64::from(m.info.height),
                _ => i64::from(m.info.fps),
            });
        Ok(Value::Int(value))
    }

    fn query_cginfo(
        &self,
        args: &[ArgValue],
        sampler: Option<&mut dyn TextureSampler>,
    ) -> Result<Value, Diag> {
        let resolved = self.params.resolve("CGINFO", args);

        let mut id: Option<&[u8]> = None;
        let mut idno: Option<i64> = None;

        let mut flags: u64 = 0;

        let mut set: Option<i64> = None;
        let mut set2: Option<i64> = None;
        for r in resolved {
            match r.name {
                Some("ID") => match r.value {
                    Value::Str(b) => id = Some(b.as_slice()),
                    _ => return Err(arg_type_diag("CGINFO", "ID", "string")),
                },
                Some("IDNO") => match int_arg(r.value) {
                    Some(n) => idno = Some(n),
                    None => return Err(arg_type_diag("CGINFO", "IDNO", "integer")),
                },

                Some("NO") if self.idno_alias => match int_arg(r.value) {
                    Some(n) => idno = Some(n),
                    None => return Err(arg_type_diag("CGINFO", "NO", "integer")),
                },
                Some("LET") => {}
                Some("SET") => {
                    set = Some(
                        int_arg(r.value)
                            .ok_or_else(|| arg_type_diag("CGINFO", "SET", "integer"))?,
                    );
                }
                Some("SET2") => {
                    set2 = Some(
                        int_arg(r.value)
                            .ok_or_else(|| arg_type_diag("CGINFO", "SET2", "integer"))?,
                    );
                }
                Some(name) => {
                    let Some(v) = int_arg(r.value) else {
                        return Err(arg_type_diag("CGINFO", name, "integer"));
                    };
                    if v != 0 || matches!(name, "ONMOUSE" | "ONMOUSE2" | "ONMOUSE3") {
                        if let Some(pos) = CGINFO_FLAG_ORDER.iter().position(|f| *f == name) {
                            flags |= 1u64 << pos;
                        }
                    }
                }
                None => {
                    return Err(error::unimplemented(
                        error::code::ARG_MISSING,
                        format!("CGINFO slot {} is not in the ysc argument table", r.slot),
                    ));
                }
            }
        }

        let Some(flag) = CGINFO_FLAG_ORDER
            .iter()
            .enumerate()
            .find(|(i, _)| flags & (1u64 << i) != 0)
            .map(|(_, f)| *f)
        else {
            return Err(error::unimplemented(
                error::code::INFO_MULTI,
                "CGINFO given no query field",
            ));
        };
        let Some(id) = id else {
            return Err(error::recoverable(
                error::code::ARG_MISSING,
                "CGINFO missing ID",
            ));
        };
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        path::normalize_into(id, idno, id.ends_with(b"/"), &mut path_buf);
        if flag == "EXIST" {
            return Ok(Value::Int(i64::from(
                self.nodes.contains_key(path_buf.as_slice()),
            )));
        }
        let Some(node) = self.nodes.get(path_buf.as_slice()) else {
            return Ok(Value::Int(0));
        };
        let layer = &node.layer;
        Ok(match flag {
            "E" => Value::Int(i64::from(layer.visible)),
            "A" => Value::Int(i64::from(layer.alpha)),

            "X" => Value::Int(layer.transform.x.round() as i64),
            "Y" => Value::Int(layer.transform.y.round() as i64),

            "FX" => Value::Int((layer.transform.x * 100.0).round() as i64),
            "FY" => Value::Int((layer.transform.y * 100.0).round() as i64),

            "FBX" => Value::Int(layer.transform.affine.bx.round() as i64),
            "FBY" => Value::Int(layer.transform.affine.by.round() as i64),
            "FEX" => Value::Int(layer.transform.affine.ex.round() as i64),
            "FEY" => Value::Int(layer.transform.affine.ey.round() as i64),
            "FEZ" => Value::Int(layer.transform.affine.ez.round() as i64),
            "Z" => Value::Int(layer.z),
            "MODE" => Value::Int(i64::from(layer.blend.code())),

            "LINT" | "LINT2" if self.config.button_number_info => Value::Int(
                layer
                    .extra
                    .get(flag)
                    .and_then(EngineValue::as_int)
                    .unwrap_or(0),
            ),
            "T" => Value::Int(i64::from(layer.transition.as_ref().map_or(256, |t| t.t))),
            "TA" => Value::Int(i64::from(layer.transition.as_ref().map_or(0, |t| t.ta))),
            "TID" => Value::Str(
                layer
                    .transition
                    .as_ref()
                    .and_then(|t| t.tid_raw.clone())
                    .unwrap_or_default(),
            ),
            "MFILE" => Value::Str(match &layer.texture {
                TextureRef::Asset(key) => key.clone(),
                TextureRef::Snapshot(id) => match self.frozen_surface(*id) {
                    Some(surface) => surface
                        .source_file()
                        .map_or_else(Vec::new, |file| file.to_vec()),
                    None => self.snapshot_files.get(id).cloned().unwrap_or_default(),
                },
                _ => Vec::new(),
            }),
            "SX" | "SY" => Value::Int(self.query_layer_size(layer, flag == "SX")?),

            "TEX" => Value::Int(match layer.kind {
                LayerKind::Image { .. } => 1,
                LayerKind::Group { .. } => 2,
            }),

            "ONMOUSE" | "ONMOUSE2" | "ONMOUSE3" | "COLOR" => {
                let sampler = sampler.ok_or_else(|| {
                    error::unimplemented(
                        error::code::INFO_UNSUPPORTED,
                        format!(
                            "CGINFO[{flag}] needs a texture sampler (not injected by the host)"
                        ),
                    )
                })?;

                let (sx, sy) = if flag == "COLOR" {
                    let sx = set.unwrap_or(0);

                    let sy = set2.unwrap_or(0);

                    (Some(sx), Some(sy))
                } else {
                    (set, set2)
                };
                let out = self.query_onmouse(layer, flag, sx, sy, sampler);
                out?
            }
            other => {
                return Err(error::unimplemented(
                    error::code::INFO_UNSUPPORTED,
                    format!("CGINFO[{other}] needs pixel/unclassified semantics; not evidenced"),
                ));
            }
        })
    }

    fn query_onmouse(
        &self,
        layer: &Layer,
        flag: &str,
        set: Option<i64>,
        set2: Option<i64>,
        sampler: &mut dyn TextureSampler,
    ) -> Result<Value, Diag> {
        if matches!(layer.kind, LayerKind::Group { .. }) {
            return Err(error::unimplemented(
                error::code::INFO_UNSUPPORTED,
                "CGINFO[ONMOUSE*] queries a layer group; groups have no single surface; not evidenced",
            ));
        }

        let snapshot = match &layer.texture {
            TextureRef::Snapshot(id) => Some(*id),
            _ => None,
        };
        let snapshot_file = snapshot.and_then(|id| self.snapshot_files.get(&id));
        let asset_snapshot = snapshot_file.is_some();
        let texture = match snapshot_file {
            Some(key) => TextureRef::Asset(key.clone()),
            None => layer.texture.clone(),
        };
        let fill;
        let frozen = match &texture {
            TextureRef::Snapshot(id) => self.frozen_surface(*id),
            TextureRef::Asset(key) => {
                fill = self
                    .resident_assets
                    .freeze(key)
                    .map(crate::FrozenSurface::Asset)
                    .or_else(|| {
                        if !self.resident_assets.is_missing(key) {
                            return None;
                        }
                        crate::FrozenFill::new(
                            SizeU32 {
                                width: 1,
                                height: 1,
                            },
                            [128, 128, 128, 0],
                        )
                        .map(crate::FrozenSurface::Fill)
                    });
                fill.as_ref()
            }
            TextureRef::SolidBlack1x1 if layer.fill.is_some() => {
                fill = self.layer_surface(&layer.id);
                fill.as_ref()
            }
            _ => None,
        };
        let texture_size = frozen
            .map(crate::FrozenSurface::size)
            .or_else(|| sampler.size(&texture));

        let display = if let Some(id) = layer.display_rect {
            match self.snapshot_display_size(id) {
                Some(size) => Some(size),
                None => {
                    if self.snapshot_files.contains_key(&id) {
                        return Err(error::unimplemented(
                            error::code::INFO_ASSET_SIZE,
                            "CGINFO[ONMOUSE*/COLOR] source asset size of the COPY target snapshot was not injected",
                        ));
                    }
                    None
                }
            }
        } else {
            layer
                .image_size()
                .or_else(|| snapshot.and_then(|id| self.snapshot_sizes.get(&id).copied()))
                .or(texture_size)
                .or_else(|| match &texture {
                    TextureRef::Asset(key) => self.asset_sizes.get(key).copied(),
                    _ => None,
                })
        };
        let Some(display) = display else {
            if matches!(texture, TextureRef::Asset(_)) {
                return Err(error::unimplemented(
                    error::code::INFO_ASSET_SIZE,
                    "CGINFO[ONMOUSE*/COLOR] layer size unknown (asset header not injected)",
                ));
            }
            return Ok(Value::Int(-1));
        };
        if display.width == 0 || display.height == 0 {
            return Ok(Value::Int(-1));
        }
        let (mut mx, mut my) = self.pointer;
        if let Some(v) = set {
            mx = v;
        }
        if let Some(v) = set2 {
            my = v;
        }

        let (x0, y0) = if flag == "COLOR" {
            (0, 0)
        } else {
            let win_w = i64::from(self.config.viewport.width);
            let win_h = i64::from(self.config.viewport.height);
            if mx < 0 || my < 0 || mx >= win_w || my >= win_h {
                return Ok(Value::Int(-1));
            }
            let mut ax = layer.transform.x.floor() as i64;
            let mut ay = layer.transform.y.floor() as i64;
            let mut cur = self.nodes.get(&layer.id).and_then(|n| n.parent.as_ref());
            while let Some(pid) = cur {
                let Some(parent) = self.nodes.get(pid) else {
                    break;
                };
                if parent.parent.is_none() {
                    break;
                }
                ax += parent.layer.transform.x.floor() as i64;
                ay += parent.layer.transform.y.floor() as i64;
                cur = parent.parent.as_ref();
            }
            (ax, ay)
        };
        let lx = mx - x0;
        let ly = my - y0;
        if lx < 0 || ly < 0 || lx >= i64::from(display.width) || ly >= i64::from(display.height) {
            return Ok(Value::Int(-1));
        }

        let (tx, ty) = match (snapshot, asset_snapshot) {
            (Some(id), true) => {
                let region = self.snapshot_sizes.get(&id).copied().unwrap_or(display);
                let (ox, oy) = self.snapshot_origins.get(&id).copied().unwrap_or((0, 0));
                let tx = ox + lx * i64::from(region.width) / i64::from(display.width);
                let ty = oy + ly * i64::from(region.height) / i64::from(display.height);
                (tx, ty)
            }
            _ => match texture_size {
                Some(size) if size.width > 0 && size.height > 0 => {
                    let tx = lx * i64::from(size.width) / i64::from(display.width);
                    let ty = ly * i64::from(size.height) / i64::from(display.height);
                    (tx, ty)
                }
                _ => (lx, ly),
            },
        };
        let sampled = match frozen {
            Some(surface) => surface.pixel(tx, ty),
            None => sampler
                .sample(&texture, tx, ty)
                .or_else(|| matches!(texture, TextureRef::Asset(_)).then_some([128, 128, 128, 0])),
        };
        let Some(px) = sampled else {
            return Ok(Value::Int(-1));
        };
        let rgb = i64::from(px[2]) | (i64::from(px[1]) << 8) | (i64::from(px[0]) << 16);
        let result = match flag {
            "ONMOUSE2" => i64::from(px[3]),
            "ONMOUSE3" => i64::from((rgb as i32) | (i64::from(px[3]) as i32) << 24),

            _ => rgb,
        };
        Ok(Value::Int(result))
    }

    fn query_layer_size(&self, layer: &Layer, width: bool) -> Result<i64, Diag> {
        if let Some(s) = layer.group_size() {
            return Ok(i64::from(if width { s.width } else { s.height }));
        }
        if layer.is_group() {
            return Ok(0);
        }

        if let Some(id) = layer.display_rect {
            return match self.snapshot_display_size(id) {
                Some(size) => Ok(i64::from(if width { size.width } else { size.height })),
                None => {
                    if let Some(file) = self.snapshot_files.get(&id) {
                        Err(error::unimplemented(
                            error::code::INFO_ASSET_SIZE,
                            format!(
                                "source asset size of the COPY target snapshot not yet injected: {}",
                                String::from_utf8_lossy(file)
                            ),
                        ))
                    } else {
                        Ok(0)
                    }
                }
            };
        }
        if let Some(s) = layer.image_size() {
            return Ok(i64::from(if width { s.width } else { s.height }));
        }
        match &layer.texture {
            TextureRef::SolidBlack1x1 => Ok(1),

            TextureRef::None => Ok(0),

            TextureRef::Asset(key) => match self.asset_sizes.get(key) {
                // A failed FILE load leaves the image at the engine's 1x1 default: the
                // per-command replay's CGINFO SX/SY on missing assets answers 1 on the engine
                // where the port's injected 0x0 answered 0.
                Some(size) if size.width == 0 && size.height == 0 => Ok(1),
                Some(size) => Ok(i64::from(if width { size.width } else { size.height })),
                None => Err(error::unimplemented(
                    error::code::INFO_ASSET_SIZE,
                    format!(
                        "resource-map size not yet injected by the asset metadata provider (TODO DIV-GFX-024): {}",
                        String::from_utf8_lossy(key)
                    ),
                )),
            },
            TextureRef::Snapshot(id) => match self.snapshot_display_size(*id) {
                Some(size) => Ok(i64::from(if width { size.width } else { size.height })),

                None => Ok(0),
            },

            TextureRef::Movie { asset, .. } => match self.movie_metas.get(asset) {
                Some(info) => Ok(i64::from(if width { info.width } else { info.height })),
                None => Err(error::unimplemented(
                    error::code::INFO_ASSET_SIZE,
                    format!(
                        "movie metadata not yet injected (asset missing or not YSMV): {}",
                        display_key(asset)
                    ),
                )),
            },
            TextureRef::Offscreen(id) => {
                let Some(n) = self.nodes.get(id) else {
                    return Err(error::unimplemented(
                        error::code::INFO_MISSING,
                        format!("offscreen group `{}` does not exist", id.display()),
                    ));
                };
                let Some(s) = n.layer.group_size() else {
                    return Ok(0);
                };
                Ok(i64::from(if width { s.width } else { s.height }))
            }
        }
    }

    fn query_fontinfo(&self, args: &[ArgValue]) -> Result<Value, Diag> {
        let resolved = self.params.resolve("FONTINFO", args);
        let mut flags: BTreeMap<&str, i64> = BTreeMap::new();
        let mut no: Option<i64> = None;
        for r in resolved {
            match r.name {
                Some("LET") => {}
                Some("NO") => no = int_arg(r.value),
                Some(name) => {
                    let Some(v) = int_arg(r.value) else {
                        return Err(arg_type_diag("FONTINFO", name, "integer"));
                    };
                    if v != 0 {
                        flags.insert(name, v);
                    }
                }
                None => {
                    return Err(error::unimplemented(
                        error::code::ARG_MISSING,
                        format!("FONTINFO slot {} is not in the ysc argument table", r.slot),
                    ));
                }
            }
        }
        let Some((flag, _)) = single_flag(&flags, "FONTINFO")? else {
            return Err(error::unimplemented(
                error::code::INFO_MULTI,
                "FONTINFO given no query field",
            ));
        };
        Ok(match flag {
            "COLOR" => Value::Int(i64::from(self.style.color)),

            "COLOR2" => Value::Int(self.style.color2.map(i64::from).unwrap_or(-1)),
            "SX" => Value::Int(self.style.size_x),
            "SY" => Value::Int(self.style.size_y),

            "SIZE" => Value::Int(self.style.size_y),
            "BOLD" => Value::Int(i64::from(self.style.bold)),
            "ANTIALIASING" => Value::Int(i64::from(self.style.antialias)),
            "DRAWMODE" => Value::Int(self.style.draw_mode),

            "GRADATION" => Value::Int(self.style.gradation),
            "ROTATION" => Value::Int(self.style.rotation),
            "NAME" => {
                if let Some(n) = no {
                    let idx = if n >= 1 { (n - 1) as usize } else { usize::MAX };

                    return Ok(Value::Str(
                        self.font_families.get(idx).cloned().unwrap_or_default(),
                    ));
                }
                match &self.style.name {
                    Some(n)
                        if !n.is_empty() && !self.font_engine_families.iter().any(|f| f == n) =>
                    {
                        Value::Str(n.clone())
                    }

                    other => match &self.font_default_name {
                        Some(name) => Value::Str(name.clone()),
                        None => match other {
                            Some(n) => Value::Str(n.clone()),
                            None => {
                                return Err(error::unimplemented(
                                    error::code::INFO_UNSUPPORTED,
                                    "FONTINFO[NAME] no font name set; the system default name is not evidenced",
                                ));
                            }
                        },
                    },
                }
            }

            "NUM" => Value::Int(self.font_families.len() as i64),
            "LANG" => {
                let _ = no;
                Value::Int(0)
            }

            "PITCH" => Value::Int(0),
            other => {
                return Err(error::unimplemented(
                    error::code::INFO_UNSUPPORTED,
                    format!("FONTINFO[{other}] semantics not evidenced"),
                ));
            }
        })
    }

    fn query_windowinfo(&self, args: &[ArgValue]) -> Result<Value, Diag> {
        let resolved = self.params.resolve("WINDOWINFO", args);
        let mut flags: BTreeMap<&str, i64> = BTreeMap::new();
        let mut no: Option<i64> = None;
        for r in resolved {
            match r.name {
                Some("LET") => {}
                Some("NO") => no = int_arg(r.value),
                Some(name) => {
                    let Some(v) = int_arg(r.value) else {
                        return Err(arg_type_diag("WINDOWINFO", name, "integer"));
                    };
                    if v != 0 {
                        flags.insert(name, v);
                    }
                }
                None => {
                    return Err(error::unimplemented(
                        error::code::ARG_MISSING,
                        format!(
                            "WINDOWINFO slot {} is not in the ysc argument table",
                            r.slot
                        ),
                    ));
                }
            }
        }
        let Some((flag, _)) = single_flag(&flags, "WINDOWINFO")? else {
            return Err(error::unimplemented(
                error::code::INFO_MULTI,
                "WINDOWINFO given no query field",
            ));
        };

        let no = no.unwrap_or(0);

        if !(0..=3).contains(&no) {
            return Err(error::unimplemented(
                error::code::INFO_UNSUPPORTED,
                format!("WINDOWINFO[NO={no}] outside the manual's 0..3"),
            ));
        }
        let window = self.windows.get(&(no as u8));
        if flag == "EXIST" {
            return Ok(Value::Int(i64::from(window.is_some())));
        }
        let Some(window) = window else {
            return Ok(match flag {
                "CAPTION" => Value::Str(Vec::new()),
                "A" | "E" | "X" | "Y" | "SX" | "SY" | "WSX" | "WSY" | "DISPLAYNO"
                | "FULLSCREEN" | "FULLSCREEN2" | "FULLSCREENBUTTON" | "MINIMIZE" | "CLOSEMODE"
                | "MAXMODE" | "MINMODE" | "ACTIVE" => Value::Int(0),
                other => {
                    return Err(error::unimplemented(
                        error::code::INFO_UNSUPPORTED,
                        format!(
                            "WINDOWINFO[{other}] semantics not evidenced (beyond host window state)"
                        ),
                    ));
                }
            });
        };
        Ok(match flag {
            "A" => Value::Int(i64::from(window.alpha)),
            "E" => Value::Int(i64::from(window.visible)),
            "X" => Value::Int(window.x),
            "Y" => Value::Int(window.y),
            "SX" => Value::Int(i64::from(
                window.size.map_or(self.config.viewport.width, |s| s.width),
            )),
            "SY" => Value::Int(i64::from(
                window
                    .size
                    .map_or(self.config.viewport.height, |s| s.height),
            )),

            "WSX" => Value::Int(i64::from(window.outer_size.map_or(
                window.size.map_or(self.config.viewport.width, |s| s.width),
                |s| s.width,
            ))),
            "WSY" => Value::Int(i64::from(
                window.outer_size.map_or(
                    window
                        .size
                        .map_or(self.config.viewport.height, |s| s.height),
                    |s| s.height,
                ),
            )),

            "DISPLAYNO" => Value::Int(window.display_no),

            "FULLSCREEN" => Value::Int(window.fullscreen),
            "FULLSCREEN2" | "FULLSCREENBUTTON" => Value::Int(window.fullscreen_button),

            "MINIMIZE" => Value::Int(i64::from(window.minimized)),

            "CLOSEMODE" => Value::Int(window.close_mode),

            "MAXMODE" => Value::Int(window.max_mode),
            "MINMODE" => Value::Int(window.min_mode),

            "CAPTION" => Value::Str(window.caption.clone()),

            "ACTIVE" => Value::Int(1),
            other => {
                return Err(error::unimplemented(
                    error::code::INFO_UNSUPPORTED,
                    format!(
                        "WINDOWINFO[{other}] semantics not evidenced (beyond host window state)"
                    ),
                ));
            }
        })
    }

    fn dispatch_menu(&mut self, name: &str, args: &[ArgValue]) {
        match name {
            "MENU" => {
                let mut id: Option<Vec<u8>> = None;
                let mut entry = MenuEntry::default();
                for a in args {
                    let Some(pname) = self.menu_names.get(usize::from(a.slot)).cloned().flatten() else {
                        self.arg_slot_missing("MENU", a.slot);
                        continue;
                    };
                    match &*pname {
                        "ID" => match &a.value {
                            Value::Str(bytes) => id = Some(bytes.clone()),
                            other => self.arg_type("MENU", &pname, "string", other),
                        },
                        "NAME" => match &a.value {
                            Value::Str(bytes) => entry.name = Some(bytes.clone()),
                            other => self.arg_type("MENU", &pname, "string", other),
                        },
                        "E" => entry.enabled = int_arg(&a.value),
                        "A" => entry.alpha = int_arg(&a.value),
                        "Z" => entry.z = int_arg(&a.value),
                        "CHECK" => entry.check = int_arg(&a.value),
                        "CODE" => entry.code = int_arg(&a.value),
                        other => self.push_diag(
                            "MENU",
                            error::unimplemented(
                                error::code::PARAM_NONVISUAL,
                                format!("MENU argument `{other}` is unclassified"),
                            ),
                        ),
                    }
                }
                let Some(id) = id else {
                    self.push_diag("MENU", error::recoverable(error::code::ARG_MISSING, "MENU missing ID"));
                    return;
                };

                let slot = self.menu.entry(id).or_default();
                if entry.name.is_some() {
                    slot.name = entry.name;
                }
                if entry.enabled.is_some() {
                    slot.enabled = entry.enabled;
                }
                if entry.alpha.is_some() {
                    slot.alpha = entry.alpha;
                }
                if entry.z.is_some() {
                    slot.z = entry.z;
                }
                if entry.check.is_some() {
                    slot.check = entry.check;
                }
                if entry.code.is_some() {
                    slot.code = entry.code;
                }
            }
            "MENUEND" => {
                for a in args {
                    let Some(pname) = self.menu_names.get(usize::from(a.slot)).cloned().flatten() else {
                        continue;
                    };
                    if &*pname == "ID" {
                        if let Value::Str(bytes) = &a.value {
                            self.menu.remove(bytes);
                        }
                    }
                }
            }
            other => self.push_diag(
                other,
                error::unimplemented(
                    error::code::COMMAND_UNIMPLEMENTED,
                    "menu domain commands are not wired (MENU* beyond MENU/MENUEND has no host state machine yet)",
                ),
            ),
        }
    }

    fn dispatch(&mut self, name: &str, args: &[ArgValue]) {
        match name {
            "CG" => self.apply_cg(args),
            "CGACT" => self.apply_cgact(args),
            "CGEND" => self.apply_cgend(args),
            "FONT" => self.apply_font(args),

            "CGINFO" | "FONTINFO" => {}
            other => {
                if !self.params.known(other) {
                    self.push_diag(
                        other,
                        error::unimplemented(
                            error::code::COMMAND_UNKNOWN,
                            format!("command `{other}` is not in the project's ysc table; argument names cannot be resolved"),
                        ),
                    );
                    return;
                }
                self.push_diag(
                    other,
                    error::unimplemented(
                        error::code::COMMAND_UNIMPLEMENTED,
                        "graphics domain command not wired (unused by the first screen)",
                    ),
                );
            }
        }
    }

    fn dispatch_window(&mut self, name: &str, args: &[ArgValue]) {
        match name {
            "WINDOW" => self.apply_window(args),
            "WINDOWEND" => self.apply_windowend(args),

            "WINDOWINFO" => {}
            other => {
                if !self.params.known(other) {
                    self.push_diag(
                        other,
                        error::unimplemented(
                            error::code::COMMAND_UNKNOWN,
                            format!(
                                "window domain command `{other}` is not in the project's ysc table"
                            ),
                        ),
                    );
                    return;
                }
                self.push_diag(
                    other,
                    error::unimplemented(
                        error::code::COMMAND_UNIMPLEMENTED,
                        "window domain command not wired",
                    ),
                );
            }
        }
    }

    fn dispatch_movie(&mut self, name: &str, args: &[ArgValue]) {
        match name {
            "YMV" => self.apply_ymv(args),
            "YMVEND" => self.apply_ymvend(args),
            "YMVINFO" => {}

            "MOVIE" | "MOVIEEND" | "MOVIEINFO" => {}
            other => {
                if !self.params.known(other) {
                    self.push_diag(
                        other,
                        error::unimplemented(
                            error::code::COMMAND_UNKNOWN,
                            format!(
                                "movie domain command `{other}` is not in the project's ysc table"
                            ),
                        ),
                    );
                    return;
                }
                self.push_diag(
                    other,
                    error::unimplemented(
                        error::code::COMMAND_UNIMPLEMENTED,
                        "movie domain command not wired",
                    ),
                );
            }
        }
    }

    fn movie_layer(
        &mut self,
        command: &str,
        args: &[ArgValue],
    ) -> Option<(LayerId, Vec<(String, Value)>)> {
        let mut id: Option<Vec<u8>> = None;
        let mut idno: Option<i64> = None;
        let mut rest: Vec<(String, Value)> = Vec::new();
        for r in self.resolved_owned(command, args) {
            match r.name.as_deref() {
                Some("ID") => match &r.value {
                    Value::Str(b) => id = Some(b.clone()),
                    _ => self.arg_type(command, "ID", "string", &r.value),
                },
                Some("IDNO") => match int_arg(&r.value) {
                    Some(n) => idno = Some(n),
                    None => self.arg_type(command, "IDNO", "integer", &r.value),
                },
                Some(name) => rest.push((name.to_string(), r.value.clone())),
                None => self.arg_slot_missing(command, r.slot),
            }
        }
        let Some(id) = id else {
            self.push_diag(
                command,
                error::recoverable(
                    error::code::ARG_MISSING,
                    format!("{command} missing ID (cannot locate the layer)"),
                ),
            );
            return None;
        };
        Some((path::normalize(&id, idno, false).path, rest))
    }

    fn movie_value(
        &mut self,
        command: &str,
        rest: &[(String, Value)],
        name: &str,
        want_str: bool,
    ) -> Option<Value> {
        let Some((_, value)) = rest.iter().find(|(n, _)| n == name) else {
            return None;
        };
        if want_str && !matches!(value, Value::Str(_)) {
            self.arg_type(command, name, "string", value);
            return None;
        }
        if !want_str && int_arg(value).is_none() {
            self.arg_type(command, name, "integer", value);
            return None;
        }
        Some(value.clone())
    }

    fn reset_movie_surface(&mut self, path: &LayerId) {
        self.prune_copy_log(|c| c.dest == *path);
        self.image_log
            .retain(|i| i.source != *path && i.target.as_ref() != Some(path));
        self.baked_images.borrow_mut().remove(path);
        self.clear_layer_texts(path);
        self.invalidate_frame();
    }

    fn apply_ymv(&mut self, args: &[ArgValue]) {
        let Some((path, rest)) = self.movie_layer("YMV", args) else {
            return;
        };

        let file = match self.movie_value("YMV", &rest, "FILE", true) {
            Some(Value::Str(b)) if !b.is_empty() => Some(b),
            _ => None,
        };
        let frame = self
            .movie_value("YMV", &rest, "FRAME", false)
            .as_ref()
            .and_then(int_arg);
        if !self.nodes.contains_key(&path) {
            self.push_diag(
                "YMV",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!("YMV target layer `{}` does not exist", path.display()),
                ),
            );
            return;
        }

        if let Some(asset) = file {
            let Some(info) = self.movie_metas.get(&asset).copied() else {
                self.push_diag(
                    "YMV",
                    error::recoverable(
                        error::code::TEXTURE_MISSING,
                        format!(
                            "YMV movie `{}` metadata not injected (asset missing or not YSMV)",
                            LayerId::new(asset.clone()).display()
                        ),
                    ),
                );
                return;
            };

            let frame_idx = clamp_frame(frame.unwrap_or(0), info.frames);

            let node = self.nodes.get_mut(&path).expect("layer checked above");
            let layer = Arc::make_mut(&mut node.layer);
            layer.movie = Some(MovieState {
                asset: asset.clone(),
                info,
                frame: frame_idx,
            });
            layer.texture = TextureRef::Movie {
                asset,
                frame: frame_idx,
            };
            layer.fill = None;

            layer.display_rect = None;
            layer.alpha_aware = info.has_alpha;
            layer.reset_status();
            self.reset_movie_surface(&path);
            return;
        }

        let Some(frame) = frame else {
            return;
        };
        let Some(node) = self.nodes.get_mut(&path) else {
            return;
        };

        if node.layer.movie.is_none() {
            return;
        }
        let (idx, asset, has_alpha) = {
            let layer = Arc::make_mut(&mut node.layer);
            let Some(movie) = layer.movie.as_mut() else {
                return;
            };
            let idx = clamp_frame(frame, movie.info.frames);
            movie.frame = idx;
            (idx, movie.asset.clone(), movie.info.has_alpha)
        };
        let layer = Arc::make_mut(&mut node.layer);
        layer.texture = TextureRef::Movie { asset, frame: idx };
        layer.fill = None;
        layer.display_rect = None;
        layer.alpha_aware = has_alpha;
        self.reset_movie_surface(&path);
    }

    fn apply_ymvend(&mut self, args: &[ArgValue]) {
        let Some((path, _rest)) = self.movie_layer("YMVEND", args) else {
            return;
        };
        let Some(node) = self.nodes.get_mut(&path) else {
            self.push_diag(
                "YMVEND",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!("YMVEND target layer `{}` does not exist", path.display()),
                ),
            );
            return;
        };
        if node.layer.movie.is_none() {
            return;
        }

        let layer = Arc::make_mut(&mut node.layer);
        layer.movie.take();
        layer.texture = TextureRef::None;
        layer.fill = None;
        layer.display_rect = None;
        layer.reset_status();
        self.reset_movie_surface(&path);
    }

    fn apply_window(&mut self, args: &[ArgValue]) {
        let resolved = self.resolved_owned("WINDOW", args);
        let mut no: Option<i64> = None;
        let mut cgid: Option<Vec<u8>> = None;
        let mut caption: Option<Vec<u8>> = None;
        let mut e: Option<i64> = None;
        let mut a: Option<i64> = None;
        let mut x: Option<i64> = None;
        let mut y: Option<i64> = None;
        let mut sx: Option<i64> = None;
        let mut sy: Option<i64> = None;
        let mut z: Option<i64> = None;
        let mut fullscreen: Option<i64> = None;
        let mut fullscreen_button: Option<i64> = None;
        let mut max_mode: Option<i64> = None;
        let mut min_mode: Option<i64> = None;
        let mut wsx: Option<i64> = None;
        let mut wsy: Option<i64> = None;
        let mut minimized: Option<i64> = None;
        let mut close_mode: Option<i64> = None;
        let mut unknown: Vec<String> = Vec::new();
        for r in resolved {
            let Some(name) = r.name.as_deref() else {
                self.arg_slot_missing("WINDOW", r.slot);
                continue;
            };
            match name {
                "NO" => match int_arg(&r.value) {
                    Some(n) => no = Some(n),
                    None => self.arg_type("WINDOW", name, "integer", &r.value),
                },
                "CGID" => match &r.value {
                    Value::Str(b) => cgid = Some(b.clone()),
                    _ => self.arg_type("WINDOW", name, "string", &r.value),
                },
                "E" => match int_arg(&r.value) {
                    Some(n) => e = Some(n),
                    None => self.arg_type("WINDOW", name, "integer", &r.value),
                },
                "A" => match int_arg(&r.value) {
                    Some(n) => a = Some(n),
                    None => self.arg_type("WINDOW", name, "integer", &r.value),
                },
                "X" => x = int_arg(&r.value),
                "Y" => y = int_arg(&r.value),
                "SX" => sx = int_arg(&r.value),
                "SY" => sy = int_arg(&r.value),
                "Z" => z = int_arg(&r.value),

                "CAPTION" => match &r.value {
                    Value::Str(b) => {
                        caption = Some(if b.is_empty() {
                            b" ".to_vec()
                        } else {
                            b.clone()
                        });
                    }
                    _ => self.arg_type("WINDOW", name, "string", &r.value),
                },
                "FULLSCREEN" => fullscreen = int_arg(&r.value),
                "FULLSCREENBUTTON" => fullscreen_button = int_arg(&r.value),

                "MINIMIZE" => minimized = int_arg(&r.value),

                "CLOSEMODE" => close_mode = int_arg(&r.value),

                "ACTIVE" => {}

                "MAXMODE" => max_mode = int_arg(&r.value),
                "MINMODE" => min_mode = int_arg(&r.value),

                "WSX" => wsx = int_arg(&r.value),
                "WSY" => wsy = int_arg(&r.value),
                "FLASH" | "FLASHTIME" | "MENUID" | "REGIONID" | "DRAGID" | "RESIZE"
                | "MAXIMIZE" => {}
                other => unknown.push(other.to_string()),
            }
        }
        let no = no.unwrap_or(0);
        if !(0..=3).contains(&no) {
            self.push_diag(
                "WINDOW",
                error::recoverable(
                    error::code::WINDOW_UNSUPPORTED,
                    format!("WINDOW[NO={no}] outside the manual's 0..3"),
                ),
            );
            return;
        }
        if !unknown.is_empty() {
            let detail = format!("unclassified window argument: {}", unknown.join(","));
            self.push_diag(
                "WINDOW",
                error::unimplemented(error::code::WINDOW_UNSUPPORTED, detail),
            );
        }
        let mut pending: Option<Diag> = None;
        let alpha = match a {
            Some(v) => match i16::try_from(v) {
                Ok(v) => Some(v),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[A={v}] exceeds the s16 storage range"),
                    ));
                    None
                }
            },
            None => None,
        };
        let sx_u32 = match sx {
            Some(w) => match u32::try_from(w) {
                Ok(w) => Some(w),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[SX={w}] exceeds u32"),
                    ));
                    None
                }
            },
            None => None,
        };
        let sy_u32 = match sy {
            Some(h) => match u32::try_from(h) {
                Ok(h) => Some(h),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[SY={h}] exceeds u32"),
                    ));
                    None
                }
            },
            None => None,
        };
        let wsx_u32 = match wsx {
            Some(w) => match u32::try_from(w) {
                Ok(w) => Some(w),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[WSX={w}] exceeds u32"),
                    ));
                    None
                }
            },
            None => None,
        };
        let wsy_u32 = match wsy {
            Some(h) => match u32::try_from(h) {
                Ok(h) => Some(h),
                Err(_) => {
                    pending = Some(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("WINDOW[WSY={h}] exceeds u32"),
                    ));
                    None
                }
            },
            None => None,
        };
        let is_new = !self.windows.contains_key(&(no as u8));
        let default_w = if is_new && no != 0 {
            128
        } else {
            self.config.viewport.width
        };
        let default_h = if is_new && no != 0 {
            128
        } else {
            self.config.viewport.height
        };
        let entry = self
            .windows
            .entry(no as u8)
            .or_insert_with(|| WindowState::new(no as u8, None));
        if is_new && no != 0 {
            entry.size = Some(SizeU32 {
                width: sx_u32.unwrap_or(128),
                height: sy_u32.unwrap_or(128),
            });
        } else if sx_u32.is_some() || sy_u32.is_some() {
            let cur = entry.size.unwrap_or(SizeU32 {
                width: default_w,
                height: default_h,
            });
            entry.size = Some(SizeU32 {
                width: sx_u32.unwrap_or(cur.width),
                height: sy_u32.unwrap_or(cur.height),
            });
        }
        if let Some(b) = cgid {
            entry.layer_set = if b.is_empty() {
                None
            } else {
                Some(path::normalize(&b, None, b.ends_with(b"/")).path)
            };
        }
        if let Some(b) = caption {
            entry.caption = b;
        }
        if let Some(v) = fullscreen {
            entry.fullscreen = v;
        }
        if let Some(v) = fullscreen_button {
            entry.fullscreen_button = v;
        }
        if let Some(v) = alpha {
            entry.alpha = v;
        }
        if let Some(v) = e {
            entry.visible = v != 0;
        }
        if let Some(v) = x {
            entry.x = v;
        }
        if let Some(v) = y {
            entry.y = v;
        }
        if let Some(v) = z {
            entry.z = v;
        }
        if let Some(v) = max_mode {
            entry.max_mode = v;
        }
        if let Some(v) = min_mode {
            entry.min_mode = v;
        }
        if wsx_u32.is_some() || wsy_u32.is_some() {
            let logical = entry.size.unwrap_or(SizeU32 {
                width: default_w,
                height: default_h,
            });
            let (cw, ch) = match (wsx_u32, wsy_u32) {
                (Some(w), Some(h)) => (w, h),
                (Some(w), None) => {
                    let h = if logical.width > 0 {
                        (u64::from(logical.height) * u64::from(w) / u64::from(logical.width)) as u32
                    } else {
                        logical.height
                    };
                    (w, h)
                }
                (None, Some(h)) => {
                    let w = if logical.height > 0 {
                        (u64::from(logical.width) * u64::from(h) / u64::from(logical.height)) as u32
                    } else {
                        logical.width
                    };
                    (w, h)
                }
                (None, None) => unreachable!(),
            };
            entry.outer_size = Some(SizeU32 {
                width: cw,
                height: ch,
            });
        }
        if let Some(v) = minimized {
            entry.minimized = v != 0;
        }
        if let Some(v) = close_mode {
            entry.close_mode = v;
        }

        self.windows_rev = self.windows_rev.wrapping_add(1);
        if let Some(d) = pending {
            self.push_diag("WINDOW", d);
        }
    }

    fn apply_windowend(&mut self, args: &[ArgValue]) {
        let resolved = self.resolved_owned("WINDOWEND", args);
        let mut no: Option<i64> = None;
        for r in resolved {
            let Some(name) = r.name.as_deref() else {
                self.arg_slot_missing("WINDOWEND", r.slot);
                continue;
            };
            if name == "NO" {
                no = int_arg(&r.value);
            }
        }
        let no = no.unwrap_or(0);
        if no == 0 {
            self.push_diag(
                "WINDOWEND",
                error::recoverable(
                    error::code::WINDOW_UNSUPPORTED,
                    "WINDOWEND cannot delete the main window (manual window/windowend.html)",
                ),
            );
            return;
        }
        if !(1..=3).contains(&no) {
            self.push_diag(
                "WINDOWEND",
                error::recoverable(
                    error::code::WINDOW_UNSUPPORTED,
                    format!("WINDOWEND[NO={no}] outside the manual's 1..3"),
                ),
            );
            return;
        }
        self.windows.remove(&(no as u8));
        self.windows_rev = self.windows_rev.wrapping_add(1);
    }

    fn apply_cg(&mut self, args: &[ArgValue]) {
        let probe = self.config.cg_timing;
        if !probe {
            return self.apply_cg_inner(args);
        }
        let t0 = std::time::Instant::now();
        self.apply_cg_inner(args);
        let after = (self.copy_log.len(), self.image_log.len(), self.nodes.len());
        let us = t0.elapsed().as_micros();

        if us >= 200 {
            self.push_diag(
                "CG",
                error::verbose(
                    error::code::PERF,
                    format!(
                        "[cg] slow cmd copy_log={} image_log={} nodes={}",
                        after.0, after.1, after.2
                    ),
                ),
            );
        }
    }

    pub(crate) fn apply_numbered_cg(&mut self, batch: yu_rt::event::NumberedCg<'_>) {
        let property = self
            .cg_names
            .get(usize::from(batch.slot))
            .and_then(Option::as_ref)
            .filter(|name| matches!(name.as_ref(), "LINT" | "LINT2") && !cg_file_trace())
            .cloned();
        let simple_prefix = !batch.prefix.is_empty()
            && !batch.prefix.starts_with(b":")
            && !batch.prefix.contains(&b'/')
            && !batch.suffix.contains(&b'/')
            && batch.suffix.last().is_some_and(u8::is_ascii_digit);
        let mut path = Vec::with_capacity(64);
        path.extend_from_slice(b":/W0/");
        let base = path.len();
        path.extend_from_slice(batch.prefix);
        let start = path.len();
        if !batch.names.is_empty() {
            self.frame = batch.frame;
        }
        let mut changed = false;
        for (i, name) in batch.names.iter().enumerate() {
            path.truncate(start);
            path.extend_from_slice(name);
            path.extend_from_slice(batch.suffix);
            let value = (i + 1) as i64;
            if let Some(property) = &property {
                if simple_prefix && !name.contains(&b'/') {
                    if let Some(node) = self
                        .nodes
                        .get_mut(path.as_slice())
                        .filter(|n| n.accepts_fast_cg(false))
                    {
                        changed |= matches!(node.set_number(property, value), FastCg::Changed);
                        continue;
                    }
                }
            }
            if changed {
                self.invalidate_frame();
                changed = false;
            }
            let arg = ArgValue::new(batch.slot, Value::Int(value));
            self.apply_cg_parts(
                &path[base..],
                None,
                &[arg],
                batch.frame,
                Some(batch.script),
                Some(batch.pc),
            );
        }
        if changed {
            self.invalidate_frame();
        }
    }

    pub fn apply_cg_parts(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        args: &[ArgValue],
        frame: u64,
        script: Option<u32>,
        pc: Option<u32>,
    ) {
        self.frame = frame;
        match self.try_apply_cg_fast(id, idno, args) {
            FastCg::NoOp => return,
            FastCg::Changed => {
                self.invalidate_frame();
                return;
            }
            FastCg::Miss => {}
        }
        self.invalidate_frame();
        self.cur_call = script.zip(pc);
        self.cur_call_cmd.clear();
        self.cur_call_cmd.push_str("CG");
        let mut params: smallvec::SmallVec<[(std::rc::Rc<str>, EngineValue, bool); 8]> =
            smallvec::SmallVec::new();
        let mut compound: smallvec::SmallVec<[(std::rc::Rc<str>, u8); 8]> =
            smallvec::SmallVec::new();
        for a in args {
            let Some(name) = self.cg_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CG", a.slot);
                continue;
            };
            if a.compound > 2 {
                compound.push((name.clone(), a.compound));
            }
            params.push((name, EngineValue::from_value(&a.value), a.offset));
        }
        self.apply_cg_resolved_with_compound(id, idno, &params, &compound);
        self.cur_call = None;
    }

    fn try_apply_cg_fast(&mut self, id: &[u8], idno: Option<i64>, args: &[ArgValue]) -> FastCg {
        if cg_file_trace() || args.iter().any(|arg| arg.compound > 2) {
            return FastCg::Miss;
        }
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        let is_dir = path::normalize_into(id, idno, id.ends_with(b"/"), &mut path_buf);
        let Some(node) = self.nodes.get_mut(path_buf.as_slice()) else {
            return FastCg::Miss;
        };
        if !node.accepts_fast_cg(is_dir) {
            return FastCg::Miss;
        }
        if let [arg] = args {
            if let Some(name) = self
                .cg_names
                .get(usize::from(arg.slot))
                .and_then(Option::as_ref)
            {
                if matches!(&**name, "LINT" | "LINT2") {
                    if let Value::Int(value) = arg.value {
                        return node.set_number(name, value);
                    }
                }
            }
        }
        let prev_alpha = node.layer.alpha;
        let prev_pending_visible = (node.layer.pending_visible, node.layer.pending_visible_dirty);
        let prev_pending_alpha = (node.layer.pending_alpha, node.layer.pending_alpha_dirty);
        let prev_x = node.layer.transform.x;
        let prev_y = node.layer.transform.y;
        let prev_z = node.layer.z;

        let mut pending_visible = prev_pending_visible;
        let mut pending_alpha = prev_pending_alpha;
        let mut x = prev_x;
        let mut y = prev_y;
        let mut z = prev_z;
        let mut has_z = false;

        for a in args {
            let Some(name) = self
                .cg_names
                .get(usize::from(a.slot))
                .and_then(Option::as_deref)
            else {
                return FastCg::Miss;
            };
            match name {
                "ID" | "IDNO" => {}
                "E" => {
                    let Some(n) = int_arg(&a.value) else {
                        return FastCg::Miss;
                    };
                    pending_visible = (n != 0, true);
                }
                "A" => {
                    let Some(n) = int_arg(&a.value) else {
                        return FastCg::Miss;
                    };
                    let base = if a.offset { i64::from(prev_alpha) } else { 0 };
                    pending_alpha = (base.saturating_add(n).clamp(0, 256) as i16, true);
                }
                "X" => {
                    let v = match &a.value {
                        Value::Int(i) => *i as f64,
                        Value::Float(f) => trunc_f64_to_i64(*f) as f64,
                        Value::Str(_) => return FastCg::Miss,
                    };
                    x = if a.offset { x + v } else { v };
                }
                "Y" => {
                    let v = match &a.value {
                        Value::Int(i) => *i as f64,
                        Value::Float(f) => trunc_f64_to_i64(*f) as f64,
                        Value::Str(_) => return FastCg::Miss,
                    };
                    y = if a.offset { y + v } else { v };
                }
                "Z" => {
                    let n = match &a.value {
                        Value::Int(i) => *i,
                        Value::Float(f) => trunc_f64_to_i64(*f),
                        _ => return FastCg::Miss,
                    };
                    z = if a.offset { z + n } else { n };
                    has_z = true;
                }
                _ => return FastCg::Miss,
            }
        }

        let layer_id = node.layer.id.clone();
        let needs_z_reinsert =
            has_z && (z != prev_z || self.has_later_same_z_sibling(&layer_id, z));
        if pending_visible == prev_pending_visible
            && pending_alpha == prev_pending_alpha
            && x.to_bits() == prev_x.to_bits()
            && y.to_bits() == prev_y.to_bits()
            && !needs_z_reinsert
        {
            return FastCg::NoOp;
        }
        let next_seq = needs_z_reinsert.then(|| self.next_seq());
        let node = self
            .nodes
            .get_mut(&layer_id)
            .expect("node verified present above");
        let layer = Arc::make_mut(&mut node.layer);
        (layer.pending_visible, layer.pending_visible_dirty) = pending_visible;
        (layer.pending_alpha, layer.pending_alpha_dirty) = pending_alpha;
        layer.transform.x = x;
        layer.transform.y = y;
        layer.z = z;
        if let Some(seq) = next_seq {
            layer.seq = seq;
            self.invalidate_order(&layer_id);
        }
        FastCg::Changed
    }

    fn apply_cg_inner(&mut self, args: &[ArgValue]) {
        let mut id: Option<&[u8]> = None;
        let mut idno: Option<i64> = None;

        let mut params: smallvec::SmallVec<[(std::rc::Rc<str>, EngineValue, bool); 8]> =
            smallvec::SmallVec::new();
        let mut compound: smallvec::SmallVec<[(std::rc::Rc<str>, u8); 8]> =
            smallvec::SmallVec::new();
        for a in args {
            let Some(name) = self.cg_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CG", a.slot);
                continue;
            };
            if a.compound > 2 {
                compound.push((name.clone(), a.compound));
            }
            match &*name {
                "ID" => match &a.value {
                    Value::Str(b) => id = Some(b.as_slice()),
                    _ => self.arg_type("CG", "ID", "string", &a.value),
                },
                "IDNO" => match int_arg(&a.value) {
                    Some(n) => idno = Some(n),
                    None => self.arg_type("CG", "IDNO", "integer", &a.value),
                },
                _ => params.push((name, EngineValue::from_value(&a.value), a.offset)),
            }
        }
        let Some(id) = id else {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::ARG_MISSING,
                    "CG missing ID (cannot locate the layer)",
                ),
            );
            return;
        };
        self.apply_cg_resolved_with_compound(id, idno, &params, &compound);
    }

    #[cfg(test)]
    fn apply_cg_resolved(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        params: &[(std::rc::Rc<str>, EngineValue, bool)],
    ) {
        self.apply_cg_resolved_with_compound(id, idno, params, &[]);
    }

    fn apply_cg_resolved_with_compound(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        params: &[(std::rc::Rc<str>, EngineValue, bool)],
        compound: &[(std::rc::Rc<str>, u8)],
    ) {
        if path::space_error(id) {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::LAYER_INVALID_ID,
                    format!(
                        "ID `{}` holds a space (classifier error 100242): command skipped",
                        String::from_utf8_lossy(id)
                    ),
                ),
            );
            return;
        }
        let mut file_diags = Vec::new();
        let mut file = take_file(params, &mut file_diags);

        if cg_file_trace() {
            let at = self
                .cur_call
                .map(|(script, pc)| format!("s{script}@{pc}"))
                .unwrap_or_else(|| "?-@?".into());
            let key = match &file {
                Some(TextureRef::Asset(k)) => String::from_utf8_lossy(k).into_owned(),
                Some(TextureRef::SolidBlack1x1) => "<solid1x1>".into(),
                None => "<none>".into(),
                _ => "<other>".into(),
            };
            self.push_diag(
                "CG",
                error::info(
                    error::code::TEXTURE_MISSING,
                    format!(
                        "[cg-file] at={at} ID=`{}` key=`{key}`",
                        String::from_utf8_lossy(&id)
                    ),
                ),
            );
        }

        let empty_file = matches!(&file, Some(TextureRef::SolidBlack1x1));
        let dir_shaped_file = matches!(&file, Some(TextureRef::Asset(k))
            if k.last().is_some_and(|b| *b == b'/' || *b == 0x5c));
        if dir_shaped_file {
            if cg_file_trace() {
                let at = self
                    .cur_call
                    .map(|(script, pc)| format!("s{script}@{pc}"))
                    .unwrap_or_else(|| "?-@?".into());
                let key = match &file {
                    Some(TextureRef::Asset(k)) => String::from_utf8_lossy(k).into_owned(),
                    _ => String::new(),
                };
                self.push_diag(
                    "CG",
                    error::info(
                        error::code::TEXTURE_MISSING,
                        format!(
                            "[cg-file-dir] at={at} ID=`{}` key=`{key}` ⇒ solid 1x1 blank surface",
                            String::from_utf8_lossy(&id)
                        ),
                    ),
                );
            }
            file = Some(TextureRef::SolidBlack1x1);
        }
        let trailing = id.ends_with(b"/");
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        let is_dir = path::normalize_into(id, idno, trailing, &mut path_buf);
        for d in file_diags {
            self.push_diag("CG", d);
        }

        let (existing, parsed_path) = match self.nodes.get(path_buf.as_slice()) {
            Some(node) => (Some(node.layer.is_group()), node.layer.id.clone()),
            None => (None, LayerId::from_slice(&path_buf)),
        };
        let parsed = path::ParsedPath {
            path: parsed_path,
            is_dir,
        };
        if !self.parent_group_exists(&parsed.path) {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!(
                        "layer `{}`'s parent set does not exist or is not a layer group (engine error 0x18786): command rejected and nothing created",
                        parsed.path.display()
                    ),
                ),
            );
            return;
        }
        if is_dir {
            if existing == Some(false) {
                self.push_diag(
                    "CG",
                    error::recoverable(
                        error::code::LAYER_KIND,
                        format!(
                            "`{}` is already an image layer; cannot be used as a layer group",
                            parsed.path.display()
                        ),
                    ),
                );
                return;
            }
            if file.is_some() || params.iter().any(|(name, _, _)| &**name == "RID") {
                self.push_diag(
                    "CG",
                    error::recoverable(
                        error::code::LAYER_KIND,
                        format!(
                            "`{}` is a layer group; FILE/RID is invalid on a group (engine error 0x18ba0)",
                            parsed.path.display()
                        ),
                    ),
                );
                return;
            }
            if existing.is_none() {
                let creates_group = params.iter().any(|(name, _, _)| &**name == "Z")
                    && params.iter().any(|(name, _, _)| &**name == "SX")
                    && params.iter().any(|(name, _, _)| &**name == "SY");
                if !creates_group {
                    return;
                }
                self.create_group(&parsed.path);
            }
            let has_z = existing.is_some() && params.iter().any(|(name, _, _)| &**name == "Z");
            let (diags, prev_z, new_z, alpha_changed) = {
                let node = self
                    .nodes
                    .get_mut(&parsed.path)
                    .expect("group just ensured");
                let prev = (node.layer.alpha > 0, node.layer.z);
                let diags = apply_layer_params(
                    Arc::make_mut(&mut node.layer),
                    params,
                    compound,
                    true,
                    None,
                );
                (
                    diags,
                    prev.1,
                    node.layer.z,
                    (node.layer.alpha > 0) != prev.0,
                )
            };
            let z_reordered = has_z && self.reinsert_z_tail(&parsed.path, prev_z, new_z);
            if alpha_changed || z_reordered || new_z != prev_z {
                self.invalidate_order(&parsed.path);
            }
            for d in diags {
                self.push_diag("CG", d);
            }
            if params
                .iter()
                .any(|(name, _, _)| matches!(&**name, "SX" | "SY"))
            {
                self.flush_pending_ea();
            }
            self.record_mask_op(&parsed.path, params);
            return;
        }

        if existing == Some(true) {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::LAYER_KIND,
                    format!(
                        "`{}` is already a layer group; cannot be used as an image layer",
                        parsed.path.display()
                    ),
                ),
            );
            return;
        }

        if let Some(TextureRef::Asset(key)) = &file {
            if !key.is_empty() && !self.preloaded.contains(key) {
                self.preloaded.insert(key.clone());
                self.preload_pending.insert(key.clone());
            }
        }

        if existing.is_none() {
            let has_rid = params.iter().any(|(name, _, _)| &**name == "RID");
            if file.is_none() {
                if has_rid {
                    self.push_diag(
                        "CG",
                        error::unimplemented(
                            error::code::IMAGE_RID_UNSUPPORTED,
                            "CG has only RID and the layer does not exist: the resource-map image provider is not implemented,\
                             official builds the layer via the resource tree; this kernel creates no ghost layers",
                        ),
                    );
                    return;
                }

                if cg_file_trace() {
                    self.push_diag(
                        "CG",
                        error::verbose(
                            error::code::LAYER_MISSING,
                            "CG with neither FILE nor RID and no target layer: YU-RIS 0.474 ignores every property write and creates no node",
                        ),
                    );
                }
                return;
            } else {
                if !params.iter().any(|(name, _, _)| &**name == "Z") {
                    self.push_diag(
                        "CG",
                        error::recoverable(
                            error::code::IMAGE_Z_MISSING,
                            "CG creates a layer only with FILE or RID and Z: Z is missing (engine error 0x18790)",
                        ),
                    );
                    return;
                }
                let texture = file.clone().expect("file checked above");
                self.create_image(&parsed.path, texture, None);
                if empty_file {
                    let layer = Arc::make_mut(
                        &mut self
                            .nodes
                            .get_mut(&parsed.path)
                            .expect("empty file just created the layer")
                            .layer,
                    );
                    layer.kind = LayerKind::Image {
                        size: Some(SizeU32 {
                            width: 1,
                            height: 1,
                        }),
                    };
                    layer.fill = Some([128, 128, 128, 0]);
                    layer.alpha_aware = false;
                }
            }
        } else if let Some(texture) = file {
            let replacement_size = match &texture {
                _ if empty_file => Some(SizeU32 {
                    width: 1,
                    height: 1,
                }),
                TextureRef::Asset(key) => self.asset_sizes.get(key).copied(),
                _ => None,
            };
            let resets_size = empty_file || matches!(&texture, TextureRef::Asset(_));
            let probe = self.config.cg_timing;
            let t0 = std::time::Instant::now();
            if let Some(node) = self.nodes.get_mut(&parsed.path) {
                let layer = Arc::make_mut(&mut node.layer);
                layer.texture = texture;

                layer.display_rect = None;
                if resets_size {
                    layer.kind = LayerKind::Image {
                        size: replacement_size,
                    };
                }

                layer.alpha_aware = false;
                layer.fill = if empty_file {
                    Some([128, 128, 128, 0])
                } else {
                    dir_shaped_file.then_some([0, 0, 0, 0])
                };

                layer.reset_status();
            }
            let t_swap = t0.elapsed();

            let released = self.prune_rebound_image_ops(&parsed.path, true);
            let t_img = t0.elapsed();
            self.prune_copy_log(|c| c.dest == parsed.path || released.contains(&c.id));
            let t_prune = t0.elapsed();
            self.baked_images.borrow_mut().remove(&parsed.path);

            self.glyph_chains.remove(&parsed.path);

            self.layer_tail.remove(&parsed.path);

            self.clear_layer_texts(&parsed.path);
            if probe {
                self.push_diag(
                    "CG",
                    error::verbose(
                        error::code::PERF,
                        format!(
                            "[cgdiff] id={} swap={}us prune={}us image={}us total={}us copy_log={} image_log={} nodes={}",
                            parsed.path.display(),
                            t_swap.as_micros(),
                            (t_prune - t_img).as_micros(),
                            (t_img - t_swap).as_micros(),
                            t0.elapsed().as_micros(),
                            self.copy_log.len(),
                            self.image_log.len(),
                            self.nodes.len()
                        ),
                    ),
                );
            }
        }

        let copy_rect = if params
            .iter()
            .any(|(name, _, _)| &**name == "SX" || &**name == "SY")
        {
            self.nodes.get(&parsed.path).and_then(|n| {
                n.layer
                    .display_rect
                    .map(|id| self.snapshot_display_size(id))
            })
        } else {
            None
        };
        let has_z = existing.is_some() && params.iter().any(|(name, _, _)| &**name == "Z");
        let (diags, prev_z, new_z, alpha_changed) = {
            let node = self
                .nodes
                .get_mut(&parsed.path)
                .expect("layer just ensured");
            let prev = (node.layer.alpha > 0, node.layer.z);
            let diags = apply_layer_params(
                Arc::make_mut(&mut node.layer),
                params,
                compound,
                false,
                copy_rect,
            );
            (
                diags,
                prev.1,
                node.layer.z,
                (node.layer.alpha > 0) != prev.0,
            )
        };
        let z_reordered = has_z && self.reinsert_z_tail(&parsed.path, prev_z, new_z);
        if alpha_changed || z_reordered || new_z != prev_z {
            self.invalidate_order(&parsed.path);
        }
        for d in diags {
            self.push_diag("CG", d);
        }

        if dir_shaped_file {
            if let Some(node) = self.nodes.get_mut(&parsed.path) {
                let layer = Arc::make_mut(&mut node.layer);
                if layer.fill.is_none() {
                    layer.fill = Some([0, 0, 0, 0]);
                }
            }
        }
        if empty_file {
            self.publish_empty_file_canvas(&parsed.path);
        }
        self.record_mask_op(&parsed.path, params);

        if cg_file_trace() {
            if let Some(node) = self.nodes.get(&parsed.path) {
                let l = &node.layer;
                let size = l.image_size();
                self.push_diag(
                    "CG",
                    error::verbose(
                        error::code::PERF,
                        format!(
                            "[cg-state] `{}` a={} vis={} z={} pos=({},{}) size={:?}",
                            parsed.path.display(),
                            l.alpha,
                            l.visible,
                            l.z,
                            l.transform.x,
                            l.transform.y,
                            size
                        ),
                    ),
                );
            }
        }
    }

    fn publish_empty_file_canvas(&mut self, path: &LayerId) {
        let Some(size) = self
            .nodes
            .get(path)
            .and_then(|node| node.layer.image_size())
        else {
            return;
        };
        let Some(fill) = crate::FrozenFill::empty_file_canvas(size) else {
            return;
        };
        let id = CopyId(self.next_copy());
        self.frozen_pixels.insert(
            id,
            FrozenVersion {
                owner: path.clone(),
                surface: crate::FrozenSurface::Fill(fill),
                tinted_glyph: false,
            },
        );
        let layer = Arc::make_mut(
            &mut self
                .nodes
                .get_mut(path)
                .expect("empty file layer exists")
                .layer,
        );
        layer.texture = TextureRef::Snapshot(id);
        layer.fill = None;

        layer.alpha_aware = false;
    }

    fn record_mask_op(
        &mut self,
        target: &LayerId,
        params: &[(std::rc::Rc<str>, EngineValue, bool)],
    ) {
        let Some(mask_raw) = find_str(params, "MID") else {
            return;
        };
        if mask_raw.is_empty() {
            return;
        }
        let mask_path = path::normalize(&mask_raw, None, false).path;
        let Some(target_node) = self.nodes.get(target) else {
            return;
        };
        let target_is_group = target_node.layer.is_group();
        let target_size = target_node.layer.image_size();
        let target_alpha = target_node.layer.alpha;
        if target_is_group {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::MASK_UNSUPPORTED,
                    "layer-group MID: the composite surface alpha write path is not implemented; the base image keeps drawing",
                ),
            );
            return;
        }
        let mask_texture = self
            .nodes
            .get(&mask_path)
            .map(|n| n.layer.texture.clone())
            .filter(|t| {
                matches!(
                    t,
                    TextureRef::Asset(_)
                        | TextureRef::Snapshot(_)
                        | TextureRef::SolidBlack1x1
                        | TextureRef::Movie { .. }
                )
            });
        let seq = self.next_texture_seq();
        let mask_size = self.layer(&mask_path).and_then(Layer::image_size);
        let mask = self.layer_surface(&mask_path);
        let mismatch = target_size.zip(mask_size).is_some_and(|(t, m)| t != m)
            || mask.as_ref().is_some_and(|m| {
                self.layer_surface(target)
                    .is_some_and(|t| t.canvas() != m.canvas())
            });
        if mismatch
            || mask
                .as_ref()
                .is_some_and(|m| self.update_surface(target, Some(true), SurfaceEdit::Mask(m)))
        {
            let node = self.nodes.get_mut(target).expect("mask target");
            Arc::make_mut(&mut node.layer).mask = None;
            if mismatch {
                self.push_diag(
                    "CG",
                    error::recoverable(
                        error::code::MASK_UNSUPPORTED,
                        "MID not composited (gfx.mask.size.mismatch); the base image keeps drawing",
                    ),
                );
            } else {
                self.glyph_chains.remove(target);
            }
            return;
        }
        let status = if mask_texture.is_some() {
            OpStatus::Executable
        } else {
            OpStatus::Unimplemented("gfx.mask.source.unsupported")
        };
        let source_alpha = self
            .nodes
            .get(&mask_path)
            .map(|n| n.layer.alpha)
            .unwrap_or(256);

        let target_base = self.image_target_base(&target);
        let snapshot_texts = self.source_text_snapshot(&mask_path);

        self.push_image_log(ImageOp {
            seq,
            source: mask_path.clone(),
            source2: None,
            source3: None,
            source_texture: mask_texture,
            target_base,
            target: Some(target.clone()),
            texts: if mask_path == *target {
                Vec::new()
            } else {
                snapshot_texts.0
            },
            texts_signature: if mask_path == *target {
                0
            } else {
                snapshot_texts.1
            },
            action: ImageAction::Other("mask_alpha"),
            set: None,
            set2: None,
            set_str: None,
            sx: None,
            sy: None,
            x: None,
            y: None,
            x2: None,
            y2: None,
            region_from_fixed: false,
            alpha_aware: false,
            source_alpha,
            target_alpha,
            resize_base: None,
            status,
        });
        if status == OpStatus::Executable {
            if let Some(node) = self.nodes.get_mut(target) {
                Arc::make_mut(&mut node.layer).alpha_aware = true;
            }
        } else if let OpStatus::Unimplemented(reason) = status {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::MASK_UNSUPPORTED,
                    format!("MID not composited ({reason}); the base image keeps drawing"),
                ),
            );
        }
    }

    fn apply_cgend(&mut self, args: &[ArgValue]) {
        let mut id: Option<&[u8]> = None;
        let mut idno: Option<i64> = None;
        for a in args {
            let Some(name) = self.cgend_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CGEND", a.slot);
                continue;
            };
            match &*name {
                "ID" => match &a.value {
                    Value::Str(b) => id = Some(b.as_slice()),
                    _ => self.arg_type("CGEND", "ID", "string", &a.value),
                },
                "IDNO" => match int_arg(&a.value) {
                    Some(n) => idno = Some(n),
                    None => self.arg_type("CGEND", "IDNO", "integer", &a.value),
                },
                _ => {}
            }
        }
        let Some(id) = id else {
            self.push_diag(
                "CGEND",
                error::recoverable(error::code::ARG_MISSING, "CGEND missing ID"),
            );
            return;
        };
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        path::normalize_into(id, idno, id.ends_with(b"/"), &mut path_buf);
        if path::space_error(id) {
            self.push_diag(
                "CGEND",
                error::recoverable(
                    error::code::LAYER_INVALID_ID,
                    format!(
                        "ID `{}` holds a space (classifier error 100242): command skipped",
                        String::from_utf8_lossy(id)
                    ),
                ),
            );
            return;
        }
        if path_buf.as_slice() == b":/" {
            self.push_diag(
                "CGEND",
                error::recoverable(error::code::LAYER_INVALID_ID, "cannot delete the root `:/`"),
            );
            return;
        }
        let Some(existing_id) = self
            .nodes
            .get(path_buf.as_slice())
            .map(|n| n.layer.id.clone())
        else {
            self.push_diag(
                "CGEND",
                error::verbose(
                    error::code::LAYER_ALREADY_ABSENT,
                    "deleting layer that never existed (idempotent no-op)",
                ),
            );
            return;
        };
        let removed = self.remove_subtree(&existing_id);

        self.pending_removed.extend(removed.iter().cloned());

        if self.text_draws.keys().any(|id| removed.contains(id)) {
            self.text_draws.retain(|id, _| !removed.contains(id));
            self.bump_text_draws();
        }
        if self
            .text_surface
            .layer
            .as_ref()
            .is_some_and(|layer| removed.contains(layer))
        {
            let rev = self.text_surface.rev.wrapping_add(1);
            self.text_surface = TextSurface {
                rev,
                ..TextSurface::default()
            };
            self.text_pending = None;
        }
        if existing_id.as_bytes() == b":/W0" && !self.nodes.contains_key(b":/W0".as_slice()) {
            self.ensure_w0();
        }
    }

    fn apply_cgact(&mut self, args: &[ArgValue]) {
        let mut ids: [Option<&[u8]>; 4] = [None, None, None, None];
        let mut idnos: [Option<i64>; 4] = [None, None, None, None];
        let mut params: smallvec::SmallVec<[(std::rc::Rc<str>, EngineValue, bool); 8]> =
            smallvec::SmallVec::new();
        for a in args {
            let Some(name) = self.cgact_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CGACT", a.slot);
                continue;
            };
            let idx = match &*name {
                "ID" => Some(0),
                "ID2" => Some(1),
                "ID3" => Some(2),
                "ID4" => Some(3),
                _ => None,
            };
            if let Some(i) = idx {
                match &a.value {
                    Value::Str(b) => ids[i] = Some(b.as_slice()),
                    _ => self.arg_type("CGACT", &name, "string", &a.value),
                }
                continue;
            }
            let idx = match &*name {
                "IDNO" => Some(0),
                "IDNO2" => Some(1),
                "IDNO3" => Some(2),
                "IDNO4" => Some(3),
                _ => None,
            };
            if let Some(i) = idx {
                match int_arg(&a.value) {
                    Some(n) => idnos[i] = Some(n),
                    None => self.arg_type("CGACT", &name, "integer", &a.value),
                }
                continue;
            }
            params.push((name, EngineValue::from_value(&a.value), a.offset));
        }

        let mut paths: [Option<LayerId>; 4] = Default::default();
        for (index, id) in ids.into_iter().enumerate() {
            if let Some(bytes) = id {
                if path::space_error(bytes) {
                    self.push_diag(
                        "CGACT",
                        error::recoverable(
                            error::code::LAYER_INVALID_ID,
                            format!(
                                "ID `{}` holds a space (classifier error 100242): command skipped",
                                String::from_utf8_lossy(bytes)
                            ),
                        ),
                    );
                    return;
                }
                paths[index] = Some(
                    self.path_interner
                        .normalize(bytes, idnos[index], bytes.ends_with(b"/"))
                        .path,
                );
            }
        }
        let Some(source) = paths[0].clone() else {
            self.push_diag(
                "CGACT",
                error::recoverable(error::code::ARG_MISSING, "CGACT missing ID"),
            );
            return;
        };
        if ids[0].is_some_and(|id| id.ends_with(b"/")) {
            self.flush_pending_ea();
        }
        let dest = paths[1].clone().unwrap_or_else(|| source.clone());

        let is_transition = flag(&params, "TRANSITION") || flag(&params, "TRANSITION2");
        if !is_transition && (paths[2].is_some() || paths[3].is_some()) {
            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::PARAM_NONVISUAL,
                    "ID3/ID4 are consumed by TRANSITION/TRANSITION2 only; official does not read them outside those actions",
                ),
            );
        }
        let selected = selected_cgact_action(&params);

        let set = find_value(&params, "SET");
        let set2 = find_value(&params, "SET2");
        let set_str = find_str(&params, "SETSTR");
        let bno = find_int(&params, "BNO");

        let fixed_px = |name: &str| find_f64(&params, name).map(|v| v / 100.0);

        let uses_fixed_region = ["FX", "FY", "FX2", "FY2"]
            .iter()
            .any(|n| find_f64(&params, n).is_some());
        let px = |name_int: &str, name_fixed: &str| -> Option<f64> {
            find_f64(&params, name_int).or_else(|| fixed_px(name_fixed))
        };

        let edge_px = |name: &str| -> Option<f64> {
            if selected == Some("RESIZE") {
                find_f64(&params, name)
            } else {
                None
            }
        };
        let mut x = px("X", "FX").or_else(|| edge_px("LEFT"));
        let mut y = px("Y", "FY").or_else(|| edge_px("TOP"));
        let mut x2 = px("X2", "FX2").or_else(|| edge_px("RIGHT"));
        let mut y2 = px("Y2", "FY2").or_else(|| edge_px("BOTTOM"));

        let active = active_params(&params);
        let raw_region = [
            "RESIZE",
            "MERGE",
            "MERGE2",
            "TRANSITION",
            "TRANSITION2",
            "XOR",
            "AND",
            "SIZE",
            "SIZE2",
            "SIZE3",
            "SIZE4",
            "SIZE5",
        ]
        .iter()
        .any(|name| active.contains(name));
        if !raw_region {
            if let Some(size) = self.layer_surface_size(&source) {
                let max_x = f64::from(size.width.saturating_sub(1));
                let max_y = f64::from(size.height.saturating_sub(1));
                x = x.map(|v| v.round().clamp(0.0, max_x));
                y = y.map(|v| v.round().clamp(0.0, max_y));
                x2 = x2.map(|v| v.round().clamp(0.0, max_x));
                y2 = y2.map(|v| v.round().clamp(0.0, max_y));
            }
        }

        let sx = find_f64(&params, "SX").or_else(|| find_f64(&params, "FSX").map(|v| v / 100.0));
        let sy = find_f64(&params, "SY").or_else(|| find_f64(&params, "FSY").map(|v| v / 100.0));

        match selected {
            Some("COPY" | "COPY2" | "TEXCOPY" | "TEXSSCOPY") => {
                let kind = match selected.unwrap() {
                    "COPY" => CopyKind::Copy,
                    "COPY2" => CopyKind::Copy2,
                    "TEXCOPY" => CopyKind::TexCopy,
                    _ => CopyKind::TexSsCopy,
                };
                self.cgact_copy(kind, &source, &dest, x, y, x2, y2);
                return;
            }
            Some("TRANSITION") => {
                let blend = set.as_ref().and_then(EngineValue::as_int).unwrap_or(0);
                self.cgact_transition(
                    &source,
                    paths[1].clone(),
                    paths[2].clone(),
                    None,
                    blend,
                    None,
                    x,
                    y,
                    false,
                );
                return;
            }
            Some("TRANSITION2") => {
                let blend = set.as_ref().and_then(EngineValue::as_int).unwrap_or(0);
                let blend2 = set2.as_ref().and_then(EngineValue::as_int).unwrap_or(0);
                self.cgact_transition(
                    &source,
                    paths[1].clone(),
                    paths[3].clone(),
                    paths[2].clone(),
                    blend,
                    Some(blend2),
                    x,
                    y,
                    true,
                );
                return;
            }
            Some("SWAP" | "SWAP2") => {
                self.cgact_swap(&source, &dest, selected == Some("SWAP"));
                return;
            }
            Some("TEXT") => {
                if let Some(n) = bno {
                    self.select_style_slot(n);
                }
                self.cgact_text(&source, set, set_str.map(|b| b.to_vec()), x, y, bno);
                return;
            }
            Some(name) => {
                // The SIZE-family keyword value selects the kernel: `SIZE4=4` is the integer
                // box filter and `SIZE4=1` the mode-41 supersampler (§7.8b/§7.8b1).
                let name = if name == "SIZE4" {
                    match find_value(&params, "SIZE4")
                        .as_ref()
                        .and_then(EngineValue::as_int)
                    {
                        Some(1) => "SIZE4SS",
                        Some(4) | None => name,
                        Some(other) => {
                            self.push_diag(
                                "CGACT",
                                error::unimplemented(
                                    error::code::IMAGEOP_UNSUPPORTED,
                                    format!(
                                        "SIZE4={other} selects an undocumented kernel; only SIZE4=4 and SIZE4=1 are implemented, command skipped"
                                    ),
                                ),
                            );
                            return;
                        }
                    }
                } else {
                    name
                };
                if let Some(action) = image_action(name) {
                    self.cgact_image(
                        name,
                        action,
                        &source,
                        paths[1].clone(),
                        set,
                        set2,
                        set_str.map(|b| b.to_vec()),
                        sx,
                        sy,
                        x,
                        y,
                        x2,
                        y2,
                        uses_fixed_region,
                    );
                    return;
                }
            }
            None => {}
        }
        if selected.is_none() {
            if let Some(n) = bno {
                self.select_style_slot(n);
                return;
            }
        }

        if !params.is_empty() {
            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::IMAGEOP_UNSUPPORTED,
                    "CGACT without action arguments: coordinates only, nothing to do",
                ),
            );
        }
    }

    fn copy_source_unresolvable(&self, c: &CopyOp) -> bool {
        if c.has_frozen_empty_source() {
            return false;
        }
        let Some(layer) = (match &c.source {
            CopySource::Layer(id) => self.nodes.get(id),
            _ => None,
        }) else {
            return false;
        };
        if layer.layer.is_group() {
            return false;
        }
        let texture = match &c.source_texture {
            Some(t) if layer.layer.texture != *t => t,
            _ => &layer.layer.texture,
        };
        match texture {
            TextureRef::Snapshot(id) => !self.snapshot_materializable(*id, 8),
            TextureRef::None => true,
            _ => false,
        }
    }

    fn snapshot_materializable(&self, id: CopyId, depth: u8) -> bool {
        if self.frozen_pixels.contains_key(&id) || self.baked_copies.borrow().contains(&id) {
            return true;
        }
        if self.screen_snapshots.contains_key(&id) {
            return true;
        }
        let Some(copy) = self.copy_log.iter().rev().find(|c| c.id == id) else {
            return false;
        };
        if copy.status != OpStatus::Executable || depth == 0 {
            return false;
        }
        match &copy.source_texture {
            Some(TextureRef::Snapshot(pid)) => self.snapshot_materializable(*pid, depth - 1),
            Some(TextureRef::None) => copy.has_frozen_empty_source(),
            Some(_) => true,
            None => match &copy.source {
                CopySource::Layer(l) | CopySource::Group(l) => self.nodes.contains_key(l),
                CopySource::Screen(_) => true,
            },
        }
    }

    fn copy_target_is_clear(&self, dest: &LayerId) -> bool {
        if self.layer_fill(dest).is_some_and(|fill| {
            fill.rgba == [0; 4] && (fill.covered == fill.canvas || fill.padding == [0; 4])
        }) {
            return true;
        }
        let Some(node) = self.nodes.get(dest) else {
            return false;
        };
        if self
            .text_draws
            .get(dest)
            .is_some_and(|texts| !texts.draws.is_empty())
            || (self.text_surface.layer.as_ref() == Some(dest)
                && !self.text_surface.glyphs.is_empty())
        {
            return false;
        }
        let Some(clear) = self
            .image_log
            .iter()
            .rev()
            .find(|op| op.target.as_ref().unwrap_or(&op.source) == dest)
        else {
            return false;
        };
        clear.status == OpStatus::Executable
            && clear.action == ImageAction::RectPaint3
            && clear
                .target_base
                .as_ref()
                .is_some_and(|base| base.texture == node.layer.texture)
            && !clear.region_from_fixed
            && clear.x.is_none()
            && clear.y.is_none()
            && clear.x2.is_none()
            && clear.y2.is_none()
            && clear.set.as_ref().and_then(EngineValue::as_int) == Some(0)
            && !self
                .copy_log
                .iter()
                .rev()
                .take_while(|copy| copy.seq > clear.seq)
                .any(|copy| &copy.dest == dest && copy.status == OpStatus::Executable)
    }

    fn snapshot_readers(&self) -> rustc_hash::FxHashMap<CopyId, u64> {
        let mut reads = rustc_hash::FxHashMap::<CopyId, u64>::default();

        for (id, seqs) in &self.snapshot_reads {
            if let Some(&(seq, _)) = seqs.last() {
                reads.insert(*id, seq);
            }
        }
        #[cfg(debug_assertions)]
        {
            let oracle = self.scan_snapshot_readers();
            debug_assert_eq!(
                reads, oracle,
                "the snapshot_reads index disagrees with a full scan (index maintenance missed a log path)"
            );
        }
        for node in self.nodes.values() {
            if let TextureRef::Snapshot(id) = node.layer.texture {
                reads.insert(id, u64::MAX);
            }
        }
        if !self.screen_snapshots.is_empty() {
            for (id, snapshot) in &self.screen_snapshots {
                if snapshot.frame == self.frame {
                    reads.insert(*id, u64::MAX);
                }
            }
        }
        reads
    }

    #[cfg(any(test, debug_assertions))]
    fn scan_snapshot_readers(&self) -> rustc_hash::FxHashMap<CopyId, u64> {
        let mut reads = rustc_hash::FxHashMap::<CopyId, u64>::default();
        {
            let mut note = |id: CopyId, seq: u64| {
                let slot = reads.entry(id).or_default();
                *slot = (*slot).max(seq);
            };
            for op in &self.image_log {
                if op.status != OpStatus::Executable {
                    continue;
                }
                if let Some(TextureRef::Snapshot(id)) = op.source_texture {
                    note(id, op.seq);
                }
            }
            for copy in &self.copy_log {
                if copy.status != OpStatus::Executable {
                    continue;
                }
                if let Some(TextureRef::Snapshot(id)) = copy.source_texture {
                    note(id, copy.seq);
                }
            }
        }
        reads
    }

    fn prune_rebound_image_ops(
        &mut self,
        dest: &LayerId,
        file_reset: bool,
    ) -> rustc_hash::FxHashSet<CopyId> {
        let mut released = rustc_hash::FxHashSet::default();

        if !file_reset && !self.image_target_counts.contains_key(dest) {
            return released;
        }
        if file_reset {
            let mut dropped: Vec<ImageOp> = Vec::new();
            self.image_log.retain(|op| {
                let target = op.target.as_ref().unwrap_or(&op.source);
                let snapshot = match op.source_texture {
                    Some(TextureRef::Snapshot(id)) => Some(id),
                    _ => None,
                };
                if &op.source != target && target == dest {
                    released.extend(snapshot);
                    dropped.push(op.clone());
                    return false;
                }

                let immutable_source = matches!(
                    op.source_texture,
                    Some(TextureRef::Snapshot(_) | TextureRef::Asset(_) | TextureRef::Movie { .. })
                );
                let keep = &op.source != dest || target == dest || immutable_source;
                if !keep {
                    dropped.push(op.clone());
                }
                keep
            });
            for op in &dropped {
                self.index_forget_image(op);
            }
        }

        let reads = self.snapshot_readers();
        let mut dropped: Vec<ImageOp> = Vec::new();
        self.image_log.retain(|op| {
            let target = op.target.as_ref().unwrap_or(&op.source);
            let base = op.target_base.as_ref().map(|base| &base.texture);
            if target != dest {
                let Some(TextureRef::Snapshot(id)) = base else {
                    return true;
                };
                if target != &op.source || reads.contains_key(id) {
                    return true;
                }
                let keep = self
                    .nodes
                    .get(target)
                    .is_some_and(|node| node.layer.texture == TextureRef::Snapshot(*id));
                if !keep {
                    dropped.push(op.clone());
                }
                return keep;
            }
            let keep = matches!(base, Some(TextureRef::Snapshot(id))
                if reads.get(id).is_some_and(|&read| op.seq < read));
            if !keep {
                dropped.push(op.clone());
            }
            keep
        });
        for op in &dropped {
            self.index_forget_image(op);
        }

        released.retain(|id| !reads.contains_key(id));
        released
    }

    fn freeze_transition(
        &self,
        layer: &Layer,
        surface: &crate::FrozenSurface,
    ) -> Result<Option<crate::surface::composite::TransitionInput>, ()> {
        let Some(t) = &layer.transition else {
            return Ok(None);
        };
        if t.t >= 256 {
            return Ok(None);
        }
        let (Some(_), Some(tid)) = (t.fade_value(), t.tid.as_ref()) else {
            return Ok(None);
        };
        if !layer.transform.affine.is_default()
            || self
                .image_log
                .iter()
                .any(|op| op.target.as_ref() == Some(tid))
        {
            return Err(());
        }
        let mask = self.layer_surface(tid).ok_or(())?;
        let full = |surface: &crate::FrozenSurface| match surface {
            crate::FrozenSurface::Fill(fill) => fill.covered == fill.canvas,
            crate::FrozenSurface::Asset(asset) => asset.is_full(),
        };
        if mask.canvas() != surface.canvas() || !full(surface) || !full(&mask) {
            return Err(());
        }
        Ok(Some(crate::surface::composite::TransitionInput {
            mask,
            t: t.t,
            ta: t.ta,
            layer_a: layer.alpha,
        }))
    }

    fn layer_pixel_alpha(&self, layer: &Layer) -> bool {
        layer.alpha_aware
            || match &layer.texture {
                TextureRef::Asset(key) => self.resident_assets.has_alpha_channel(key),
                _ => false,
            }
    }

    fn freeze_composite(
        &self,
        source: &LayerId,
        region: CopyRegion,
    ) -> Option<crate::FrozenSurface> {
        let group = self.nodes.get(source)?;
        let screen = self.is_main_group(source);
        let size = if screen {
            if self.windows.get(&0).is_some_and(|w| !w.visible)
                || self.movie_overlay.is_some()
                || self.subtitle_overlay.is_some()
            {
                return None;
            }
            viewport_to_size(self.config.viewport)
        } else {
            self.set_canvas_size(source, &group.layer)
        };
        let (x0, y0, x1, y1) = region.resolve(size.width, size.height);
        if x0 < 0
            || y0 < 0
            || x1 < x0
            || y1 < y0
            || x1 >= i64::from(size.width)
            || y1 >= i64::from(size.height)
        {
            return None;
        }
        let output = SizeU32 {
            width: (x1 - x0 + 1) as u32,
            height: (y1 - y0 + 1) as u32,
        };
        let clear = if screen {
            self.config.clear.rgba
        } else {
            [0; 4]
        };
        use crate::surface::composite::Composite;
        struct Scope<'a> {
            cache: &'a crate::surface::composite::PendingCache,
            children: std::rc::Rc<[LayerId]>,
            next: usize,
            visible: bool,
            origin: (i64, i64),
            composite: Composite,
        }
        let mut current = Scope {
            cache: &group.composite,
            children: self.child_order(group),
            next: 0,
            visible: false,
            origin: (x0, y0),
            composite: Composite::new(output, clear),
        };
        let mut parents: Vec<(Scope, i64, i64, &Layer)> = Vec::new();
        loop {
            let Some(id) = current.children.get(current.next) else {
                let Some((mut parent, left, top, layer)) = parents.pop() else {
                    break;
                };
                if current.visible {
                    let surface = current.composite.finish(current.cache)?;
                    let extent = surface.canvas();
                    let transition = self.freeze_transition(layer, &surface).ok()?;
                    parent.composite.push(
                        surface,
                        extent,
                        left,
                        top,
                        layer,
                        false,
                        self.config.filter,
                        transition,
                    )?;
                    parent.visible = true;
                }
                current = parent;
                continue;
            };
            current.next += 1;
            let node = self.nodes.get(id)?;
            let layer = &node.layer;
            if !node.children.is_empty() && !layer.is_group() {
                return None;
            }
            if !layer.visible || layer.alpha <= 0 {
                continue;
            }
            let (x, y) = (layer.transform.x, layer.transform.y);
            if layer.status != LayerStatus::Executable
                || layer.blend.needs_shader()
                || layer.blend.engine_effective() != layer.blend
                || (layer.transform.affine.cx != 0.0
                    || layer.transform.affine.cy != 0.0
                    || layer.transform.affine.rx != 0.0
                    || layer.transform.affine.ry != 0.0
                    || layer.transform.affine.has_unimplemented_effect_fields()
                    || !layer.transform.affine.bx.is_finite()
                    || !layer.transform.affine.by.is_finite()
                    || (layer.transform.affine.bx / 10000.0).fract() != 0.0
                    || (layer.transform.affine.by / 10000.0).fract() != 0.0)
                || x.fract() != 0.0
                || y.fract() != 0.0
                || layer.mask.is_some()
                || layer.clip.is_some()
                || !layer.parts.is_empty()
            {
                return None;
            }
            let left = (x as i64).checked_sub(current.origin.0)?;
            let top = (y as i64).checked_sub(current.origin.1)?;
            if layer.is_group() {
                if self.is_main_group(id) || self.surface_has_pending_draws(id) {
                    return None;
                }
                let size = self.set_canvas_size(id, layer);
                if size.width == 0 || size.height == 0 {
                    return None;
                }
                let child = Scope {
                    cache: &node.composite,
                    children: self.child_order(node),
                    next: 0,
                    visible: false,
                    origin: (0, 0),
                    composite: Composite::new(size, [0; 4]),
                };
                parents.push((current, left, top, layer));
                current = child;
                continue;
            }
            let surface = self.layer_surface(id)?;
            let extent = if layer.blend == BlendMode::Normal
                && !matches!(layer.texture, TextureRef::SolidBlack1x1)
            {
                surface.size()
            } else {
                surface.canvas()
            };
            let transition = self.freeze_transition(layer, &surface).ok()?;
            current.composite.push(
                surface,
                extent,
                left,
                top,
                layer,
                self.layer_pixel_alpha(layer),
                self.config.filter,
                transition,
            )?;
            current.visible = true;
        }
        if screen && !current.visible {
            return None;
        }
        current.composite.finish(current.cache)
    }

    #[allow(clippy::too_many_arguments)]
    fn cgact_copy(
        &mut self,
        kind: CopyKind,
        source: &LayerId,
        dest: &LayerId,
        x: Option<f64>,
        y: Option<f64>,
        x2: Option<f64>,
        y2: Option<f64>,
    ) {
        let source_flag = self
            .nodes
            .get(source)
            .and_then(|node| match &node.layer.texture {
                TextureRef::Asset(key) => Some(self.resident_assets.has_alpha_channel(key)),
                _ => None,
            });
        if let Some(flag) = source_flag {
            let layer = Arc::make_mut(&mut self.nodes.get_mut(source).expect("source node").layer);
            layer.alpha_aware = flag;
        }
        let source_missing = !self.nodes.contains_key(source);
        let source_is_group = self.nodes.get(source).is_some_and(|n| n.layer.is_group());
        let blank_if_source_missing = kind == CopyKind::Copy2
            && !source_is_group
            && source != dest
            && x.is_none()
            && y.is_none()
            && x2.is_none()
            && y2.is_none()
            && self.copy_target_is_clear(dest);
        if source_missing {
            if !blank_if_source_missing {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("copy source `{}` does not exist", source.display()),
                    ),
                );
                return;
            }

            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::LAYER_MISSING,
                    format!(
                        "copy source `{}` does not exist: keeping the cleared target's transparent result",
                        source.display()
                    ),
                ),
            );
        }

        let source_is_screen = source_is_group && self.is_main_group(source);
        let texture_copy = matches!(kind, CopyKind::TexCopy | CopyKind::TexSsCopy);
        let region = if x.is_some() || y.is_some() || x2.is_some() || y2.is_some() {
            CopyRegion::Partial {
                x: x.map(|v| v.round() as i64),
                y: y.map(|v| v.round() as i64),
                x2: x2.map(|v| v.round() as i64),
                y2: y2.map(|v| v.round() as i64),
            }
        } else {
            CopyRegion::Full
        };
        let sheet = if !texture_copy
            && !source_is_group
            && source != dest
            && region.is_glyph_cell()
            && !self.nodes.get(dest).is_some_and(|n| n.layer.is_group())
        {
            match self.freeze_glyph_input(source, region) {
                Ok(surface) => surface,
                Err(()) => {
                    self.push_diag(
                        "CGACT",
                        error::recoverable(
                            error::code::COPY_SOURCE_GONE,
                            format!(
                                "could not freeze glyph sheet `{}` for `{}`",
                                source.display(),
                                dest.display()
                            ),
                        ),
                    );
                    return;
                }
            }
        } else {
            None
        };
        let blank_size = if source_missing && blank_if_source_missing {
            self.nodes.get(dest).and_then(|node| {
                let width = u32::try_from(self.query_layer_size(&node.layer, true).ok()?).ok()?;
                let height = u32::try_from(self.query_layer_size(&node.layer, false).ok()?).ok()?;
                (width > 0 && height > 0).then_some(SizeU32 { width, height })
            })
        } else {
            None
        };
        let frozen = if texture_copy {
            None
        } else if source_missing {
            blank_size.and_then(|size| {
                crate::FrozenFill::new(size, [0; 4]).map(crate::FrozenSurface::Fill)
            })
        } else if source_is_group {
            self.freeze_composite(source, region)
        } else {
            sheet
                .or_else(|| self.layer_surface(source))
                .or_else(|| self.freeze_cold_copy_input(source))
                .and_then(|surface| {
                    let (display, _) = snapshot_region_display(surface.size(), region)?;
                    Some(surface.copy_region(region, display))
                })
        };
        if !self.nodes.contains_key(dest) {
            if !self.create_cgact_target(dest, TextureRef::None, None) {
                return;
            }
        }
        if self.nodes.get(dest).is_some_and(|n| n.layer.is_group()) {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::COPY_UNSUPPORTED,
                    "copy target is a layer group: copy-to-composite-texture semantics are not evidenced",
                ),
            );
            return;
        }

        let copy_id = CopyId(self.next_copy());
        let seq = self.next_texture_seq();
        if !texture_copy {
            self.reclaim_glyph_chain(dest);
            if let Some(surface) = frozen {
                #[cfg(feature = "capture-probe")]
                if let Some((watched, slot)) = self.screen_probe.get_mut() {
                    if watched == dest && slot.is_none() {
                        *slot = Some(surface.clone());
                    }
                }
                self.glyph_chains.remove(dest);
                self.prune_rebound_image_ops(dest, false);
                self.frozen_pixels.insert(
                    copy_id,
                    FrozenVersion {
                        owner: dest.clone(),
                        surface,
                        tinted_glyph: false,
                    },
                );
                self.bind_copy(kind, source, dest, copy_id, OpStatus::Executable);
                if self.copy_dest_counts.contains_key(dest) {
                    self.prune_copy_log(|op| &op.dest == dest);
                }
                return;
            }
            if let Some(mut chain) = self.glyph_cell_candidate(source, dest, x, y, x2, y2) {
                chain.copy_id = Some(copy_id);
                self.glyph_chains.insert(dest.clone(), chain);
            } else {
                self.glyph_chains.remove(dest);
            }
        }

        let screen_snapshot = if !texture_copy && source_is_screen {
            self.capture_screen_snapshot()
        } else {
            None
        };
        let source_texture = if source_is_group {
            None
        } else if source_missing {
            Some(TextureRef::None)
        } else {
            self.nodes
                .get(source)
                .map(|n| n.layer.texture.clone())
                .filter(|t| !matches!(t, TextureRef::None))
        };

        let texts = if source_is_group {
            Vec::new()
        } else {
            self.text_draws
                .get(source)
                .map(|t| t.draws.iter().cloned().collect())
                .unwrap_or_default()
        };
        if !texture_copy {
            self.prune_rebound_image_ops(dest, false);
        }

        let status = match kind {
            CopyKind::Copy | CopyKind::Copy2 => OpStatus::Executable,
            CopyKind::TexCopy => OpStatus::Unimplemented("gfx.copy.texcopy.unsupported"),
            CopyKind::TexSsCopy => OpStatus::Unimplemented("gfx.copy.texsscopy.unsupported"),
        };

        let dest_texture_before = self.nodes.get(dest).map(|n| n.layer.texture.clone());

        self.push_copy_log(CopyOp {
            seq,
            id: copy_id,
            kind,
            source: if source_is_screen {
                CopySource::Screen(source.clone())
            } else if source_is_group {
                CopySource::Group(source.clone())
            } else {
                CopySource::Layer(source.clone())
            },
            source_texture,
            dest_texture_before,
            blank_if_source_missing,
            texts,
            dest: dest.clone(),
            region,
            timing: CopyTiming::CommandCurrent,
            status,
        });
        if texture_copy {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::COPY_UNSUPPORTED,
                    match kind {
                        CopyKind::TexCopy => {
                            "TEXCOPY = official PASTESPRITE (FUN_0043ccd8→FUN_0040af1c,\
                             multi-part/tile paste); pixels not evidenced ⇒ the target layer keeps its texture and keeps drawing"
                        }
                        _ => {
                            "TEXSSCOPY = official GETSS (FUN_0043cd6c, capturing the current surface);\
                             pixels not evidenced ⇒ the target layer keeps its texture and keeps drawing"
                        }
                    },
                ),
            );
            return;
        }
        if let Some(snapshot) = screen_snapshot {
            self.last_screen_capture =
                Some((snapshot.contract_key, std::sync::Arc::clone(&snapshot)));
            self.screen_snapshots.insert(copy_id, snapshot);
            self.snapshot_layers_rev = self.snapshot_layers_rev.wrapping_add(1);
        }
        let mut snap_size = None;
        let mut snap_file = None;
        let mut snap_source = None;
        if source_is_group {
            snap_size = self
                .nodes
                .get(source)
                .map(|n| self.set_canvas_size(source, &n.layer));
        } else if let Some(src_node) = self.nodes.get(source) {
            snap_size = match &src_node.layer.texture {
                TextureRef::Asset(key) => {
                    snap_file = Some(key.clone());
                    self.asset_sizes.get(key).copied()
                }
                TextureRef::Snapshot(id) => {
                    snap_source = Some(*id);
                    self.snapshot_display_size(*id)
                }
                TextureRef::Offscreen(id) => self.nodes.get(id).and_then(|n| n.layer.group_size()),
                TextureRef::Movie { asset, .. } => self.movie_metas.get(asset).map(|m| SizeU32 {
                    width: m.width,
                    height: m.height,
                }),
                TextureRef::None | TextureRef::SolidBlack1x1 => {
                    src_node.layer.image_size().or_else(|| {
                        matches!(src_node.layer.texture, TextureRef::SolidBlack1x1).then_some(
                            SizeU32 {
                                width: 1,
                                height: 1,
                            },
                        )
                    })
                }
            };
        }

        if source_missing && blank_if_source_missing {
            snap_size = blank_size;
        }

        let mut snap_origin = None;
        if let Some(size) = snap_size {
            match snapshot_region_display(size, region) {
                Some((display, origin)) => {
                    snap_size = Some(display);
                    snap_origin = origin;
                }

                None => snap_size = None,
            }
        }
        if let Some(size) = snap_size {
            self.snapshot_sizes.insert(copy_id, size);
        }
        if let Some(origin) = snap_origin {
            self.snapshot_origins.insert(copy_id, origin);
        }

        self.snapshot_regions.insert(copy_id, region);
        if let Some(source) = snap_source {
            self.snapshot_sources.insert(copy_id, source);
        }
        if let Some(file) = snap_file {
            self.snapshot_files.insert(copy_id, file);
        }
        self.bind_copy(kind, source, dest, copy_id, status);
        self.prune_replaced_copy(dest, copy_id);
    }

    fn bind_copy(
        &mut self,
        kind: CopyKind,
        source: &LayerId,
        dest: &LayerId,
        copy_id: CopyId,
        status: OpStatus,
    ) {
        if kind == CopyKind::Copy && source != dest {
            let attrs = Arc::clone(&self.nodes[source].layer);
            if let Some(node) = self.nodes.get_mut(dest) {
                copy_attributes(&attrs, Arc::make_mut(&mut node.layer));
            }
        }
        if status == OpStatus::Executable && dest != source {
            self.clear_layer_texts(dest);
        }

        let copied_flag = (!matches!(kind, CopyKind::TexCopy | CopyKind::TexSsCopy))
            .then(|| self.nodes.get(source).is_some_and(|n| n.layer.alpha_aware));
        if let Some(node) = self.nodes.get_mut(dest) {
            let layer = Arc::make_mut(&mut node.layer);
            layer.texture = TextureRef::Snapshot(copy_id);
            if let Some(flag) = copied_flag {
                layer.alpha_aware = flag;
            }

            layer.kind = LayerKind::Image { size: None };
            layer.display_rect = Some(copy_id);
            layer.fill = None;
            layer.set_texture_status(match status {
                OpStatus::Executable => LayerStatus::Executable,
                OpStatus::Unimplemented(why) => LayerStatus::Unimplemented(why),
            });
        }
        self.invalidate_order(dest);
        if status != OpStatus::Executable {
            let why = match status {
                OpStatus::Unimplemented(why) => why,
                OpStatus::Executable => unreachable!(),
            };
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::COPY_UNSUPPORTED,
                    format!("{} not executed: {why}", kind.name()),
                ),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn cgact_transition(
        &mut self,
        from: &LayerId,
        to: Option<LayerId>,
        dst: Option<LayerId>,

        mask: Option<LayerId>,
        blend: i64,

        blend2: Option<i64>,
        x: Option<f64>,
        y: Option<f64>,

        is_t2: bool,
    ) {
        let action = if is_t2 {
            ImageAction::Other("transition2")
        } else {
            ImageAction::Other("transition")
        };
        let label = if is_t2 { "TRANSITION2" } else { "TRANSITION" };
        let dst_slot = if is_t2 { "ID4" } else { "ID3" };
        let Some(to) = to else {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::ARG_MISSING,
                    format!("{label} missing ID2 (the second source)"),
                ),
            );
            return;
        };
        let Some(dst) = dst else {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::ARG_MISSING,
                    format!("{label} missing {dst_slot} (the output layer)"),
                ),
            );
            return;
        };
        if is_t2 && mask.is_none() {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::ARG_MISSING,
                    "TRANSITION2 missing ID3 (the mask); no downgrade to TRANSITION",
                ),
            );
            return;
        }

        let sources = {
            let mut sources = vec![from, &to];
            if let Some(mask) = &mask {
                sources.push(mask);
            }
            sources
        };
        for id in &sources {
            if !self.nodes.contains_key(*id) {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("{label} source `{}` does not exist", id.display()),
                    ),
                );
                return;
            }
        }
        if !self.nodes.contains_key(&dst) {
            if !self.create_cgact_target(&dst, TextureRef::None, None) {
                return;
            }
        }
        if self.nodes.get(&dst).is_some_and(|n| n.layer.is_group()) {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::IMAGEOP_UNSUPPORTED,
                    format!("{label} output is a layer group: write-to-composite-texture semantics are not evidenced"),
                ),
            );
            return;
        }

        for id in &sources {
            let ok = self.nodes.get(*id).is_some_and(|n| {
                !n.layer.is_group()
                    && matches!(
                        n.layer.texture,
                        TextureRef::Asset(_)
                            | TextureRef::Snapshot(_)
                            | TextureRef::SolidBlack1x1
                            | TextureRef::Movie { .. }
                    )
                    && n.layer.texture_status == LayerStatus::Executable
                    && match &n.layer.texture {
                        TextureRef::Snapshot(sid) => self.snapshot_materializable(*sid, 8),
                        _ => true,
                    }
            });
            if !ok {
                let why = "gfx.imageop.copy_source.unsupported";
                if let Some(node) = self.nodes.get_mut(*id) {
                    Arc::make_mut(&mut node.layer)
                        .set_texture_status(LayerStatus::Unimplemented(why));
                }
                self.push_diag(
                    "CGACT",
                    error::unimplemented(
                        error::code::IMAGEOP_UNSUPPORTED,
                        format!(
                            "{label} source `{}` pixels cannot be resolved: {why}",
                            id.display()
                        ),
                    ),
                );
                return;
            }
        }
        let seq = self.next_texture_seq();
        let target_base = self.image_target_base(&dst);
        let (texts, texts_signature) = if from != &dst {
            self.source_text_snapshot(from)
        } else {
            (Vec::new(), 0)
        };

        self.push_image_log(ImageOp {
            seq,
            source: from.clone(),
            source2: Some(to.clone()),
            source3: mask.clone(),
            source_texture: None,
            target_base,
            target: Some(dst.clone()),
            texts,
            texts_signature,
            action,
            set: Some(EngineValue::Int(blend.clamp(0, 256))),
            set2: blend2.map(|v| EngineValue::Int(v.clamp(0, 256))),
            set_str: None,
            sx: None,
            sy: None,
            x,
            y,
            x2: None,
            y2: None,
            region_from_fixed: false,
            alpha_aware: false,

            source_alpha: 256,
            target_alpha: 256,
            resize_base: None,
            status: OpStatus::Executable,
        });
    }

    fn cgact_swap(&mut self, source: &LayerId, dest: &LayerId, image_only: bool) {
        if self.nodes.contains_key(source) && !self.nodes.contains_key(dest) {
            if !self.create_cgact_target(dest, TextureRef::None, None) {
                return;
            }
        }
        if !self.nodes.contains_key(source) || !self.nodes.contains_key(dest) {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!(
                        "SWAP source/target does not exist: `{}` / `{}`",
                        source.display(),
                        dest.display()
                    ),
                ),
            );
            return;
        }
        if self.nodes[source].layer.is_group() || self.nodes[dest].layer.is_group() {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::COPY_UNSUPPORTED,
                    "layer-group SWAP is not evidenced (image layers only)",
                ),
            );
            return;
        }

        let src = Arc::clone(&self.nodes[source].layer);
        let dst = Arc::clone(&self.nodes[dest].layer);
        {
            let Some(s) = self.nodes.get_mut(source) else {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "the SWAP source vanished during the swap: `{}`",
                            source.display()
                        ),
                    ),
                );
                return;
            };
            let layer = Arc::make_mut(&mut s.layer);
            layer.texture = dst.texture.clone();
            layer.fill = dst.fill;
            layer.texture_status = dst.texture_status;
            layer.alpha_aware = dst.alpha_aware;
            layer.kind = dst.kind.clone();
            layer.transform.x = dst.transform.x;
            layer.transform.y = dst.transform.y;
            layer.refresh_status();
        }
        {
            let Some(d) = self.nodes.get_mut(dest) else {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "the SWAP target vanished during the swap: `{}`",
                            dest.display()
                        ),
                    ),
                );
                return;
            };
            let layer = Arc::make_mut(&mut d.layer);
            layer.texture = src.texture.clone();
            layer.fill = src.fill;
            layer.texture_status = src.texture_status;
            layer.alpha_aware = src.alpha_aware;
            layer.kind = src.kind.clone();
            layer.transform.x = src.transform.x;
            layer.transform.y = src.transform.y;
            layer.refresh_status();
        }
        if !image_only {
            let swap_attrs = |a: &mut Layer, b: &Layer| {
                a.display_rect = b.display_rect;
                a.visible = b.visible;
                a.alpha = b.alpha;
                a.blend = b.blend;
                a.transition = b.transition.clone();
            };
            let Some(s) = self.nodes.get_mut(source) else {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "the SWAP source vanished during the attribute swap: `{}`",
                            source.display()
                        ),
                    ),
                );
                return;
            };
            swap_attrs(Arc::make_mut(&mut s.layer), &dst);
            let Some(d) = self.nodes.get_mut(dest) else {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "the SWAP target vanished during the attribute swap: `{}`",
                            dest.display()
                        ),
                    ),
                );
                return;
            };
            swap_attrs(Arc::make_mut(&mut d.layer), &src);

            self.invalidate_order(source);
            self.invalidate_order(dest);
        }

        for (texture, owner) in [(&src.texture, dest), (&dst.texture, source)] {
            if let TextureRef::Snapshot(id) = texture {
                if let Some(version) = self.frozen_pixels.get_mut(id) {
                    version.owner = owner.clone();
                }
            }
        }
        let src_texts = self.text_draws.remove(source);
        let dst_texts = self.text_draws.remove(dest);
        let texts_changed = src_texts.is_some() || dst_texts.is_some();
        if let Some(mut t) = src_texts {
            for d in &mut t.draws {
                d.target = dest.clone();
            }
            self.text_revision_seq = self.text_revision_seq.wrapping_add(1);
            t.revision = self.text_revision_seq;
            self.text_draws.insert(dest.clone(), t);
        }
        if let Some(mut t) = dst_texts {
            for d in &mut t.draws {
                d.target = source.clone();
            }
            self.text_revision_seq = self.text_revision_seq.wrapping_add(1);
            t.revision = self.text_revision_seq;
            self.text_draws.insert(source.clone(), t);
        }
        if texts_changed {
            self.bump_text_draws();
        }
    }

    fn cgact_text(
        &mut self,
        target: &LayerId,
        set: Option<EngineValue>,
        set_str: Option<Vec<u8>>,
        x: Option<f64>,
        y: Option<f64>,
        bno: Option<i64>,
    ) {
        if !self.nodes.contains_key(target) {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!(
                        "CGACT[TEXT] target layer `{}` does not exist",
                        target.display()
                    ),
                ),
            );
            return;
        }
        if self.nodes.get(target).is_some_and(|n| n.layer.is_group()) {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::IMAGEOP_UNSUPPORTED,
                    "CGACT[TEXT] target is a layer group: write-to-composite-texture semantics are not evidenced",
                ),
            );
            return;
        }

        let bytes = match set_str {
            Some(b) if !b.is_empty() => b,
            other => {
                let detail = if other.is_some() {
                    "CGACT[TEXT] SETSTR is an empty string: official draws nothing (the normal path when es_Text advances to a NUL or missing name)"
                } else {
                    "CGACT[TEXT] without SETSTR: official treats it as the argument table's empty-string default (draws nothing)"
                };
                self.push_diag("CGACT", error::verbose(error::code::TEXT_EMPTY, detail));
                return;
            }
        };

        let set = set.as_ref().and_then(EngineValue::as_int).unwrap_or(0);

        let codec = self.payload_codec(&bytes);
        let draw = TextDraw {
            target: target.clone(),
            bytes,
            codec,

            x: x.map(|v| v.round() as i64).unwrap_or(0),
            y: y.map(|v| v.round() as i64).unwrap_or(0),

            style: self.style.clone(),
            set,
            bno,
            image: None,
        };
        if self.paint_command_text(target, &draw) {
            return;
        }
        self.push_text_draw(target, draw);
    }

    /// The engine writes text into the layer buffer at the command (RE-EUPHORIA.md §7.9), so
    /// every style freezes here: the host's rasterizer lays the glyphs out with the renderer's
    /// own composer, outline passes, stroke, gradation and blend mode included. A draw it
    /// cannot lay out (a missing glyph, an image glyph) and the VM's current text surface stay
    /// with the renderer.
    fn paint_command_text(&mut self, target: &LayerId, draw: &TextDraw) -> bool {
        if self.text_rasterizer.is_none()
            || (self.text_surface.layer.as_ref() == Some(target)
                && !self.text_surface.glyphs.is_empty())
        {
            return false;
        }
        let Some(paint) = self
            .text_rasterizer
            .as_mut()
            .and_then(|rasterize| rasterize(draw))
        else {
            return false;
        };
        self.draw_pixels(target, paint.as_ref())
    }

    fn draw_pixels(&mut self, target: &LayerId, paint: &PixelPaint<'_>) -> bool {
        if !self.update_surface(target, None, SurfaceEdit::Draw(paint)) {
            return false;
        }
        self.glyph_chains.remove(target);
        self.next_texture_seq();
        true
    }

    fn push_text_draw(&mut self, target: &LayerId, draw: TextDraw) {
        let (dropped, changed) = {
            let texts = self.text_draws.entry(target.clone()).or_default();
            let before = texts.dropped;
            let changed = texts.push(draw);
            (texts.dropped - before, changed)
        };
        if changed {
            self.text_revision_seq = self.text_revision_seq.wrapping_add(1);
            let seq = self.text_revision_seq;
            if let Some(texts) = self.text_draws.get_mut(target) {
                texts.revision = seq;
            }
            self.bump_text_draws();
        }
        if dropped > 0 {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::TEXT_UNSUPPORTED,
                    format!(
                        "text draws for one layer hit the {MAX_TEXT_DRAWS_PER_LAYER} cap; dropped the oldest {dropped}",
                    ),
                ),
            );
        }
    }

    fn reclaim_glyph_chain(&mut self, dest: &LayerId) {
        let Some(chain) = self.glyph_chains.get(dest) else {
            return;
        };
        if !chain.merged {
            return;
        }
        let Some(copy_id) = chain.copy_id else {
            return;
        };
        let meido_seq = chain.meido_seq;
        let snap = TextureRef::Snapshot(copy_id);

        if let Some(seqs) = self.snapshot_reads.get(&copy_id) {
            if seqs.iter().any(|(seq, _)| Some(*seq) != meido_seq) {
                return;
            }
        }
        for (id, node) in &self.nodes {
            if id != dest && node.layer.texture == snap {
                return;
            }
        }
        for snapshot in self.screen_snapshots.values() {
            if snapshot.snapshot_textures.contains(&copy_id) {
                return;
            }
        }

        if let Ok(pos) = self.copy_log.binary_search_by_key(&copy_id, |c| c.id) {
            let removed = self.copy_log.remove(pos);
            self.index_forget_copy(&removed);
        }
        if let Some(seq) = meido_seq {
            if let Ok(pos) = self.image_log.binary_search_by_key(&seq, |op| op.seq) {
                let removed = self.image_log.remove(pos);
                self.index_forget_image(&removed);
            }
        }

        self.release_copy_metadata(copy_id);
    }

    fn release_copy_metadata(&mut self, copy_id: CopyId) {
        self.baked_copies.borrow_mut().remove(&copy_id);
        self.snapshot_sizes.remove(&copy_id);
        self.snapshot_origins.remove(&copy_id);
        self.snapshot_regions.remove(&copy_id);
        self.snapshot_files.remove(&copy_id);
        self.snapshot_sources.remove(&copy_id);
    }

    fn freeze_glyph_input(
        &self,
        source: &LayerId,
        region: CopyRegion,
    ) -> Result<Option<crate::FrozenSurface>, ()> {
        let Some(layer) = self.layer(source) else {
            return Ok(None);
        };
        if self.surface_has_pending_draws(source) {
            return Ok(None);
        }
        let TextureRef::Asset(key) = &layer.texture else {
            return Ok(self.layer_surface(source));
        };
        if let Some(asset) = self.resident_assets.freeze(key) {
            return Ok(Some(crate::FrozenSurface::Asset(asset)));
        }
        let Some(load) = self.glyph_loader.as_ref() else {
            return Ok(None);
        };
        if region == CopyRegion::Full
            && self
                .asset_size(key)
                .is_some_and(|s| s.width > 512 || s.height > 512)
        {
            return Ok(None);
        }
        let pixels = load(key).ok_or(())?;
        let asset =
            crate::FrozenAsset::from_pixels(std::rc::Rc::from(key.as_slice()), pixels).ok_or(())?;
        Ok(Some(crate::FrozenSurface::Asset(asset)))
    }

    fn freeze_cold_copy_input(&self, source: &LayerId) -> Option<crate::FrozenSurface> {
        let layer = self.layer(source)?;
        let TextureRef::Asset(key) = &layer.texture else {
            return None;
        };
        if self
            .asset_size(key)
            .or_else(|| layer.image_size())
            .is_some_and(|size| {
                u64::from(size.width) * u64::from(size.height) > 128 * 1024 * 1024 / 4
            })
        {
            return None;
        }
        let pixels = self.glyph_loader.as_ref()?(key)?;
        crate::FrozenAsset::from_pixels(std::rc::Rc::from(key.as_slice()), pixels)
            .map(crate::FrozenSurface::Asset)
    }

    fn glyph_cell_candidate(
        &self,
        source: &LayerId,
        dest: &LayerId,
        x: Option<f64>,
        y: Option<f64>,
        x2: Option<f64>,
        y2: Option<f64>,
    ) -> Option<GlyphChain> {
        if source == dest {
            return None;
        }

        if self
            .text_draws
            .get(source)
            .is_some_and(|texts| !texts.draws.is_empty())
        {
            return None;
        }
        let region = match (x, y, x2, y2) {
            (None, None, None, None) => None,
            (Some(x), Some(y), Some(x2), Some(y2)) => {
                let (cx, cy) = (x.round() as i64, y.round() as i64);
                let (cw, ch) = (x2.round() as i64 - cx + 1, y2.round() as i64 - cy + 1);
                if cx < 0 || cy < 0 || !(1..=512).contains(&cw) || !(1..=512).contains(&ch) {
                    return None;
                }
                Some((cx as u32, cy as u32, cw as u32, ch as u32))
            }
            _ => return None,
        };

        let (asset, snapshot_cell, snapshot_size) =
            match self.nodes.get(source).map(|n| &n.layer.texture) {
                Some(TextureRef::Asset(key)) => (key.clone(), None, None),
                Some(TextureRef::Snapshot(parent)) if region.is_none() => {
                    let key = self.snapshot_files.get(parent)?.clone();
                    let size = self.snapshot_display_size(*parent)?;
                    let (ox, oy) = self.snapshot_origins.get(parent).copied().unwrap_or((0, 0));
                    if ox < 0 || oy < 0 || size.width == 0 || size.height == 0 {
                        return None;
                    }
                    (
                        key,
                        Some((ox as u32, oy as u32, size.width, size.height)),
                        Some(size),
                    )
                }
                _ => return None,
            };
        let dest_node = self.nodes.get(dest)?;
        if dest_node.layer.is_group() {
            return None;
        }

        let known = self.glyph_chains.contains_key(dest);
        let empty = known
            || matches!(
                dest_node.layer.texture,
                TextureRef::SolidBlack1x1 | TextureRef::None
            );
        if !empty {
            return None;
        }

        if let Some(cell) = region {
            return Some(GlyphChain {
                asset,
                cell: Some(cell),
                width: cell.2,
                height: cell.3,
                tint: None,
                copy_id: None,
                meido_seq: None,
                merged: false,
            });
        }

        if let (Some(cell), Some(size)) = (snapshot_cell, snapshot_size) {
            return Some(GlyphChain {
                asset,
                cell: Some(cell),
                width: size.width,
                height: size.height,
                tint: None,
                copy_id: None,
                meido_seq: None,
                merged: false,
            });
        }
        let size = self.asset_sizes.get(&asset).copied()?;
        if size.width == 0 || size.height == 0 || size.width > 512 || size.height > 512 {
            return None;
        }
        Some(GlyphChain {
            asset,
            cell: None,
            width: size.width,
            height: size.height,
            tint: None,
            copy_id: None,
            meido_seq: None,
            merged: false,
        })
    }

    fn derive_chain_from_layer_asset(&self, source: &LayerId) -> Option<GlyphChain> {
        let node = self.nodes.get(source)?;
        if node.layer.is_group() {
            return None;
        }
        let TextureRef::Asset(key) = &node.layer.texture else {
            return None;
        };
        let tail = self.layer_tail.get(source);
        if tail.is_some_and(|tail| tail.last_non_meido_seq > 0) {
            return None;
        }
        let (meido_seq, tint) = match tail.and_then(|tail| tail.last_meido) {
            Some((seq, tint)) => (Some(seq), tint),

            None => return None,
        };
        Some(GlyphChain {
            asset: key.clone(),
            cell: None,

            width: 0,
            height: 0,
            tint,
            copy_id: None,
            meido_seq,
            merged: false,
        })
    }

    fn lookup_copy(&self, id: CopyId) -> Option<&CopyOp> {
        let index = self.copy_log.binary_search_by_key(&id, |c| c.id).ok()?;
        self.copy_log.get(index)
    }

    fn derive_chain_from_copy(&self, dest: &LayerId) -> Result<GlyphChain, &'static str> {
        let node = self.nodes.get(dest).ok_or("dest missing")?;
        if node.layer.is_group() {
            return Err("dest is group");
        }
        let TextureRef::Snapshot(copy_id) = node.layer.texture else {
            return Err("dest texture not snapshot");
        };
        let copy = self.lookup_copy(copy_id).ok_or("producer missing")?;
        if copy.status != OpStatus::Executable {
            return Err("copy not executable");
        }
        if &copy.dest != dest {
            return Err("copy dest mismatch");
        }
        if !matches!(copy.kind, CopyKind::Copy | CopyKind::Copy2) {
            return Err("copy kind");
        }
        if !copy.texts.is_empty() {
            return Err("copy froze texts");
        }
        if !matches!(copy.source, CopySource::Layer(_)) {
            return Err("copy source not layer");
        }
        if self
            .layer_tail
            .get(dest)
            .is_some_and(|tail| tail.last_non_meido_seq > copy.seq)
        {
            return Err("later non-meido write");
        }

        let (asset, cell, width, height) = match (copy.source_texture.as_ref(), &copy.region) {
            (Some(TextureRef::Asset(key)), CopyRegion::Full) => {
                let size = self
                    .snapshot_sizes
                    .get(&copy_id)
                    .copied()
                    .or_else(|| self.asset_sizes.get(key).copied());
                match size {
                    Some(size) => (key.clone(), None, size.width, size.height),
                    None => (key.clone(), None, 0, 0),
                }
            }
            (Some(TextureRef::Asset(key)), CopyRegion::Partial { x, y, x2, y2 }) => {
                let (cx, cy) = (x.unwrap_or(0), y.unwrap_or(0));
                let (cx2, cy2) = (x2.unwrap_or(cx), y2.unwrap_or(cy));
                if cx < 0 || cy < 0 || cx2 < cx || cy2 < cy {
                    return Err("region invalid");
                }
                let (cw, ch) = ((cx2 - cx + 1) as u32, (cy2 - cy + 1) as u32);
                if cw == 0 || ch == 0 || cw > 4096 || ch > 4096 {
                    return Err("region out of range");
                }
                (key.clone(), Some((cx as u32, cy as u32, cw, ch)), cw, ch)
            }
            (Some(TextureRef::Snapshot(parent)), CopyRegion::Full) => {
                let key = self
                    .snapshot_files
                    .get(parent)
                    .ok_or("snapshot source not a single asset")?
                    .clone();
                let size = self
                    .snapshot_display_size(*parent)
                    .ok_or("snapshot size unknown")?;
                let (ox, oy) = self.snapshot_origins.get(parent).copied().unwrap_or((0, 0));
                if ox < 0 || oy < 0 || size.width == 0 || size.height == 0 {
                    return Err("snapshot region invalid");
                }
                (
                    key,
                    Some((ox as u32, oy as u32, size.width, size.height)),
                    size.width,
                    size.height,
                )
            }
            (Some(TextureRef::Snapshot(_)), _) => return Err("snapshot source with region"),
            _ => return Err("source texture not asset"),
        };

        if cell.is_some() && (width == 0 || height == 0) {
            return Err("zero size");
        }
        let (meido_seq, tint) = match self.layer_tail.get(dest).and_then(|tail| tail.last_meido) {
            Some((seq, tint)) if seq > copy.seq => (Some(seq), tint),
            _ => (None, None),
        };
        Ok(GlyphChain {
            asset,
            cell,
            width,
            height,
            tint,
            copy_id: Some(copy_id),
            meido_seq,
            merged: false,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn lower_glyph_chain(
        &mut self,
        action: &ImageAction,
        source: &LayerId,
        target: Option<&LayerId>,
        explicit_target: bool,
        set: Option<&EngineValue>,
        sx: Option<f64>,
        sy: Option<f64>,
        x: Option<f64>,
        y: Option<f64>,
    ) -> bool {
        if action.is_scale() {
            if let (false, Some((w, h))) = (explicit_target, sx.zip(sy)) {
                if let Some(chain) = self.glyph_chains.get_mut(source) {
                    if w > 0.0 && h > 0.0 && w <= 4096.0 && h <= 4096.0 {
                        chain.width = w.round() as u32;
                        chain.height = h.round() as u32;
                        return true;
                    }
                }
            }
            let Some(t) = target else { return false };

            let Some((w, h)) = sx.zip(sy) else {
                return false;
            };

            if !(w > 0.0 && h > 0.0 && w <= 4096.0 && h <= 4096.0) {
                return false;
            }
            let Some(src) = self.nodes.get(source) else {
                return false;
            };
            let TextureRef::Asset(asset) = &src.layer.texture else {
                return false;
            };
            let empty = self.nodes.get(t).is_some_and(|n| {
                matches!(
                    n.layer.texture,
                    TextureRef::SolidBlack1x1 | TextureRef::None
                )
            });
            if !empty {
                return false;
            }
            self.glyph_chains.insert(
                t.clone(),
                GlyphChain {
                    asset: asset.clone(),
                    cell: None,
                    width: w.round() as u32,
                    height: h.round() as u32,
                    tint: None,
                    copy_id: None,
                    meido_seq: None,
                    merged: false,
                },
            );

            return false;
        }
        if action.is_meido() {
            let t = target.unwrap_or(source);
            if let Some(chain) = self.glyph_chains.get_mut(t) {
                chain.tint = set
                    .and_then(EngineValue::as_int)
                    .map(|v| (v as u32) & 0x00ff_ffff);
            }
            return false;
        }
        if matches!(action, ImageAction::Merge | ImageAction::Merge2) {
            let Some(t) = target else { return false };

            if t == source || !self.nodes.contains_key(t) {
                return false;
            }

            if let Some(TextureRef::Snapshot(id)) = self.layer(source).map(|l| &l.texture) {
                if self.frozen_pixels.get(id).is_some_and(|v| v.tinted_glyph) {
                    if self.layer(source).is_none_or(|l| l.alpha < 256)
                        || self.layer(t).is_none_or(|l| l.alpha < 256)
                    {
                        return false;
                    }
                    let Some(crate::FrozenSurface::Asset(asset)) = self.layer_surface(source)
                    else {
                        return false;
                    };
                    let glyph = crate::surface::glyph::ImageGlyph::from_tinted(asset.pixels());
                    let (x, y) = (
                        x.unwrap_or_default().round() as i64,
                        y.unwrap_or_default().round() as i64,
                    );
                    return self.draw_pixels(t, &glyph.at(x, y));
                }
            }
            if !self.glyph_chains.contains_key(source) {
                if let Some(chain) = self.derive_chain_from_layer_asset(source) {
                    self.glyph_chains.insert(source.clone(), chain);
                } else if matches!(
                    self.nodes.get(source).map(|n| &n.layer.texture),
                    Some(TextureRef::Snapshot(id)) if self.frozen_surface(*id).is_none()
                ) {
                    match self.derive_chain_from_copy(source) {
                        Ok(chain) => {
                            self.glyph_chains.insert(source.clone(), chain);
                        }
                        Err(reason) => {
                            if self.chain_diag_budget > 0 {
                                self.chain_diag_budget -= 1;
                                self.push_diag(
                                    "CGACT",
                                    error::recoverable(
                                        error::code::PERF,
                                        format!(
                                            "glyph chain derivation missed `{}`: {reason}",
                                            source.display()
                                        ),
                                    ),
                                );
                            }
                        }
                    }
                }
            }
            let Some(chain) = self.glyph_chains.get(source).cloned() else {
                return false;
            };

            let src_alpha = self.nodes.get(source).map(|n| n.layer.alpha).unwrap_or(256);
            let dst_alpha = self.nodes.get(t).map(|n| n.layer.alpha).unwrap_or(256);
            if src_alpha < 256 || dst_alpha < 256 {
                return false;
            }
            let draw = TextDraw {
                target: t.clone(),
                bytes: Vec::new(),
                codec: self.current_text_codec(),
                x: x.map(|v| v.round() as i64).unwrap_or(0),
                y: y.map(|v| v.round() as i64).unwrap_or(0),
                style: self.style.clone(),
                set: 0,
                bno: None,
                image: Some(crate::text::TextImage {
                    asset: chain.asset,
                    cell: chain.cell,
                    width: chain.width,
                    height: chain.height,
                    tint: chain.tint,
                }),
            };
            if glyph_trace() {
                if let Some(image) = &draw.image {
                    self.push_diag(
                        "CGACT",
                        error::verbose(
                            error::code::TEXT_IMAGE_GLYPH,
                            format!(
                                "external glyph chain fallback: {} -> {} asset={} cell={:?} {}x{} tint={:?} at ({},{})",
                                source.display(),
                                t.display(),
                                String::from_utf8_lossy(&image.asset),
                                image.cell,
                                image.width,
                                image.height,
                                image.tint,
                                draw.x,
                                draw.y
                            ),
                        ),
                    );
                }
            }
            let painted = draw.image.as_ref().is_some_and(|image| {
                let Some(asset) = self.resident_assets.freeze(&image.asset) else {
                    return false;
                };
                let Some(glyph) = crate::surface::glyph::ImageGlyph::new(image, asset.pixels())
                else {
                    return false;
                };
                let paint = glyph.at(draw.x, draw.y);
                self.draw_pixels(t, &paint)
            });
            if !painted {
                self.push_text_draw(t, draw);
            }

            if let Some(chain) = self.glyph_chains.get_mut(source) {
                chain.merged = true;
            }
            return true;
        }

        if let Some(t) = target {
            self.glyph_chains.remove(t);
        } else {
            self.glyph_chains.remove(source);
        }
        false
    }

    fn image_target_base(&self, target: &LayerId) -> Option<ImageTargetBase> {
        self.nodes.get(target).map(|n| ImageTargetBase {
            texture: n.layer.texture.clone(),
            fill: n.layer.fill,
            size: n.layer.image_size(),
        })
    }

    fn source_text_snapshot(&self, source: &LayerId) -> (Vec<TextDraw>, u64) {
        let Some(texts) = self.text_draws.get(source) else {
            return (Vec::new(), 0);
        };
        if texts.draws.is_empty() {
            return (Vec::new(), 0);
        }
        let mut signature = 0xcbf2_9ce4_8422_2325_u64;
        for draw in &texts.draws {
            signature ^= draw.fingerprint();
            signature = signature.wrapping_mul(0x100_0000_01b3);
        }
        (texts.draws.iter().cloned().collect(), signature)
    }

    fn set_scaled_size(&mut self, id: &LayerId, size: SizeU32) {
        if let Some(node) = self.nodes.get_mut(id) {
            let layer = Arc::make_mut(&mut node.layer);
            layer.kind = LayerKind::Image { size: Some(size) };
            layer.display_rect = None;
            self.invalidate_order(id);
        }
    }

    fn scale_identity(edit: &SurfaceEdit<'_>) -> Option<ScaleEdit> {
        match edit {
            SurfaceEdit::Scale(_, size, linear, region) => Some(ScaleEdit::Scale {
                size: *size,
                linear: *linear,
                region: *region,
            }),
            SurfaceEdit::ScaleHundredths(_, size, region) => Some(ScaleEdit::Hundredths {
                size: *size,
                region: *region,
            }),
            SurfaceEdit::Size4(_, size, region, supersample) => Some(ScaleEdit::Size4 {
                size: *size,
                region: *region,
                supersample: *supersample,
            }),
            _ => None,
        }
    }

    fn update_surface(
        &mut self,
        target: &LayerId,
        flag: Option<bool>,
        edit: SurfaceEdit<'_>,
    ) -> bool {
        let Some(layer) = self.layer(target) else {
            return false;
        };
        if layer.texture_status != LayerStatus::Executable
            || self.image_target_counts.contains_key(target)
            || self.baked_images.borrow().contains_key(target)
        {
            return false;
        }
        let solid = matches!(layer.texture, TextureRef::SolidBlack1x1);
        let previous = match layer.texture {
            TextureRef::Snapshot(id) if self.frozen_surface(id).is_some() => Some(id),
            TextureRef::Snapshot(_) | TextureRef::Movie { .. } | TextureRef::Offscreen(_) => {
                return false;
            }
            _ => None,
        };
        let surface = match (previous, solid, &edit) {
            (_, _, SurfaceEdit::PageClear) => self
                .layer_surface_size(target)
                .and_then(|size| crate::FrozenFill::new(size, [0; 4]))
                .map(crate::FrozenSurface::Fill),
            (
                _,
                _,
                SurfaceEdit::Scale(input, ..)
                | SurfaceEdit::ScaleHundredths(input, ..)
                | SurfaceEdit::Size4(input, ..)
                | SurfaceEdit::Rotation(input, ..)
                | SurfaceEdit::Resize(input, ..),
            ) => self.layer_surface(input),
            (_, _, SurfaceEdit::Meido(_)) => {
                match self.freeze_glyph_input(target, CopyRegion::Full) {
                    Ok(surface) => surface,
                    Err(()) if self.layer_surface(target).is_some() => {
                        return false;
                    }
                    Err(()) => {
                        self.push_diag(
                            "CGACT",
                            error::recoverable(
                                error::code::TEXTURE_MISSING,
                                format!("MEIDO could not freeze `{}`", target.display()),
                            ),
                        );
                        return true;
                    }
                }
            }
            (_, _, SurfaceEdit::Draw(_) | SurfaceEdit::Merge(..)) => {
                self.layer_surface_with(target, Some(&edit))
            }
            (_, _, SurfaceEdit::Mask(_)) => self.layer_surface(target),
            (Some(id), _, _) => self.frozen_surface(id).cloned(),
            (_, true, SurfaceEdit::Repaint(_, None)) => crate::FrozenFill::new(
                layer.image_size().unwrap_or(SizeU32 {
                    width: 1,
                    height: 1,
                }),
                layer.fill.unwrap_or_default(),
            )
            .map(crate::FrozenSurface::Fill),
            _ => self.layer_surface(target),
        };
        let Some(surface) = surface else {
            return false;
        };
        let rotation_source = match &edit {
            SurfaceEdit::Rotation(input, ..) => self.layer_surface(input),
            _ => None,
        };
        let canvas = surface.canvas();
        if matches!(edit, SurfaceEdit::Meido(_)) && !surface.can_tint_glyph() {
            return false;
        }
        if matches!(&edit, SurfaceEdit::Mask(mask) if mask.canvas() != canvas) {
            return false;
        }
        if u64::from(canvas.width) * u64::from(canvas.height) > 128 * 1024 * 1024 / 4
            || self.image_log.iter().any(|op| {
                op.source2.as_ref() == Some(target) || op.source3.as_ref() == Some(target)
            })
        {
            return false;
        }
        let cross_file = match edit {
            SurfaceEdit::Scale(input, ..) | SurfaceEdit::ScaleHundredths(input, ..)
                if input != target =>
            {
                Some(match &layer.texture {
                    TextureRef::Asset(key) => Some(std::rc::Rc::<[u8]>::from(key.as_slice())),
                    TextureRef::Snapshot(id) => self
                        .frozen_surface(*id)
                        .and_then(|s| s.source_file().cloned()),
                    _ => None,
                })
            }
            _ => None,
        };
        let tinted_glyph = match edit {
            SurfaceEdit::Meido(_) => true,
            SurfaceEdit::Scale(input, ..) if input == target => previous
                .and_then(|id| self.frozen_pixels.get(&id))
                .is_some_and(|version| version.tinted_glyph),
            _ => false,
        };

        let identity = Self::scale_identity(&edit)
            .filter(|_| matches!(surface, crate::FrozenSurface::Asset(_)))
            .map(|key| {
                let source = match &edit {
                    SurfaceEdit::Scale(input, ..)
                    | SurfaceEdit::ScaleHundredths(input, ..)
                    | SurfaceEdit::Size4(input, ..) => {
                        self.nodes.get(*input).map(|n| n.layer.texture.clone())
                    }
                    _ => None,
                };
                (key, source)
            })
            .and_then(|(key, source)| source.map(|source| (key, source)));
        if let Some((key, ref source)) = identity {
            let current = self.image_results.get(target);
            if current.is_some_and(|last| {
                last.edit == key
                    && last.source == *source
                    && matches!(self.nodes.get(target).map(|n| &n.layer.texture), Some(TextureRef::Snapshot(id)) if *id == last.result)
            }) {
                if let Some(value) = flag {
                    if let Some(node) = self.nodes.get_mut(target) {
                        Arc::make_mut(&mut node.layer).alpha_aware = value;
                    }
                }
                return true;
            }
        }
        // The same scale of the same immutable input (asset key or frozen version) yields
        // the same pixels for every target; reuse a result still held by another layer.
        let shared = identity.as_ref().and_then(|(key, source)| {
            self.image_results
                .values()
                .find(|result| result.edit == *key && result.source == *source)
                .map(|result| result.result)
                .filter(|id| Some(*id) != previous && self.frozen_pixels.contains_key(id))
        });
        if let Some(previous) = previous {
            let pinned = self.snapshot_reads.contains_key(&previous)
                || Self::indirect_readers(&self.screen_snapshots, &self.copy_log, &self.image_log)
                    .any(|id| id == previous);
            if !pinned {
                self.frozen_pixels.remove(&previous);
            }
        }
        let next = match edit {
            SurfaceEdit::PageClear => surface,
            SurfaceEdit::Meido(gain) => surface.tint_glyph(gain),
            SurfaceEdit::Draw(paint) => {
                surface.edit_pixels(|dst| paint(&mut dst.rgba, dst.width, dst.height))
            }
            SurfaceEdit::Rotation(_, degrees, reuse) => {
                let Some(source) = rotation_source else {
                    return false;
                };
                surface.rotated(&source, degrees, reuse)
            }
            SurfaceEdit::Resize(_, x, y, x2, y2) => match surface.resized(x, y, x2, y2) {
                Some(resized) => resized,
                None => {
                    self.push_diag(
                        "CGACT",
                        error::recoverable(
                            error::code::IMAGEOP_UNSUPPORTED,
                            "RESIZE result dimensions out of range",
                        ),
                    );
                    return false;
                }
            },
            SurfaceEdit::Scale(_, size, linear, region) => {
                let mut result = match shared {
                    Some(id) => self.frozen_pixels[&id].surface.clone(),
                    None => surface.scaled(size, linear, region, self.config.scale_profile),
                };
                if let Some(file) = cross_file {
                    self.glyph_chains.remove(target);
                    result.set_source_file(file);
                }
                result
            }
            SurfaceEdit::ScaleHundredths(_, size, region) => match shared {
                Some(id) => self.frozen_pixels[&id].surface.clone(),
                None => surface.scaled_hundredths(size, region, self.config.scale_profile),
            },
            SurfaceEdit::Size4(_, size, region, supersample) => match shared {
                Some(id) => self.frozen_pixels[&id].surface.clone(),
                None if supersample => match surface.size4_supersample(size, region) {
                    Some(next) => next,
                    None => return false,
                },
                None => match surface.size4(size, region, self.config.scale_profile) {
                    Some(next) => next,
                    None => return false,
                },
            },
            SurfaceEdit::Mask(mask) => surface.masked(mask),
            SurfaceEdit::Merge(upper, blend) => surface.merged(upper, blend),
            SurfaceEdit::Transform(transform) => surface.transform(transform),
            SurfaceEdit::Repaint(paint, region) => surface.repaint(paint, region),
        };
        if solid {
            if let crate::FrozenSurface::Fill(fill) = &next {
                if fill.canvas == fill.covered && fill.source_file.is_none() {
                    let layer = Arc::make_mut(
                        &mut self.nodes.get_mut(target).expect("surface target").layer,
                    );
                    layer.fill = Some(fill.rgba);
                    if let Some(value) = flag {
                        layer.alpha_aware = value;
                    }
                    self.clear_layer_texts(target);
                    return true;
                }
            }
        }
        let id = CopyId(self.next_copy());
        self.frozen_pixels.insert(
            id,
            FrozenVersion {
                owner: target.clone(),
                surface: next,
                tinted_glyph,
            },
        );
        let layer = Arc::make_mut(&mut self.nodes.get_mut(target).expect("surface target").layer);
        // The compositor's view of the transparency flag comes from the asset's alpha channel
        // while the layer shows the file; a frozen version carries no such metadata, so the
        // flag moves onto the layer before the texture changes.
        if let TextureRef::Asset(key) = &layer.texture {
            layer.alpha_aware |= self.resident_assets.has_alpha_channel(key);
        }
        layer.texture = TextureRef::Snapshot(id);
        layer.fill = None;
        if previous.is_some() && layer.display_rect == previous {
            layer.display_rect = Some(id);
        }
        if let Some(value) = flag {
            layer.alpha_aware = value;
        }
        if let Some((edit, source)) = identity {
            self.image_results.insert(
                target.clone(),
                ImageResult {
                    edit,
                    source,
                    result: id,
                },
            );
        }
        self.clear_layer_texts(target);
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn cgact_image(
        &mut self,
        name: &str,
        action: ImageAction,
        source: &LayerId,
        target: Option<LayerId>,
        set: Option<EngineValue>,
        set2: Option<EngineValue>,
        set_str: Option<Vec<u8>>,
        sx: Option<f64>,
        sy: Option<f64>,
        mut x: Option<f64>,
        mut y: Option<f64>,
        mut x2: Option<f64>,
        mut y2: Option<f64>,
        region_from_fixed: bool,
    ) {
        if !self.nodes.contains_key(source) {
            if !self.nodes.contains_key(source) {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("image-op source `{}` does not exist", source.display()),
                    ),
                );
                return;
            }
        }

        let explicit_target = target.is_some();
        let target = target.or_else(|| Some(source.clone()));
        if let Some(t) = &target {
            if !self.nodes.contains_key(t) {
                // RECTPAINT2 and the three flips never read the target: the engine still
                // creates a missing ID2 with the source's dimensions (`cgact_implicit_vectors`).
                let size = matches!(
                    action,
                    ImageAction::RectPaint2
                        | ImageAction::Reverse
                        | ImageAction::Horizontal
                        | ImageAction::Vertical
                )
                .then(|| self.layer_surface_size(source))
                .flatten();
                if !self.create_cgact_target(t, TextureRef::SolidBlack1x1, size) {
                    return;
                }
            }
            if self.nodes.get(t).is_some_and(|n| n.layer.is_group()) {
                self.push_diag(
                    "CGACT",
                    error::unimplemented(
                        error::code::IMAGEOP_UNSUPPORTED,
                        "image-op target is a layer group: write-to-composite-texture semantics are not evidenced",
                    ),
                );
                return;
            }
        }

        if action.is_meido()
            && !explicit_target
            && [sx, sy, x, y, x2, y2].iter().all(Option::is_none)
            && set2.is_none()
            && set_str.is_none()
            && !self.glyph_chains.contains_key(source)
            && self
                .layer(source)
                .is_some_and(|layer| match &layer.texture {
                    TextureRef::Asset(_) => true,
                    TextureRef::Snapshot(id) => {
                        self.frozen_surface(*id)
                            .is_some_and(|surface| match surface {
                                crate::FrozenSurface::Fill(_) => true,
                                crate::FrozenSurface::Asset(_) => surface.source_file().is_some(),
                            })
                    }
                    _ => false,
                })
        {
            if let Some(gain) = set.as_ref().and_then(EngineValue::as_int) {
                if self.update_surface(source, None, SurfaceEdit::Meido(gain)) {
                    self.next_texture_seq();
                    return;
                }
            }
        }

        if self.lower_glyph_chain(
            &action,
            source,
            target.as_ref(),
            explicit_target,
            set.as_ref(),
            sx,
            sy,
            x,
            y,
        ) {
            return;
        }

        let region_whole = region_covers_whole(
            self.nodes.get(source).and_then(|n| n.layer.image_size()),
            x,
            y,
            x2,
            y2,
        );
        let explicit_target = target.is_some();
        let target = target.or_else(|| Some(source.clone()));
        if action == ImageAction::Rotation
            && [sx, sy, x, y, x2, y2].iter().all(Option::is_none)
            && set2.is_none()
            && set_str.is_none()
            && !self.glyph_chains.contains_key(source)
        {
            if let Some(degrees) = set.as_ref().and_then(EngineValue::as_int) {
                let reuse = target.as_ref() != Some(source);
                if self.update_surface(
                    target.as_ref().unwrap(),
                    None,
                    SurfaceEdit::Rotation(source, degrees, reuse),
                ) {
                    if let Some(node) = self.nodes.get_mut(target.as_ref().unwrap()) {
                        Arc::make_mut(&mut node.layer).alpha_aware = degrees % 180 != 0;
                    }
                    self.next_texture_seq();
                    return;
                }
            }
        }
        let target_base = target
            .as_ref()
            .and_then(|target| self.image_target_base(target));
        let status = if matches!(
            action,
            ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3
        ) {
            if explicit_target && target.as_ref() != Some(source) {
                OpStatus::Unimplemented("gfx.imageop.id2.unsupported")
            } else {
                match rect_paint_precheck(self.nodes.get(source), &set, &set2, &set_str, sx, sy) {
                    Ok(()) => OpStatus::Executable,
                    Err(reason) => OpStatus::Unimplemented(reason),
                }
            }
        } else if let Some(transform) = crate::surface::PixelTransform::from_action(&action) {
            if explicit_target && target.as_ref() != Some(source) {
                OpStatus::Unimplemented("gfx.imageop.id2.unsupported")
            } else if x.is_some() || y.is_some() || x2.is_some() || y2.is_some() {
                OpStatus::Unimplemented("gfx.imageop.region.unsupported")
            } else {
                match self
                    .nodes
                    .get(source)
                    .map(|n| (&n.layer.texture, n.layer.texture_status))
                {
                    Some((
                        texture @ (TextureRef::Snapshot(_)
                        | TextureRef::Asset(_)
                        | TextureRef::SolidBlack1x1),
                        LayerStatus::Executable,
                    )) => {
                        let snapshot = matches!(texture, TextureRef::Snapshot(_));
                        if self.update_surface(source, None, SurfaceEdit::Transform(transform)) {
                            self.next_texture_seq();
                            return;
                        }
                        if snapshot {
                            OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported")
                        } else {
                            OpStatus::Executable
                        }
                    }
                    Some((TextureRef::Movie { .. }, LayerStatus::Executable)) => {
                        OpStatus::Executable
                    }
                    _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
                }
            }
        } else if action.is_scale() {
            match (sx, sy) {
                (Some(w), Some(h)) if w > 0.0 && h > 0.0 => match self.nodes.get(source) {
                    Some(n)
                        if matches!(
                            n.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        ) && n.layer.texture_status == LayerStatus::Executable =>
                    {
                        OpStatus::Executable
                    }
                    _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
                },
                _ => OpStatus::Unimplemented("gfx.imageop.size.missing"),
            }
        } else if action.is_layer_composite() {
            let upper = self.nodes.get(source);
            match (upper, target.as_ref().and_then(|t| self.nodes.get(t))) {
                (Some(upper), Some(lower))
                    if lower.layer.texture_status == LayerStatus::Executable
                        && upper.layer.texture_status == LayerStatus::Executable
                        && matches!(
                            lower.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        )
                        && matches!(
                            upper.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        ) =>
                {
                    OpStatus::Executable
                }
                _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
            }
        } else if action.is_in_place_filter() {
            let trim_mask = if action.is_trim() {
                set.as_ref().and_then(EngineValue::as_int)
            } else {
                None
            };
            if explicit_target && target.as_ref() != Some(source) && !action.is_in_place_filter() {
                OpStatus::Unimplemented("gfx.imageop.id2.unsupported")
            } else if action.is_trim() && set.is_some() && trim_mask.is_none() {
                OpStatus::Unimplemented("gfx.imageop.set.type")
            } else if action.is_trim() && trim_mask.is_some_and(|v| !(0..=15).contains(&v)) {
                OpStatus::Unimplemented("gfx.imageop.set.range")
            } else if (x.is_some() || y.is_some() || x2.is_some() || y2.is_some())
                && !action.is_resize()
            {
                OpStatus::Unimplemented("gfx.imageop.region.unsupported")
            } else {
                match self.nodes.get(source) {
                    Some(n)
                        if matches!(
                            n.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        ) && n.layer.texture_status == LayerStatus::Executable =>
                    {
                        OpStatus::Executable
                    }
                    _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
                }
            }
        } else {
            OpStatus::Unimplemented("gfx.imageop.unsupported")
        };
        let executable = status == OpStatus::Executable;
        let color_only = action.is_color_filter();

        let keeps_text_on_composite = matches!(
            &action,
            ImageAction::Merge
                | ImageAction::Merge2
                | ImageAction::Other("xor")
                | ImageAction::Other("and")
                | ImageAction::Other("mask_alpha")
        );
        let seq = self.next_texture_seq();
        let image_action = action.clone();
        let flag_effect = paint_flag(&image_action, set.as_ref(), region_whole);

        let source_texture = self
            .nodes
            .get(source)
            .map(|n| n.layer.texture.clone())
            .filter(|t| !matches!(t, TextureRef::None));

        let alpha_aware = self.nodes.get(source).is_some_and(|n| n.layer.alpha_aware);

        let source_layer_alpha = self.nodes.get(source).map(|n| n.layer.alpha).unwrap_or(256);

        let target_layer_alpha = target
            .as_ref()
            .or(Some(source))
            .and_then(|id| self.nodes.get(id))
            .map(|n| n.layer.alpha)
            .unwrap_or(256);

        let scaled_size = sx
            .zip(sy)
            .filter(|_| executable && image_action.is_scale())
            .map(|(w, h)| SizeU32 {
                width: w.round() as u32,
                height: h.round() as u32,
            });
        let scale_source_alpha = image_action.is_scale()
            && self
                .nodes
                .get(source)
                .is_some_and(|node| self.layer_pixel_alpha(&node.layer));
        if executable {
            if matches!(image_action, ImageAction::Merge | ImageAction::Merge2)
                && [sx, sy, x2, y2].iter().all(Option::is_none)
                && set.is_none()
                && set2.is_none()
                && set_str.is_none()
            {
                if let (Some(dest), Some(upper)) = (target.as_ref(), self.layer_surface(source)) {
                    let blend = crate::surface::merge::Blend {
                        second: image_action == ImageAction::Merge2,
                        offset: (
                            x.unwrap_or_default().round() as i64,
                            y.unwrap_or_default().round() as i64,
                        ),
                        src_alpha: source_layer_alpha.clamp(0, 256) as u32,
                        dst_alpha: target_layer_alpha.clamp(0, 256) as u32,
                    };
                    if self.update_surface(dest, None, SurfaceEdit::Merge(&upper, blend)) {
                        self.glyph_chains.remove(dest);
                        return;
                    }
                }
            }
            if let (Some(size), Some(dest)) = (scaled_size, target.as_ref()) {
                let region = match (x, y, x2, y2) {
                    (Some(x), Some(y), Some(x2), Some(y2)) if x <= x2 && y <= y2 => {
                        let coords = [x, y, x2, y2];
                        coords
                            .iter()
                            .all(|&v| f64::from(v as i32) == v)
                            .then(|| coords.map(|v| v as i32))
                    }
                    _ => None,
                };
                if let Some(source) = self.layer_surface_size(source) {
                    let skipped = match image_action {
                        ImageAction::Other("size4") => source.width / size.width == 0,
                        ImageAction::Other("size4ss") => {
                            size.width > source.width || size.height > source.height
                        }
                        _ => false,
                    };
                    if skipped {
                        self.next_texture_seq();
                        return;
                    }
                }

                let hundredths = (region.is_none() && region_from_fixed)
                    .then(|| [x, y, x2, y2])
                    .filter(|coords| coords.iter().all(Option::is_some))
                    .map(|coords| coords.map(|v| (v.unwrap_or_default() * 100.0).round() as i64))
                    .filter(|[left, top, right, bottom]| left <= right && top <= bottom);
                let edit = match image_action {
                    ImageAction::Other("size4") => SurfaceEdit::Size4(source, size, region, false),
                    ImageAction::Other("size4ss") => SurfaceEdit::Size4(source, size, region, true),
                    _ => {
                        if let Some(hundredths) = hundredths {
                            SurfaceEdit::ScaleHundredths(source, size, hundredths)
                        } else {
                            SurfaceEdit::Scale(
                                source,
                                size,
                                image_action.is_bilinear_scale(),
                                region,
                            )
                        }
                    }
                };
                if matches!(
                    image_action,
                    ImageAction::SizeNearest
                        | ImageAction::SizeBilinear
                        | ImageAction::Other("size4" | "size4ss")
                ) && (region.is_some()
                    || hundredths.is_some()
                    || [x, y, x2, y2].iter().all(Option::is_none))
                    && (1..=8192).contains(&size.width)
                    && (1..=8192).contains(&size.height)
                    && size.width * size.height <= 128 * 1024 * 1024 / 4
                    && self.update_surface(dest, None, edit)
                {
                    if let Some(node) = self.nodes.get_mut(dest) {
                        Arc::make_mut(&mut node.layer).alpha_aware = scale_source_alpha;
                    }
                    self.set_scaled_size(dest, size);
                    return;
                }
            }
            if let Some(paint) = set
                .as_ref()
                .filter(|_| target.as_ref() == Some(source))
                .and_then(EngineValue::as_int)
                .and_then(|value| crate::surface::Paint::new(&image_action, value))
            {
                let region = match (x, y, x2, y2) {
                    (None, None, None, None) => None,
                    _ => Some((
                        x.unwrap_or(0.0).round() as i64,
                        y.unwrap_or(0.0).round() as i64,
                        x2.unwrap_or(i64::MAX as f64).round() as i64,
                        y2.unwrap_or(i64::MAX as f64).round() as i64,
                    )),
                };
                if self.update_surface(
                    source,
                    paint_flag(&image_action, set.as_ref(), region_whole),
                    SurfaceEdit::Repaint(paint, region),
                ) {
                    return;
                }
            }
        }

        // RESIZE reads the source image, into ID2 when one is named, and the region keywords
        // keep their whole-area default before the kernel reads them as border deltas: omitted
        // X/Y/X2/Y2 are `0, 0, w-1, h-1` of the source (`resize_id2_vectors.json`).
        let resize_base = if executable && image_action.is_resize() {
            self.nodes.get(source).and_then(|n| {
                let w = self.query_layer_size(&n.layer, true).ok()?;
                let h = self.query_layer_size(&n.layer, false).ok()?;
                (w > 0 && h > 0).then_some((w as u32, h as u32))
            })
        } else {
            None
        };
        if executable && image_action.is_resize() {
            if let Some((base_w, base_h)) = resize_base {
                x = x.or(Some(0.0));
                y = y.or(Some(0.0));
                x2 = x2.or(Some(f64::from(base_w - 1)));
                y2 = y2.or(Some(f64::from(base_h - 1)));
                let (dx, dy, dx2, dy2) = (
                    x.map_or(0.0, |v| v.round()) as i64,
                    y.map_or(0.0, |v| v.round()) as i64,
                    x2.map_or(0.0, |v| v.round()) as i64,
                    y2.map_or(0.0, |v| v.round()) as i64,
                );
                let new_w = i64::from(base_w) + dx + dx2;
                let new_h = i64::from(base_h) + dy + dy2;
                let dest = target.clone().unwrap_or_else(|| source.clone());
                if new_w >= 1 && new_h >= 1 && new_w <= 0x2000 {
                    // A positive delta sets the transparency flag; an all-nonpositive crop
                    // inherits it (`render_boundary_vectors` `resize_*`).
                    let flag = (dx > 0 || dy > 0 || dx2 > 0 || dy2 > 0).then_some(true);
                    if !self.nodes.contains_key(&dest)
                        && !self.create_cgact_target(&dest, TextureRef::SolidBlack1x1, None)
                    {
                        return;
                    }
                    if self.update_surface(
                        &dest,
                        flag,
                        SurfaceEdit::Resize(source, dx, dy, dx2, dy2),
                    ) {
                        self.resize_layer_record(&dest, new_w, new_h);
                        self.next_texture_seq();
                        return;
                    }
                    self.resize_layer_record(&dest, new_w, new_h);
                }
            }
        }
        let (texts, texts_signature) = if executable
            && explicit_target
            && target.as_ref() != Some(source)
            && image_action.reads_source_pixels()
        {
            self.source_text_snapshot(source)
        } else {
            (Vec::new(), 0)
        };
        self.push_image_log(ImageOp {
            seq,
            source: source.clone(),
            source2: None,
            source3: None,
            source_texture,
            target_base,
            target: target.clone(),
            texts,
            texts_signature,
            action,
            set,
            set2,
            set_str,
            sx,
            sy,
            x,
            y,
            x2,
            y2,
            region_from_fixed,
            alpha_aware,
            source_alpha: source_layer_alpha,
            target_alpha: target_layer_alpha,
            resize_base,
            status,
        });

        if image_action.is_meido() {
            let t = target.as_ref().unwrap_or(&source);
            if let Some(chain) = self.glyph_chains.get_mut(t) {
                chain.meido_seq = Some(seq);
            }
        }
        if let Some(value) = flag_effect {
            if let Some(node) = self.nodes.get_mut(source) {
                Arc::make_mut(&mut node.layer).alpha_aware = value;
            }
        }

        if let (Some(t), Some(size)) = (target.as_ref(), scaled_size) {
            if image_action.is_scale() {
                if let Some(node) = self.nodes.get_mut(t) {
                    Arc::make_mut(&mut node.layer).alpha_aware = scale_source_alpha;
                }
            }
            self.set_scaled_size(t, size);
        }
        if !executable {
            let reason = match status {
                OpStatus::Unimplemented(reason) => reason,
                OpStatus::Executable => unreachable!(),
            };

            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::IMAGEOP_UNSUPPORTED,
                    format!(
                        "image op `{name}` not executed: {reason}; only the raw arguments are recorded,\
                         keeping the layer's existing base image/processed result for drawing"
                    ),
                ),
            );
        } else {
            if color_only {
                return;
            }

            if keeps_text_on_composite {
                return;
            }
            if let Some(t) = target {
                self.clear_layer_texts(&t);
            }
        }
    }

    fn apply_font(&mut self, args: &[ArgValue]) {
        let resolved = self.resolved_owned("FONT", args);
        for r in resolved {
            let Some(name) = r.name.as_deref() else {
                self.arg_slot_missing("FONT", r.slot);
                continue;
            };
            match name {
                "NAME" => match &r.value {
                    Value::Str(b) if b.is_empty() => {
                        self.style.name = None;
                        self.style.font_no = None;
                    }
                    Value::Str(b) => self.style.name = Some(b.clone()),
                    _ => self.arg_type("FONT", name, "string", &r.value),
                },
                "COLOR" => match int_arg(&r.value) {
                    Some(n) => self.style.color = clamp_color(n),
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "COLOR2" => match int_arg(&r.value) {
                    Some(n) if n < 0 => self.style.color2 = None,
                    Some(n) => self.style.color2 = Some(clamp_color(n)),
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "SX" => match int_arg(&r.value) {
                    Some(n) => self.style.size_x = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "SY" => match int_arg(&r.value) {
                    Some(n) => self.style.size_y = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "SIZE" => match int_arg(&r.value) {
                    Some(n) => {
                        self.style.size_x = n;
                        self.style.size_y = n;
                    }
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "BOLD" => self.style.bold = flag_value(&r.value),
                "ANTIALIASING" => self.style.antialias = flag_value(&r.value),
                "DRAWMODE" => match int_arg(&r.value) {
                    Some(n) => self.style.draw_mode = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "GRADATION" => match int_arg(&r.value) {
                    Some(n) => self.style.gradation = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "ROTATION" => match int_arg(&r.value) {
                    Some(n) => self.style.rotation = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "NO" => match int_arg(&r.value) {
                    Some(n) => {
                        self.style.font_no = Some(n);
                    }
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "BNO" => {
                    if let Some(n) = int_arg(&r.value) {
                        self.select_style_slot(n);
                    }
                }
                _ => self.push_diag(
                    "FONT",
                    error::unimplemented(
                        error::code::PARAM_NONVISUAL,
                        format!("FONT argument `{name}` is unclassified"),
                    ),
                ),
            }
        }

        self.style.clamp();

        self.text_layout_cache.borrow_mut().take();
    }

    fn select_style_slot(&mut self, slot: i64) {
        let n = slot.clamp(0, (self.style_slots.len() - 1) as i64) as usize;
        if n == self.style_slot {
            return;
        }

        self.style_slots[self.style_slot] = self.style.clone();
        self.style = self.style_slots[n].clone();
        self.style_slot = n;
        self.text_layout_cache.borrow_mut().take();
    }

    fn clear_layer_texts(&mut self, id: &LayerId) {
        if self.text_surface.layer.as_ref() == Some(id) {
            self.text_surface.glyphs.clear();
            self.text_surface.rev = self.text_surface.rev.wrapping_add(1);
        }
        let Some((draws, images)) = self.text_draws.get(id).map(|texts| {
            (
                texts.draws.len(),
                texts
                    .draws
                    .iter()
                    .filter(|draw| draw.image.is_some())
                    .count(),
            )
        }) else {
            return;
        };
        if draws == 0 {
            return;
        }
        if images > 0 {
            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::TEXT_IMAGE_GLYPH,
                    format!(
                        "clearing text layer {}: dropped {} image glyphs (of {} total)",
                        id.display(),
                        images,
                        draws
                    ),
                ),
            );
        }
        self.text_revision_seq = self.text_revision_seq.wrapping_add(1);
        let seq = self.text_revision_seq;
        if let Some(texts) = self.text_draws.get_mut(id) {
            texts.draws.clear();
            texts.seen.clear();
            texts.dropped = 0;
            texts.revision = seq;
        }
        self.bump_text_draws();
    }

    fn w0() -> LayerId {
        LayerId::new(b":/W0".to_vec())
    }

    fn is_main_group(&self, id: &LayerId) -> bool {
        self.windows
            .get(&0)
            .and_then(|w| w.layer_set.as_ref())
            .unwrap_or(&self.config.main_layer_set)
            == id
    }

    fn is_window_root(&self, id: &LayerId) -> bool {
        self.is_main_group(id)
            || self
                .windows
                .values()
                .any(|w| w.layer_set.as_ref() == Some(id))
    }

    fn set_canvas_size(&self, id: &LayerId, layer: &Layer) -> SizeU32 {
        layer.group_size().unwrap_or_else(|| {
            if self.is_window_root(id) {
                viewport_to_size(self.config.viewport)
            } else {
                SizeU32 {
                    width: 0,
                    height: 0,
                }
            }
        })
    }

    fn resolved_owned(&self, command: &str, args: &[ArgValue]) -> Vec<OwnedArg> {
        let names = self.params.names_for(command).unwrap_or(&[]);

        let mut out = Vec::with_capacity(args.len());
        for a in args {
            out.push(OwnedArg {
                name: names.get(usize::from(a.slot)).cloned().flatten(),
                slot: a.slot,
                value: a.value.clone(),
            });
        }
        out
    }

    pub fn take_preloads(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.preload_pending)
            .into_iter()
            .collect()
    }

    fn next_seq(&mut self) -> u64 {
        let s = self.seq;
        self.seq += 1;
        s
    }

    fn next_copy(&mut self) -> u64 {
        let c = self.copy_seq;
        self.copy_seq += 1;
        c
    }

    fn next_texture_seq(&mut self) -> u64 {
        let s = self.texture_seq;
        self.texture_seq += 1;
        s
    }

    fn ensure_w0(&mut self) {
        let w0 = Self::w0();
        if self.nodes.contains_key(&w0) {
            return;
        }
        let layer = Layer {
            id: w0.clone(),
            seq: self.next_seq(),
            z: 0,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Group {
                size: Some(viewport_to_size(self.config.viewport)),
            },
            texture: TextureRef::None,
            display_rect: None,
            fill: None,
            parts: Vec::new(),
            transform: Default::default(),
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        };
        *self.frame_order.get_mut() = None;
        self.roots.insert(w0.clone());
        self.nodes.insert(
            w0,
            Node {
                layer: Arc::new(layer),
                parent: None,
                children: rustc_hash::FxHashSet::default(),
                order: std::cell::RefCell::new(None),
                composite: Default::default(),
            },
        );
    }

    fn parent_group_exists(&self, path: &LayerId) -> bool {
        let Some(parent) = path::parent(path) else {
            return true;
        };
        if path::is_root(&parent) {
            return true;
        }
        self.nodes
            .get(&parent)
            .is_some_and(|node| node.layer.is_group())
    }

    fn create_group(&mut self, path: &LayerId) {
        if self.nodes.contains_key(path) {
            return;
        }
        self.baked_images.borrow_mut().remove(path);
        let layer = Layer {
            id: path.clone(),
            seq: self.next_seq(),
            z: 0,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Group { size: None },
            texture: TextureRef::None,
            display_rect: None,
            fill: None,
            parts: Vec::new(),
            transform: Default::default(),
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        };
        self.insert_node(path, layer);
    }

    /// The layer a CGACT names as its target and that does not exist yet: the engine creates
    /// it with `Z=1`, live `A=256` and `E=1` (`COPY`, `COPY2`, `SWAP`, `MERGE`, `SIZE` alike).
    /// The dimensions a RESIZE leaves on its target, whether the pixels froze at the command
    /// or the image log still has to produce them.
    fn resize_layer_record(&mut self, dest: &LayerId, new_w: i64, new_h: i64) {
        if let Some(node) = self.nodes.get_mut(dest) {
            let layer = Arc::make_mut(&mut node.layer);
            layer.kind = LayerKind::Image {
                size: Some(SizeU32 {
                    width: new_w as u32,
                    height: new_h as u32,
                }),
            };
            layer.display_rect = None;
            self.invalidate_order(dest);
        }
    }

    fn create_cgact_target(
        &mut self,
        path: &LayerId,
        texture: TextureRef,
        size: Option<SizeU32>,
    ) -> bool {
        if !self.parent_group_exists(path) {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!(
                        "CGACT target `{}`'s parent set does not exist or is not a layer group (engine error 0x18786): target not created",
                        path.display()
                    ),
                ),
            );
            return false;
        }
        self.create_image(path, texture, size);
        if let Some(node) = self.nodes.get_mut(path) {
            std::sync::Arc::make_mut(&mut node.layer).z = 1;
        }
        true
    }

    fn create_image(&mut self, path: &LayerId, texture: TextureRef, size: Option<SizeU32>) {
        if self.nodes.contains_key(path) {
            return;
        }

        self.glyph_chains.remove(path);
        self.layer_tail.remove(path);

        self.baked_images.borrow_mut().remove(path);

        let frame_start = self.frame_start_seq;
        if self.image_target_counts.contains_key(path)
            || self.image_source_counts.contains_key(path)
        {
            let previous_len = self.image_log.len();
            self.image_log.retain(|i| {
                let target = i.target.as_ref().unwrap_or(&i.source);
                if target == path {
                    return i.seq >= frame_start;
                }
                if i.source == *path {
                    let immutable_source = matches!(
                        i.source_texture,
                        Some(
                            TextureRef::Snapshot(_)
                                | TextureRef::Asset(_)
                                | TextureRef::Movie { .. }
                        )
                    );
                    return i.seq >= frame_start || immutable_source;
                }
                true
            });
            if self.image_log.len() != previous_len {
                self.rebuild_log_indices();
            }
        }
        let layer = Layer {
            id: path.clone(),
            seq: self.next_seq(),
            z: 0,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Image { size },
            texture,
            display_rect: None,
            fill: None,
            parts: Vec::new(),
            transform: Default::default(),
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        };
        self.insert_node(path, layer);
    }

    fn insert_node(&mut self, path: &LayerId, layer: Layer) {
        self.pending_removed.remove(path);
        let parent = path::parent(path).filter(|p| !path::is_root(p));
        *self.frame_order.get_mut() = None;
        self.nodes.insert(
            path.clone(),
            Node {
                layer: Arc::new(layer),
                parent: parent.clone(),
                children: rustc_hash::FxHashSet::default(),
                order: std::cell::RefCell::new(None),
                composite: Default::default(),
            },
        );
        if let Some(parent) = parent {
            if let Some(p) = self.nodes.get_mut(&parent) {
                p.children.insert(path.clone());

                *p.order.borrow_mut() = None;
            }

            self.invalidate_order(&parent);
        } else {
            self.roots.insert(path.clone());
        }
    }

    fn remove_subtree(&mut self, path: &LayerId) -> BTreeSet<LayerId> {
        *self.frame_order.get_mut() = None;
        let mut removed = BTreeSet::new();
        let mut stack = vec![path.clone()];
        while let Some(p) = stack.pop() {
            if let Some(node) = self.nodes.remove(&p) {
                if node.parent.is_none() {
                    self.roots.remove(&p);
                }
                removed.insert(p.clone());

                stack.extend(node.children);
            }
        }
        if let Some(parent) = path::parent(path).filter(|p| !path::is_root(p)) {
            if let Some(p) = self.nodes.get_mut(&parent) {
                p.children.remove(path);
                *p.order.borrow_mut() = None;
            }

            self.invalidate_order(&parent);
        }

        removed
    }

    fn flush_pending_removals(&mut self) {
        if self.pending_removed.is_empty() {
            return;
        }
        let removed = std::mem::take(&mut self.pending_removed);
        self.drop_ops_for(&removed);
        self.glyph_chains.retain(|id, _| !removed.contains(id));

        self.layer_tail.retain(|id, _| !removed.contains(id));
    }

    fn drop_ops_for(&mut self, removed: &rustc_hash::FxHashSet<LayerId>) {
        if removed
            .iter()
            .any(|id| self.copy_dest_counts.contains_key(id))
        {
            self.prune_copy_log(|c| removed.contains(&c.dest));
        }
        if removed.is_empty() {
            return;
        }

        let no_image_ops = !removed
            .iter()
            .any(|id| self.image_target_counts.contains_key(id));
        let mut needed: rustc_hash::FxHashSet<LayerId> = rustc_hash::FxHashSet::default();

        if !no_image_ops {
            for copy in &self.copy_log {
                if let CopySource::Layer(id) = &copy.source {
                    if removed.contains(id) {
                        needed.insert(id.clone());
                    }
                }
            }
        }
        let mut keep = vec![true; self.image_log.len()];
        if !no_image_ops {
            let snapshot_layers: Option<std::rc::Rc<std::collections::HashSet<LayerId>>> =
                if self.screen_snapshots.is_empty() {
                    None
                } else {
                    let rev = self.snapshot_layers_rev;
                    let mut cache = self.snapshot_layers_cache.borrow_mut();
                    if cache
                        .as_ref()
                        .is_none_or(|(cached_rev, _)| *cached_rev != rev)
                    {
                        let set: std::collections::HashSet<LayerId> = self
                            .screen_snapshots
                            .values()
                            .flat_map(|snap| snap.layer_ids.iter().cloned())
                            .collect();
                        *cache = Some((rev, std::rc::Rc::new(set)));
                    }
                    cache.as_ref().map(|(_, set)| std::rc::Rc::clone(set))
                };
            for i in (0..self.image_log.len()).rev() {
                let op = &self.image_log[i];

                let target = op.target.as_ref().unwrap_or(&op.source);
                if removed.contains(target) && !needed.contains(target) {
                    let in_snapshot = snapshot_layers
                        .as_ref()
                        .is_some_and(|set| set.contains(target));
                    if in_snapshot {
                        needed.insert(target.clone());
                    } else {
                        keep[i] = false;
                        continue;
                    }
                }
                if removed.contains(&op.source) {
                    needed.insert(op.source.clone());
                }
            }
        }
        if keep.iter().any(|keep| !*keep) {
            let mut dropped: Vec<ImageOp> = Vec::new();
            let mut index = 0usize;
            self.image_log.retain(|op| {
                let result = keep.get(index).copied().unwrap_or(true);
                index += 1;
                if !result {
                    dropped.push(op.clone());
                }
                result
            });
            for op in &dropped {
                self.index_forget_image(op);
            }
        }

        if removed
            .iter()
            .any(|id| self.copy_dest_counts.contains_key(id))
        {
            self.prune_copy_log(|c| removed.contains(&c.dest));
        }
    }

    fn prune_replaced_copy(&mut self, dest: &LayerId, current: CopyId) {
        match self.copy_dest_counts.get(dest).copied() {
            Some(1) => return,
            Some(2) if self.copy_log_dropped == 0 => {}
            _ => return self.prune_copy_log(|c| c.dest == *dest && c.id != current),
        }
        let prev = self
            .copy_log
            .last()
            .and_then(|op| match &op.dest_texture_before {
                Some(TextureRef::Snapshot(id)) => {
                    self.copy_log.binary_search_by_key(id, |c| c.id).ok()
                }
                _ => None,
            });
        let is_previous = |op: &CopyOp| op.dest == *dest && op.id != current;
        let Some(pos) = prev
            .filter(|&pos| is_previous(&self.copy_log[pos]))
            .or_else(|| self.copy_log.iter().rposition(is_previous))
        else {
            return self.prune_copy_log(is_previous);
        };
        let id = self.copy_log[pos].id;
        if self.screen_snapshots.contains_key(&id)
            || self
                .screen_snapshots
                .values()
                .any(|snap| snap.snapshot_textures.contains(&id))
        {
            return self.prune_copy_log(|c| c.dest == *dest && c.id != current);
        }
        let source = Some(TextureRef::Snapshot(id));
        if self.image_log.iter().any(|op| op.source_texture == source)
            || self
                .copy_log
                .iter()
                .any(|op| op.id != id && op.source_texture == source)
        {
            return;
        }
        let old = self.copy_log.remove(pos);
        self.index_forget_copy(&old);
        self.release_copy_metadata(id);
    }

    fn prune_copy_log(&mut self, remove: impl Fn(&CopyOp) -> bool) {
        let count = self.copy_log.len();

        if !self.copy_log.iter().any(&remove) {
            return;
        }

        let mut keep: Vec<bool> = (0..count)
            .map(|i| {
                let copy = &self.copy_log[i];

                let dest_holds = self.nodes.get(&copy.dest).is_some_and(
                    |n| matches!(n.layer.texture, TextureRef::Snapshot(id) if id == copy.id),
                );
                !remove(copy)
                    || dest_holds
                    || self
                        .screen_snapshots
                        .get(&copy.id)
                        .is_some_and(|snapshot| snapshot.frame == self.frame)
            })
            .collect();

        loop {
            let live: rustc_hash::FxHashSet<CopyId> = self
                .copy_log
                .iter()
                .zip(&keep)
                .filter(|(_, keep)| **keep)
                .map(|(copy, _)| copy.id)
                .collect();
            let mut needed: rustc_hash::FxHashSet<CopyId> = rustc_hash::FxHashSet::default();

            for image in &self.image_log {
                if let Some(TextureRef::Snapshot(id)) = &image.source_texture {
                    needed.insert(*id);
                }
            }
            for (copy, keep) in self.copy_log.iter().zip(&keep) {
                if !*keep {
                    continue;
                }
                if let Some(TextureRef::Snapshot(id)) = &copy.source_texture {
                    needed.insert(*id);
                }
            }

            if !self.screen_snapshots.is_empty() {
                for (id, snapshot) in &self.screen_snapshots {
                    if live.contains(id) {
                        needed.extend(snapshot.snapshot_textures.iter().copied());
                    }
                }
            }
            let mut changed = false;
            for (copy, keep) in self.copy_log.iter().zip(&mut keep) {
                if !*keep && needed.contains(&copy.id) {
                    *keep = true;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let mut index = 0usize;
        self.copy_log.retain(|_| {
            let result = match keep.get(index) {
                Some(keep_it) => *keep_it,
                None => true,
            };
            index += 1;
            result
        });

        self.rebuild_log_indices();

        let live: rustc_hash::FxHashSet<CopyId> = self.copy_log.iter().map(|c| c.id).collect();
        self.baked_copies
            .borrow_mut()
            .retain(|id| live.contains(id));
        self.screen_snapshots
            .retain(|id, snapshot| live.contains(id) || snapshot.frame == self.frame);
        self.snapshot_layers_rev = self.snapshot_layers_rev.wrapping_add(1);

        self.snapshot_sizes.retain(|id, _| live.contains(id));
        self.snapshot_origins.retain(|id, _| live.contains(id));
        self.snapshot_files.retain(|id, _| live.contains(id));
        self.snapshot_sources.retain(|id, _| live.contains(id));
        self.snapshot_regions.retain(|id, _| live.contains(id));
    }

    fn child_order(&self, node: &Node) -> std::rc::Rc<[LayerId]> {
        if let Some(hit) = node.order.borrow().as_ref() {
            return std::rc::Rc::clone(hit);
        }
        let sorted = self.build_order(&node.children);
        *node.order.borrow_mut() = Some(std::rc::Rc::clone(&sorted));
        sorted
    }

    fn sorted_children<'a>(
        &'a self,
        parent: Option<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) -> std::rc::Rc<[&'a LayerId]> {
        if let Some(hit) = cache.sorted.get(&parent) {
            return std::rc::Rc::clone(hit);
        }
        let sorted: std::rc::Rc<[&'a LayerId]> = if let Some(parent) = parent {
            self.nodes
                .get(parent)
                .map(|node| {
                    self.child_order(node)
                        .iter()
                        .map(|id| &self.nodes[id].layer.id)
                        .collect()
                })
                .unwrap_or_default()
        } else {
            let mut roots: Vec<_> = self
                .roots
                .iter()
                .filter_map(|id| self.nodes.get(id))
                .filter(|node| !node.hidden_leaf())
                .map(|node| (node.layer.z, node.layer.seq, &node.layer.id))
                .collect();
            roots.sort_unstable();
            roots.into_iter().map(|(_, _, id)| id).collect()
        };
        cache.sorted.insert(parent, std::rc::Rc::clone(&sorted));
        sorted
    }

    fn build_order(&self, children: &rustc_hash::FxHashSet<LayerId>) -> std::rc::Rc<[LayerId]> {
        let mut keyed: Vec<(i64, u64, LayerId)> = children
            .iter()
            .filter_map(|id| {
                let node = self.nodes.get(id)?;
                if node.hidden_leaf() {
                    return None;
                }
                Some((node.layer.z, node.layer.seq, id.clone()))
            })
            .collect();

        keyed.sort_unstable();
        keyed
            .into_iter()
            .map(|(_, _, id)| id)
            .collect::<Vec<_>>()
            .into()
    }

    fn has_later_same_z_sibling(&self, id: &LayerId, z: i64) -> bool {
        let Some(node) = self.nodes.get(id) else {
            return false;
        };
        let seq = node.layer.seq;
        let siblings = match node.parent.as_ref().and_then(|p| self.nodes.get(p)) {
            Some(parent) => &parent.children,
            None => &self.roots,
        };
        siblings.iter().any(|sib_id| {
            sib_id != id
                && self
                    .nodes
                    .get(sib_id)
                    .is_some_and(|sib| sib.layer.z == z && sib.layer.seq > seq)
        })
    }

    fn reinsert_z_tail(&mut self, id: &LayerId, prev_z: i64, new_z: i64) -> bool {
        if new_z == prev_z && !self.has_later_same_z_sibling(id, new_z) {
            return false;
        }
        let seq = self.next_seq();
        if let Some(node) = self.nodes.get_mut(id) {
            Arc::make_mut(&mut node.layer).seq = seq;
            return true;
        }
        false
    }

    fn invalidate_order(&self, id: &LayerId) {
        self.frame_order.borrow_mut().take();
        let Some(parent) = self.nodes.get(id).and_then(|n| n.parent.as_ref()) else {
            return;
        };
        if let Some(p) = self.nodes.get(parent) {
            *p.order.borrow_mut() = None;
        }
    }

    fn group_has_visible_content<'a>(
        &'a self,
        id: &'a LayerId,
        cache: &mut ProbeCache<'a>,
    ) -> bool {
        if let Some(hit) = cache.visible.get(id) {
            return *hit;
        }
        let result = self.group_has_visible_content_uncached(id);
        cache.visible.insert(id, result);
        result
    }

    fn group_has_visible_content_uncached(&self, id: &LayerId) -> bool {
        let Some(node) = self.nodes.get(id) else {
            return false;
        };
        let mut stack: Vec<&LayerId> = node.children.iter().collect();
        let mut seen = rustc_hash::FxHashSet::default();
        while let Some(c) = stack.pop() {
            if !seen.insert(c) {
                continue;
            }
            let Some(n) = self.nodes.get(c) else {
                continue;
            };
            if n.layer.is_group() {
                if n.layer.visible {
                    stack.extend(n.children.iter());
                }
            } else {
                if n.layer.visible && !matches!(n.layer.texture, TextureRef::None) {
                    return true;
                }

                stack.extend(n.children.iter());
            }
        }
        false
    }

    fn build_group_passes<'a>(
        &'a self,
        out: &mut Vec<Pass>,
        emitted: &mut rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        let mut order: Vec<&'a LayerId> = Vec::new();
        let mut stack: Vec<(&'a LayerId, bool)> = self
            .sorted_children(None, cache)
            .iter()
            .rev()
            .map(|&id| (id, false))
            .collect();
        while let Some((id, expanded)) = stack.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            if expanded {
                if node.layer.is_group() {
                    order.push(id);
                }
                continue;
            }
            if node.layer.is_group() {
                stack.push((id, true));
            }
            if node.children.is_empty() {
                continue;
            }
            for &child in self.sorted_children(Some(id), cache).iter().rev() {
                stack.push((child, false));
            }
        }

        let main = self
            .windows
            .get(&0)
            .and_then(|w| w.layer_set.as_ref())
            .unwrap_or(&self.config.main_layer_set);
        for id in order {
            if id == main {
                continue;
            }

            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let size = self.set_canvas_size(id, &node.layer);
            if size.width == 0 || size.height == 0 {
                continue;
            }
            let mut ops = Vec::new();
            self.emit_children_ops(id, &mut ops, emitted, produced, cache);
            // A visible group with nothing to compose still owns its canvas: the engine
            // zeroes it and covers its parent with it (`empty_group_root_pixels`,
            // RE-EUPHORIA.md §8.2.3). A hidden one is only refreshed when it has children.
            if ops.is_empty() && !(node.layer.visible && node.layer.alpha > 0) {
                continue;
            }
            out.push(Pass {
                target: PassTarget::Offscreen(id.clone()),
                ops,
                clear: Some(Clear::explicit([0, 0, 0, 0])),
            });
            emitted.insert(id);
        }
    }

    fn emit_node_ops<'a>(
        &'a self,
        id: &'a LayerId,
        out: &mut Vec<Op>,
        emitted: &rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if node.layer.is_group() {
            if node.layer.visible && emitted.contains(id) {
                if let Some(op) = self.group_transition_op(id, &node.layer, cache) {
                    out.push(op);
                } else {
                    out.push(Op::Group(crate::group::GroupDraw {
                        layer: Arc::clone(&node.layer),
                        offscreen: id.clone(),
                    }));
                }
            }
            return;
        }
        self.emit_image_subtree(id, out, emitted, produced, cache);
    }

    fn group_transition_op<'a>(
        &'a self,
        id: &'a LayerId,
        layer: &'a Arc<Layer>,
        cache: &mut ProbeCache<'a>,
    ) -> Option<Op> {
        let t = layer.transition.as_ref()?;
        let fade = t.fade_value()?;
        let tid = t.tid.as_ref()?;
        let to = self.transition_pair(tid, cache)?;
        let mut l = Arc::clone(layer);
        Arc::make_mut(&mut l).set_texture_status(LayerStatus::Executable);
        Some(Op::Transition(TransitionDraw {
            from: TextureRef::Offscreen(id.clone()),
            to: Some(to),
            to_base: None,
            fade,
            t: t.t,
            ta: t.ta,
            tid: t.tid.clone(),
            from_layer: Some(id.clone()),

            to_layer: Some(tid.clone()),

            mask_transform: MaskTransform::default(),
            layer: l,
        }))
    }

    fn emit_children_ops<'a>(
        &'a self,
        parent: &'a LayerId,
        out: &mut Vec<Op>,
        emitted: &rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        for &child in self.sorted_children(Some(parent), cache).iter() {
            self.emit_node_ops(child, out, emitted, produced, cache);
        }
    }

    fn collect_composited(
        &self,
        roots: &[LayerId],
        _cache: &mut ProbeCache,
    ) -> rustc_hash::FxHashSet<LayerId> {
        let mut out = rustc_hash::FxHashSet::default();
        let mut stack: Vec<(LayerId, bool)> = roots.iter().cloned().map(|id| (id, true)).collect();
        while let Some((id, is_root)) = stack.pop() {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            let keep = if node.layer.is_group() {
                is_root || node.layer.visible
            } else {
                node.layer.visible && node.layer.alpha > 0
            };
            if !node.children.is_empty() {
                for child in self.child_order(node).iter() {
                    stack.push((child.clone(), false));
                }
            }
            if keep {
                out.insert(id);
            }
        }
        out
    }

    fn for_each_op_layer<'a>(op: &'a Op, mut f: impl FnMut(&'a LayerId)) {
        match op {
            Op::Layer(layer) => {
                f(&layer.id);
                if let Some(mask) = &layer.mask {
                    f(mask);
                }
            }
            Op::Group(group) => {
                f(&group.layer.id);
                f(&group.offscreen);
                if let Some(mask) = &group.layer.mask {
                    f(mask);
                }
            }
            Op::Transition(t) => {
                f(&t.layer.id);
                if let Some(id) = &t.from_layer {
                    f(id);
                }
                if let Some(id) = t.tid.as_ref() {
                    f(id);
                }
                if let Some(id) = &t.to_layer {
                    f(id);
                }
                if let Some(mask) = &t.layer.mask {
                    f(mask);
                }
            }
            Op::Mask(m) => {
                f(&m.layer.id);
                f(&m.mask);
            }
            Op::Copy(c) => {
                f(&c.dest);
                match &c.source {
                    CopySource::Layer(id) | CopySource::Group(id) | CopySource::Screen(id) => f(id),
                }
            }
            Op::Image(i) => {
                f(&i.source);
                if let Some(id) = &i.source2 {
                    f(id);
                }
                if let Some(id) = &i.source3 {
                    f(id);
                }
                if let Some(target) = &i.target {
                    f(target);
                }
            }
        }
    }

    fn surface_producers(&self) -> rustc_hash::FxHashSet<&LayerId> {
        let mut produced = rustc_hash::FxHashSet::default();
        for image in &self.image_log {
            if image.status == OpStatus::Executable {
                produced.insert(image.target.as_ref().unwrap_or(&image.source));
            }
        }
        for copy in &self.copy_log {
            if copy.status == OpStatus::Executable {
                produced.insert(&copy.dest);
            }
        }
        produced
    }

    fn emit_image_subtree<'a>(
        &'a self,
        id: &'a LayerId,
        out: &mut Vec<Op>,
        emitted: &rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        enum Frame<'a> {
            Enter(&'a LayerId),
            Group(&'a LayerId),
            Emit(&'a LayerId),
        }
        let mut stack = vec![Frame::Enter(id)];
        while let Some(frame) = stack.pop() {
            match frame {
                Frame::Enter(id) => {
                    let Some(_node) = self.nodes.get(id) else {
                        continue;
                    };
                    stack.push(Frame::Emit(id));
                    for &child in self.sorted_children(Some(id), cache).iter().rev() {
                        if self.nodes.get(child).is_some_and(|n| n.layer.is_group()) {
                            stack.push(Frame::Group(child));
                        } else {
                            stack.push(Frame::Enter(child));
                        }
                    }
                }
                Frame::Group(id) => {
                    let Some(node) = self.nodes.get(id) else {
                        continue;
                    };
                    if node.layer.visible && emitted.contains(id) {
                        if let Some(op) = self.group_transition_op(id, &node.layer, cache) {
                            out.push(op);
                        } else {
                            out.push(Op::Group(crate::group::GroupDraw {
                                layer: Arc::clone(&node.layer),
                                offscreen: id.clone(),
                            }));
                        }
                    }
                }
                Frame::Emit(id) => {
                    let Some(node) = self.nodes.get(id) else {
                        continue;
                    };

                    let has_surface =
                        !matches!(node.layer.texture, TextureRef::None) || produced.contains(id);
                    if node.layer.visible && has_surface && node.layer.alpha > 0 {
                        out.push(self.op_for_layer(&node.layer, cache));
                    }
                }
            }
        }
    }

    fn op_for_layer<'a>(&'a self, layer: &'a Arc<Layer>, cache: &mut ProbeCache<'a>) -> Op {
        if !layer.parts.is_empty() {
            let mut l = Arc::clone(layer);
            Arc::make_mut(&mut l)
                .set_texture_status(LayerStatus::Unimplemented("gfx.parts.unsupported"));
            return Op::Layer(l);
        }

        if let Some(t) = &layer.transition {
            if let (Some(fade), Some(tid)) = (t.fade_value(), t.tid.as_ref()) {
                let from = layer.texture.clone();
                let to = self.transition_pair(tid, cache);
                if let Some(to) = to {
                    let mut l = Arc::clone(layer);
                    Arc::make_mut(&mut l).set_texture_status(LayerStatus::Executable);

                    let to_base = self.transition_mask_base(tid, cache);

                    let mask_transform = if to_base.is_some() {
                        self.transition_mask_transform(tid, cache)
                    } else {
                        MaskTransform::default()
                    };
                    return Op::Transition(TransitionDraw {
                        from,
                        to: Some(to),
                        to_base,
                        fade,
                        t: t.t,
                        ta: t.ta,
                        tid: t.tid.clone(),
                        from_layer: Some(layer.id.clone()),
                        to_layer: Some(tid.clone()),
                        mask_transform,
                        layer: l,
                    });
                }
            }
        }

        Op::Layer(Arc::clone(layer))
    }

    fn transition_pair<'a>(
        &'a self,
        tid: &'a LayerId,
        cache: &mut ProbeCache<'a>,
    ) -> Option<TextureRef> {
        self.nodes.get(tid).and_then(|n| {
            if n.layer.is_group() {
                if self.group_has_visible_content(tid, cache) {
                    Some(TextureRef::Offscreen(tid.clone()))
                } else {
                    None
                }
            } else {
                Some(n.layer.texture.clone())
            }
        })
    }

    fn transition_mask_base<'a>(
        &'a self,
        tid: &'a LayerId,
        cache: &mut ProbeCache<'a>,
    ) -> Option<TextureRef> {
        if let Some(hit) = cache.mask_base.get(tid) {
            return hit.clone();
        }
        let result = self.transition_mask_base_uncached(tid);
        cache.mask_base.insert(tid, result.clone());
        result
    }

    fn transition_mask_base_uncached(&self, tid: &LayerId) -> Option<TextureRef> {
        let node = self.nodes.get(tid)?;
        if !matches!(
            node.layer.texture,
            TextureRef::None | TextureRef::SolidBlack1x1
        ) {
            return Some(node.layer.texture.clone());
        }
        self.image_log.iter().rev().find_map(|op| {
            if op.target.as_ref() != Some(tid) || op.status != OpStatus::Executable {
                return None;
            }
            if !matches!(
                op.action,
                ImageAction::SizeNearest | ImageAction::SizeBilinear
            ) {
                return None;
            }
            match &op.source_texture {
                Some(texture)
                    if !matches!(texture, TextureRef::None | TextureRef::SolidBlack1x1) =>
                {
                    Some(texture.clone())
                }
                _ => None,
            }
        })
    }

    fn transition_mask_transform<'a>(
        &'a self,
        tid: &'a LayerId,
        cache: &mut ProbeCache<'a>,
    ) -> MaskTransform {
        if let Some(hit) = cache.mask_transform.get(tid) {
            return *hit;
        }
        let mut transform = MaskTransform::default();
        for op in &self.image_log {
            if op.target.as_ref() != Some(tid) || op.status != OpStatus::Executable {
                continue;
            }
            match op.action {
                ImageAction::Reverse => transform.reverse = !transform.reverse,
                ImageAction::Horizontal => transform.flip_h = !transform.flip_h,
                ImageAction::Vertical => transform.flip_v = !transform.flip_v,
                _ => {}
            }
        }
        cache.mask_transform.insert(tid, transform);
        transform
    }

    fn diag_at(&self) -> Option<error::DiagAt> {
        let (script, pc) = self.cur_call?;
        Some(error::DiagAt {
            script: format!("s{script}"),
            pc,
            cmd: Some(self.cur_call_cmd.clone()),
        })
    }

    fn push_diag(&mut self, command: &str, d: Diag) {
        self.diags_rev = self.diags_rev.wrapping_add(1);

        let same_as_last = self
            .last_diag_key
            .as_ref()
            .is_some_and(|k| k.0 == d.code.as_ref() && k.1 == command && k.2 == d.detail);
        if same_as_last {
            let cur = self.cur_call;
            let label = cur.map(|(script, _)| self.script_label(script));
            if let Some(key) = self.last_diag_key.as_ref() {
                if let Some(existing) = self.diags.get_mut(&**key) {
                    existing.count = existing.count.saturating_add(1);

                    if let (Some(label), Some((_, pc))) = (label, cur) {
                        note_at(existing, &label, pc, &self.cur_call_cmd);
                    }
                    return;
                }
            }
        }
        let at = self.diag_at();
        let key: std::rc::Rc<(String, String, String)> =
            std::rc::Rc::new((d.code.to_string(), command.to_string(), d.detail.clone()));
        match self.diags.get_mut(&*key) {
            Some(existing) => {
                existing.count = existing.count.saturating_add(1);
                if let Some(at) = at {
                    existing.push_at(&at);
                }
            }
            None => {
                let mut frame_diag = error::FrameDiag::new(
                    d.code.to_string(),
                    d.severity,
                    command,
                    d.detail.clone(),
                );
                if let Some(at) = at {
                    frame_diag.push_at(&at);
                }
                self.diags.insert(std::rc::Rc::clone(&key), frame_diag);
            }
        }
        self.last_diag_key = Some(key);
    }

    fn script_label(&mut self, script: u32) -> std::rc::Rc<str> {
        if let Some(hit) = self.script_labels.get(&script) {
            return std::rc::Rc::clone(hit);
        }
        let label: std::rc::Rc<str> = std::rc::Rc::from(format!("s{script}").as_str());
        self.script_labels
            .insert(script, std::rc::Rc::clone(&label));
        label
    }

    fn push_copy_log(&mut self, op: CopyOp) {
        if self.copy_log.len() >= MAX_OP_LOG {
            let drop = self.copy_log.len() / 2;
            self.copy_log.drain(..drop);
            self.copy_log_dropped += drop as u64;
            self.rebuild_log_indices();
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::LOG_TRUNCATED,
                    format!("the copy log hit the {MAX_OP_LOG} cap; the oldest entry was dropped"),
                ),
            );
        }
        self.index_note_copy(&op);
        self.copy_log.push(op);
    }

    fn push_image_log(&mut self, op: ImageOp) {
        let whole_layer = region_covers_whole(
            op.target
                .as_ref()
                .or(Some(&op.source))
                .and_then(|id| self.nodes.get(id))
                .and_then(|n| n.layer.image_size()),
            op.x,
            op.y,
            op.x2,
            op.y2,
        );
        let flag_effect = paint_flag(&op.action, op.set.as_ref(), whole_layer);
        if let Some(value) = flag_effect {
            if let Some(node) = self.nodes.get_mut(op.target.as_ref().unwrap_or(&op.source)) {
                Arc::make_mut(&mut node.layer).alpha_aware = value;
            }
        }
        self.supersede_image_op(&op);
        self.supersede_full_paint(&op);
        if self.image_log.len() >= MAX_OP_LOG {
            let drop = self.image_log.len() / 2;
            self.image_log.drain(..drop);
            self.baked_images.borrow_mut().clear();
            self.image_log_dropped += drop as u64;
            self.rebuild_log_indices();
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::LOG_TRUNCATED,
                    format!("the image log hit the {MAX_OP_LOG} cap; the oldest entry was dropped"),
                ),
            );
        }
        self.index_note_image(&op);
        self.image_log.push(op);
    }

    fn index_note_copy(&mut self, op: &CopyOp) {
        if op.status == OpStatus::Executable {
            self.note_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        *self.copy_dest_counts.entry(op.dest.clone()).or_insert(0) += 1;
    }

    fn index_note_image(&mut self, op: &ImageOp) {
        if op.status == OpStatus::Executable {
            self.note_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        let target = op.target.as_ref().unwrap_or(&op.source);
        *self
            .image_source_counts
            .entry(op.source.clone())
            .or_insert(0) += 1;
        *self.image_target_counts.entry(target.clone()).or_insert(0) += 1;
        let tail = self.layer_tail.entry(target.clone()).or_default();
        if op.status != OpStatus::Executable || !op.action.is_meido() || target != &op.source {
            tail.last_non_meido_seq = op.seq;
        } else {
            tail.last_meido = Some((
                op.seq,
                op.set
                    .as_ref()
                    .and_then(EngineValue::as_int)
                    .map(|v| (v as u32) & 0x00ff_ffff),
            ));
        }
    }

    fn index_forget_copy(&mut self, op: &CopyOp) {
        if op.status == OpStatus::Executable {
            self.forget_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        decrement_layer_count(&mut self.copy_dest_counts, &op.dest);
    }

    fn index_forget_image(&mut self, op: &ImageOp) {
        if op.status == OpStatus::Executable {
            self.forget_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        let target = op.target.as_ref().unwrap_or(&op.source);
        decrement_layer_count(&mut self.image_target_counts, target);
        decrement_layer_count(&mut self.image_source_counts, &op.source);

        if let Some(tail) = self.layer_tail.get_mut(target) {
            if tail.last_meido.is_some_and(|(seq, _)| seq == op.seq) {
                tail.last_meido = None;
                tail.last_non_meido_seq = tail.last_non_meido_seq.max(op.seq);
            } else if op.action.is_meido() && target == &op.source {
                tail.last_non_meido_seq = tail.last_non_meido_seq.max(op.seq);
            }
        }
    }

    fn note_snapshot_read(&mut self, source_texture: Option<&TextureRef>, seq: u64) {
        let Some(TextureRef::Snapshot(id)) = source_texture else {
            return;
        };
        let seqs = self.snapshot_reads.entry(*id).or_default();

        match seqs.last_mut() {
            Some((last, count)) if *last == seq => *count += 1,
            Some((last, _)) if *last < seq => seqs.push((seq, 1)),
            Some(_) => {
                let index = seqs.partition_point(|(value, _)| *value < seq);
                match seqs.get_mut(index) {
                    Some((value, count)) if *value == seq => *count += 1,
                    _ => seqs.insert(index, (seq, 1)),
                }
            }
            None => seqs.push((seq, 1)),
        }
    }

    fn forget_snapshot_read(&mut self, source_texture: Option<&TextureRef>, seq: u64) {
        let Some(TextureRef::Snapshot(id)) = source_texture else {
            return;
        };
        let Some(seqs) = self.snapshot_reads.get_mut(id) else {
            return;
        };
        let index = seqs.partition_point(|(value, _)| *value < seq);
        let Some((value, count)) = seqs.get_mut(index) else {
            return;
        };
        if *value != seq {
            return;
        }
        *count -= 1;
        if *count == 0 {
            seqs.remove(index);
        }
        if seqs.is_empty() {
            self.snapshot_reads.remove(id);
        }
    }

    fn rebuild_log_indices(&mut self) {
        let image_log = std::mem::take(&mut self.image_log);
        let copy_log = std::mem::take(&mut self.copy_log);
        self.snapshot_reads.clear();
        self.image_target_counts.clear();
        self.copy_dest_counts.clear();
        self.layer_tail.clear();
        self.image_source_counts.clear();
        for op in &image_log {
            self.index_note_image(op);
        }
        for op in &copy_log {
            if op.status == OpStatus::Executable {
                self.note_snapshot_read(op.source_texture.as_ref(), op.seq);
            }
            *self.copy_dest_counts.entry(op.dest.clone()).or_insert(0) += 1;
        }
        self.image_log = image_log;
        self.copy_log = copy_log;
    }

    fn layer_surface_size(&self, id: &LayerId) -> Option<SizeU32> {
        let layer = &self.nodes.get(id)?.layer;
        if layer.is_group() {
            return Some(self.set_canvas_size(id, layer));
        }
        match &layer.texture {
            TextureRef::Asset(key) => self.asset_sizes.get(key).copied(),
            TextureRef::Snapshot(copy_id) => self.snapshot_display_size(*copy_id),
            TextureRef::Movie { asset, .. } => self.movie_metas.get(asset).map(|meta| SizeU32 {
                width: meta.width,
                height: meta.height,
            }),
            TextureRef::Offscreen(group) => self
                .nodes
                .get(group)
                .map(|node| self.set_canvas_size(group, &node.layer)),
            TextureRef::SolidBlack1x1 => layer.image_size().or(Some(SizeU32 {
                width: 1,
                height: 1,
            })),
            TextureRef::None => None,
        }
    }

    fn transition_covers_target(&self, op: &ImageOp) -> bool {
        let is_t2 = op.action == ImageAction::Other("transition2");
        let anchored_t1 =
            op.action == ImageAction::Other("transition") && (op.x.is_some() || op.y.is_some());
        if !is_t2 && !anchored_t1 {
            return false;
        }
        let target = op.target.as_ref().unwrap_or(&op.source);
        if target == &op.source
            || op.source2.as_ref() == Some(target)
            || op.source3.as_ref() == Some(target)
        {
            return false;
        }
        let Some(target_size) = self.layer_surface_size(target) else {
            return false;
        };
        if target_size.width == 0 || target_size.height == 0 {
            return false;
        }

        for old in &self.image_log {
            if old.action.is_scale() {
                let old_target = old.target.as_ref().unwrap_or(&old.source);
                if old_target == target || old_target == &op.source {
                    return false;
                }
            }
        }
        let Some(from_size) = self.layer_surface_size(&op.source) else {
            return false;
        };
        if from_size.width == 0 || from_size.height == 0 {
            return false;
        }
        let dx = op.x.map_or(0, |v| v.round() as i64);
        let dy = op.y.map_or(0, |v| v.round() as i64);
        let x_start = dx.max(0);
        let y_start = dy.max(0);
        let x_end = dx.saturating_add(i64::from(from_size.width));
        let y_end = dy.saturating_add(i64::from(from_size.height));
        x_start == 0
            && y_start == 0
            && x_end >= i64::from(target_size.width)
            && y_end >= i64::from(target_size.height)
    }

    fn supersede_image_op(&mut self, op: &ImageOp) {
        let anchored_transition =
            op.action == ImageAction::Other("transition") && (op.x.is_some() || op.y.is_some());
        let full_cover = self.transition_covers_target(op);
        let pure_write = op.action.is_scale()
            || matches!(
                op.action,
                ImageAction::Horizontal | ImageAction::Vertical | ImageAction::Other("mask_alpha")
            )
            || (op.action == ImageAction::Other("transition")
                && (!anchored_transition || full_cover))
            || (op.action == ImageAction::Other("transition2") && full_cover);
        if !pure_write {
            return;
        }

        let target = op.target.as_ref().unwrap_or(&op.source);

        let is_transition_family =
            matches!(op.action, ImageAction::Other("transition" | "transition2"));
        if target == &op.source && !is_transition_family {
            return;
        }

        let is_scale = op.action.is_scale();
        let Some(pos) = self.image_log.iter().rposition(|old| {
            old.action == op.action
                && old.target.as_ref().unwrap_or(&old.source) == target
                && (is_scale || old.source == op.source)
        }) else {
            return;
        };
        let later_seq = self.image_log[pos].seq;

        let read_later = self.image_log.iter().skip(pos + 1).any(|later| {
            let reads_target = &later.source == target
                || later.source2.as_ref() == Some(target)
                || later.source3.as_ref() == Some(target);
            if !reads_target {
                return false;
            }

            if is_transition_family && later.target.as_ref() == Some(target) {
                return false;
            }

            if is_transition_family && later.action.is_scale() {
                return false;
            }
            true
        }) || self.copy_log.iter().any(|copy| {
            copy.seq > later_seq && matches!(&copy.source, CopySource::Layer(id) if id == target)
        });
        if read_later {
            return;
        }
        let removed = self.image_log.remove(pos);
        self.index_forget_image(&removed);
        self.baked_images.borrow_mut().remove(target);
    }

    fn supersede_full_paint(&mut self, op: &ImageOp) {
        if !matches!(
            op.action,
            ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3
        ) {
            return;
        }
        if op.x.is_some() || op.y.is_some() || op.x2.is_some() || op.y2.is_some() {
            return;
        }

        let target = op.target.as_ref().unwrap_or(&op.source);

        let repeated_full_paint = matches!(op.action, ImageAction::RectPaint3)
            && self.image_log.iter().any(|old| {
                old.action == op.action
                    && old.source == op.source
                    && old.target == op.target
                    && old.set == op.set
                    && old.set2 == op.set2
                    && old.set_str == op.set_str
                    && old.sx == op.sx
                    && old.sy == op.sy
            });
        if repeated_full_paint {
            let paint_seq = op.seq;
            let mut read_seqs: Vec<u64> = self
                .image_log
                .iter()
                .filter(|old| &old.source == target)
                .map(|old| old.seq)
                .chain(
                    self.copy_log
                        .iter()
                        .filter(
                            |copy| matches!(&copy.source, CopySource::Layer(id) if id == target),
                        )
                        .map(|copy| copy.seq),
                )
                .collect();
            read_seqs.sort_unstable();
            let mut dropped = 0usize;
            self.image_log.retain(|old| {
                let old_target = old.target.as_ref().unwrap_or(&old.source);
                if old_target != target || old.seq >= paint_seq {
                    return true;
                }

                let after = read_seqs.partition_point(|seq| *seq <= old.seq);
                if read_seqs.get(after).is_some_and(|seq| *seq < paint_seq) {
                    true
                } else {
                    dropped += 1;
                    false
                }
            });
            if dropped > 0 {
                self.image_log_dropped += dropped as u64;
                self.rebuild_log_indices();
            }
        }
        let same = |old: &ImageOp| {
            old.action == op.action
                && old.source == op.source
                && old.target == op.target
                && old.set == op.set
                && old.set2 == op.set2
                && old.set_str == op.set_str
                && old.sx == op.sx
                && old.sy == op.sy
        };

        let last_read = self
            .image_log
            .iter()
            .filter(|old| &old.source == target)
            .map(|old| old.seq)
            .chain(
                self.copy_log
                    .iter()
                    .filter(|copy| matches!(&copy.source, CopySource::Layer(id) if id == target))
                    .map(|copy| copy.seq),
            )
            .max();
        let before = self.image_log.len();
        match last_read {
            Some(cutoff) => {
                let keep = self
                    .image_log
                    .iter()
                    .filter(|old| same(old) && old.seq <= cutoff)
                    .map(|old| old.seq)
                    .max();
                let keep_seq = keep;
                self.image_log.retain(|old| {
                    if !same(old) {
                        return true;
                    }
                    match keep_seq {
                        Some(seq) => old.seq == seq,
                        None => false,
                    }
                });
            }
            None => self.image_log.retain(|old| !same(old)),
        }
        if self.image_log.len() != before {
            self.rebuild_log_indices();
        }
        self.baked_images.borrow_mut().remove(target);
    }

    fn arg_slot_missing(&mut self, command: &str, slot: u8) {
        self.push_diag(
            command,
            error::unimplemented(
                error::code::ARG_MISSING,
                format!("slot {slot} is not in `{command}`'s ysc argument table"),
            ),
        );
    }

    fn arg_type(&mut self, command: &str, name: &str, expected: &str, value: &Value) {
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

fn viewport_to_size(v: Viewport) -> SizeU32 {
    SizeU32 {
        width: v.width,
        height: v.height,
    }
}

fn clamp_color(n: i64) -> u32 {
    n.clamp(0, 0x00ff_ffff) as u32
}

fn int_arg(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => Some(*i),
        Value::Float(f) => Some(trunc_f64_to_i64(*f)),
        _ => None,
    }
}

fn trunc_f64_to_i64(f: f64) -> i64 {
    const TWO63: f64 = 9_223_372_036_854_775_808.0;
    if f.is_finite() && f < TWO63 && f >= -TWO63 {
        f as i64
    } else {
        i64::MIN
    }
}

fn note_at(existing: &mut error::FrameDiag, script: &str, pc: u32, cmd: &str) {
    if existing
        .at
        .iter()
        .any(|a| a.pc == pc && a.script == script && a.cmd.as_deref() == Some(cmd))
    {
        return;
    }
    existing.push_at(&error::DiagAt {
        script: script.to_string(),
        pc,
        cmd: Some(cmd.to_string()),
    });
}

const CGINFO_FLAG_ORDER: &[&str] = &[
    "EXIST", "E", "A", "T", "TID", "TA", "X", "Y", "Z", "MODE", "SX", "SY", "FX", "FY", "FBX",
    "FBY", "FEX", "FEY", "FEZ", "TEX", "ONMOUSE", "ONMOUSE2", "ONMOUSE3", "COLOR", "TRIM", "LINT",
    "LINT2", "MFILE",
];

fn single_flag<'a>(
    flags: &BTreeMap<&'a str, i64>,
    command: &str,
) -> Result<Option<(&'a str, i64)>, Diag> {
    if flags.len() > 1 {
        return Err(error::unimplemented(
            error::code::INFO_MULTI,
            format!(
                "{command} sets {} query fields at once; multi-field LET write-back order is not evidenced",
                flags.len()
            ),
        ));
    }
    Ok(flags.iter().next().map(|(k, v)| (*k, *v)))
}

fn arg_type_diag(command: &str, name: &str, expected: &str) -> Diag {
    error::recoverable(
        error::code::ARG_TYPE,
        format!("{command}[{name}] expects {expected}"),
    )
}

fn flag_value(v: &Value) -> bool {
    match v {
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::Str(b) => !b.is_empty(),
    }
}

fn find_value(params: &[(std::rc::Rc<str>, EngineValue, bool)], name: &str) -> Option<EngineValue> {
    params
        .iter()
        .find(|(n, _, _)| &**n == name)
        .map(|(_, v, _)| v.clone())
}

fn find_int(params: &[(std::rc::Rc<str>, EngineValue, bool)], name: &str) -> Option<i64> {
    find_value(params, name).and_then(|v| v.as_int())
}

fn find_f64(params: &[(std::rc::Rc<str>, EngineValue, bool)], name: &str) -> Option<f64> {
    find_value(params, name).and_then(|v| v.as_f64())
}

fn clamp_frame(frame: i64, frames: u32) -> u32 {
    if frames == 0 {
        return 0;
    }
    let max = i64::from(frames - 1);
    frame.clamp(0, max) as u32
}

fn display_key(key: &[u8]) -> String {
    LayerId::new(key.to_vec()).display()
}

fn find_str<'a>(
    params: &'a [(std::rc::Rc<str>, EngineValue, bool)],
    name: &str,
) -> Option<&'a [u8]> {
    params
        .iter()
        .find(|(n, _, _)| &**n == name)
        .and_then(|(_, v, _)| match v {
            EngineValue::Str(b) => Some(b.as_slice()),
            _ => None,
        })
}

fn flag(params: &[(std::rc::Rc<str>, EngineValue, bool)], name: &str) -> bool {
    find_value(params, name).is_some_and(|v| match v {
        EngineValue::Int(i) => i != 0,
        EngineValue::Float(f) => f != 0.0,
        EngineValue::Str(b) => !b.is_empty(),
    })
}

fn take_file(
    params: &[(std::rc::Rc<str>, EngineValue, bool)],
    diags: &mut Vec<Diag>,
) -> Option<TextureRef> {
    for (name, value, _offset) in params {
        if &**name != "FILE" {
            continue;
        }
        return match value {
            EngineValue::Str(b) if b.is_empty() => Some(TextureRef::SolidBlack1x1),
            EngineValue::Str(b) => Some(TextureRef::Asset(b.clone())),
            _ => {
                diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `FILE` expects a string",
                ));
                None
            }
        };
    }
    None
}

fn mark_param_unimplemented(layer: &mut Layer, reason: &'static str) {
    if matches!(layer.param_status, LayerStatus::Executable) {
        layer.param_status = LayerStatus::Unimplemented(reason);
        layer.refresh_status();
    }
}

fn copy_attributes(src: &Layer, dst: &mut Layer) {
    dst.alpha = src.alpha;
    dst.pending_alpha = src.pending_alpha;
    dst.pending_alpha_dirty = src.pending_alpha_dirty;
    dst.blend = src.blend;
    dst.visible = src.visible;

    dst.alpha_aware = src.alpha_aware;
    dst.transform = src.transform.clone();
    dst.parts = src.parts.clone();
    dst.mask = src.mask.clone();
    dst.transition = src.transition.clone();
    dst.clip = src.clip;
    dst.extra = src.extra.clone();
    dst.texture_status = src.texture_status;
    dst.param_status = src.param_status;
    dst.refresh_status();
}

fn snapshot_region_display(
    size: SizeU32,
    region: CopyRegion,
) -> Option<(SizeU32, Option<(i64, i64)>)> {
    if matches!(region, CopyRegion::Full) {
        return Some((size, None));
    }
    if size.width == 0 || size.height == 0 {
        return Some((
            SizeU32 {
                width: 0,
                height: 0,
            },
            None,
        ));
    }
    let max_x = i64::from(size.width - 1);
    let max_y = i64::from(size.height - 1);
    let (x0, y0, x1, y1) = region.resolve(size.width, size.height);
    let x0 = x0.clamp(0, max_x);
    let y0 = y0.clamp(0, max_y);
    let x1 = x1.clamp(x0, max_x);
    let y1 = y1.clamp(y0, max_y);
    let width = u32::try_from(x1 - x0 + 1).ok()?;
    let height = u32::try_from(y1 - y0 + 1).ok()?;
    (width > 0 && height > 0).then_some((SizeU32 { width, height }, Some((x0, y0))))
}

#[derive(Clone, PartialEq)]
struct ImageResult {
    edit: ScaleEdit,
    source: TextureRef,
    result: CopyId,
}

#[derive(Clone, Copy, PartialEq)]
enum ScaleEdit {
    Scale {
        size: SizeU32,
        linear: bool,
        region: Option<[i32; 4]>,
    },
    Hundredths {
        size: SizeU32,
        region: [i64; 4],
    },
    Size4 {
        size: SizeU32,
        region: Option<[i32; 4]>,
        supersample: bool,
    },
}

enum SurfaceEdit<'a> {
    PageClear,
    Meido(i64),
    Draw(&'a PixelPaint<'a>),
    Mask(&'a crate::FrozenSurface),
    Merge(&'a crate::FrozenSurface, crate::surface::merge::Blend),
    Scale(&'a LayerId, SizeU32, bool, Option<[i32; 4]>),

    ScaleHundredths(&'a LayerId, SizeU32, [i64; 4]),
    Size4(&'a LayerId, SizeU32, Option<[i32; 4]>, bool),
    Rotation(&'a LayerId, i64, bool),
    Resize(&'a LayerId, i64, i64, i64, i64),
    Transform(crate::surface::PixelTransform),
    Repaint(crate::surface::Paint, Option<(i64, i64, i64, i64)>),
}

#[allow(clippy::too_many_arguments)]
fn rect_paint_precheck(
    node: Option<&Node>,
    set: &Option<EngineValue>,
    set2: &Option<EngineValue>,
    set_str: &Option<Vec<u8>>,
    sx: Option<f64>,
    sy: Option<f64>,
) -> Result<(), &'static str> {
    if set.as_ref().and_then(EngineValue::as_int).is_none() {
        return Err("gfx.imageop.set.missing");
    }
    if set2.is_some() {
        return Err("gfx.imageop.set2.unsupported");
    }
    if set_str.is_some() {
        return Err("gfx.imageop.setstr.unsupported");
    }
    if sx.is_some() || sy.is_some() {
        return Err("gfx.imageop.sx.unsupported");
    }

    let node = node.ok_or("gfx.imageop.target.unsupported")?;
    match &node.layer.texture {
        TextureRef::Asset(_)
        | TextureRef::SolidBlack1x1
        | TextureRef::Snapshot(_)
        | TextureRef::Movie { .. } => {}
        TextureRef::Offscreen(_) => return Err("gfx.imageop.target.group"),
        TextureRef::None => return Err("gfx.imageop.texture.none"),
    }

    if node.layer.texture_status != LayerStatus::Executable {
        return Err("gfx.imageop.target.unsupported");
    }
    Ok(())
}

static IMAGE_ACTIONS: &[(&str, ImageAction)] = &[
    ("RECTPAINT", ImageAction::RectPaint),
    ("RECTPAINT2", ImageAction::RectPaint2),
    ("RECTPAINT3", ImageAction::RectPaint3),
    ("TEXT", ImageAction::Text),
    ("SIZE", ImageAction::SizeNearest),
    ("SIZE2", ImageAction::SizeBilinear),
    ("SIZE3", ImageAction::Other("size3")),
    ("SIZE4", ImageAction::Other("size4")),
    ("SIZE4SS", ImageAction::Other("size4ss")),
    ("SIZE5", ImageAction::Other("size5")),
    ("ROTATION", ImageAction::Rotation),
    ("ROTATION2", ImageAction::Other("rotation2")),
    ("RESIZE", ImageAction::Resize),
    ("TRIM", ImageAction::Trim),
    ("MERGE", ImageAction::Merge),
    ("MERGE2", ImageAction::Merge2),
    ("TRANSITION", ImageAction::Other("transition")),
    ("TRANSITION2", ImageAction::Other("transition2")),
    ("XOR", ImageAction::Other("xor")),
    ("AND", ImageAction::Other("and")),
    ("SAIDO", ImageAction::Other("saido")),
    ("MEIDO", ImageAction::Other("meido")),
    ("SEPIA", ImageAction::Other("sepia")),
    ("AKARUSA", ImageAction::Other("akarusa")),
    ("MONO", ImageAction::Other("mono")),
    ("VERTICAL", ImageAction::Vertical),
    ("HORIZONTAL", ImageAction::Horizontal),
    ("MOSAIC", ImageAction::Other("mosaic")),
    ("BLUR", ImageAction::Other("blur")),
    ("BLUR2", ImageAction::Other("blur2")),
    ("BLUR3", ImageAction::Other("blur3")),
    ("BLUR4", ImageAction::Other("blur4")),
    ("BLUR5", ImageAction::Other("blur5")),
    ("BLUR6", ImageAction::Other("blur6")),
    ("DIFFUSION", ImageAction::Other("diffusion")),
    ("REVERSE", ImageAction::Reverse),
    ("WHIRLPOOL", ImageAction::Other("whirlpool")),
    ("RASTER", ImageAction::Other("raster")),
    ("RASTER2", ImageAction::Other("raster2")),
    ("RASTER3", ImageAction::Other("raster3")),
];

fn region_covers_whole(
    size: Option<SizeU32>,
    x: Option<f64>,
    y: Option<f64>,
    x2: Option<f64>,
    y2: Option<f64>,
) -> bool {
    match size {
        None => [x, y, x2, y2].iter().all(Option::is_none),
        Some(size) => {
            let last = |v: u32| f64::from(v.saturating_sub(1));
            x.map_or(true, |v| v.round() <= 0.0)
                && y.map_or(true, |v| v.round() <= 0.0)
                && x2.map_or(true, |v| v.round() >= last(size.width))
                && y2.map_or(true, |v| v.round() >= last(size.height))
        }
    }
}

fn paint_flag(action: &ImageAction, set: Option<&EngineValue>, whole_layer: bool) -> Option<bool> {
    let alpha = set.and_then(EngineValue::as_int);
    match action {
        ImageAction::RectPaint3 => {
            Some(alpha.map_or(true, |value| ((value as u32 >> 24) & 0xff) != 0xff))
        }
        ImageAction::RectPaint2 if alpha == Some(255) => Some(!whole_layer),
        ImageAction::RectPaint2 => Some(true),

        ImageAction::Other("transition" | "transition2") => Some(true),
        _ if action.is_resize() => Some(true),
        _ => None,
    }
}

fn value_truthy(v: &EngineValue) -> bool {
    match v {
        EngineValue::Int(i) => *i != 0,
        EngineValue::Float(f) => *f != 0.0,
        EngineValue::Str(b) => !b.is_empty(),
    }
}

fn active_params(params: &[(std::rc::Rc<str>, EngineValue, bool)]) -> BTreeSet<&str> {
    params
        .iter()
        .filter(|(_, v, _)| value_truthy(v))
        .map(|(n, _, _)| &**n)
        .collect()
}

static CGACT_PRIORITY: &[&str] = &[
    "SIZE",
    "SIZE2",
    "SIZE3",
    "SIZE4",
    "SIZE5",
    "ROTATION",
    "ROTATION2",
    "SAIDO",
    "MEIDO",
    "SEPIA",
    "AKARUSA",
    "MONO",
    "VERTICAL",
    "HORIZONTAL",
    "MOSAIC",
    "BLUR",
    "BLUR2",
    "BLUR3",
    "BLUR4",
    "BLUR5",
    "BLUR6",
    "DIFFUSION",
    "RASTER",
    "RASTER2",
    "RASTER3",
    "WHIRLPOOL",
    "REVERSE",
    "RECTPAINT",
    "RECTPAINT2",
    "RECTPAINT3",
    "TEXT",
    "MERGE",
    "MERGE2",
    "TRANSITION",
    "TRANSITION2",
    "XOR",
    "AND",
    "TRIM",
    "RESIZE",
    "COPY",
    "COPY2",
    "SWAP",
    "SWAP2",
    "TEXCOPY",
    "TEXSSCOPY",
];

fn selected_cgact_action(params: &[(std::rc::Rc<str>, EngineValue, bool)]) -> Option<&'static str> {
    let active = active_params(params);
    CGACT_PRIORITY
        .iter()
        .find(|name| active.contains(**name))
        .copied()
}

fn image_action(name: &str) -> Option<ImageAction> {
    IMAGE_ACTIONS
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .map(|(_, action)| action.clone())
}

fn affine_slot<'a>(a: &'a mut crate::layer::Affine, name: &str) -> Option<&'a mut f64> {
    Some(match name {
        "FBX" => &mut a.bx,
        "FBY" => &mut a.by,
        "FCX" => &mut a.cx,
        "FCY" => &mut a.cy,
        "FEX" => &mut a.ex,
        "FEY" => &mut a.ey,
        "FEZ" => &mut a.ez,
        "FRX" => &mut a.rx,
        "FRY" => &mut a.ry,
        "FRZ" => &mut a.rz,
        _ => return None,
    })
}

fn text_glyph_from_draw(draw: &yu_rt::text::TextGlyphDraw) -> TextGlyph {
    let mut bytes = smallvec::SmallVec::new();
    bytes.extend_from_slice(&draw.bytes);
    TextGlyph {
        bytes,
        codec: draw.codec,
        full: draw.full,
        x: draw.x,
        y: draw.y,
        width: draw.width,
        height: draw.height,
        style: TextGlyphStyle {
            fg: draw.style.fg,
            bg: draw.style.bg,
            antialias: draw.style.antialias,
            gradation: draw.style.gradation,
            bold: draw.style.bold,
        },
        draw_mode: draw.draw_mode,
        bno: draw.bno,
    }
}

fn compound_int(old: i64, rhs: i64, op: u8) -> i64 {
    match op {
        3 => old.wrapping_mul(rhs),
        4 if rhs == 0 => old,
        4 => old.wrapping_div(rhs),
        _ => rhs,
    }
}

fn compound_float(old: f64, rhs: f64, op: u8) -> f64 {
    match op {
        3 => old * rhs,
        4 if rhs == 0.0 => old,
        4 => old / rhs,
        _ => rhs,
    }
}

fn compound_cg_value(layer: &Layer, name: &str, rhs: &EngineValue, op: u8) -> EngineValue {
    let int_rhs = || match rhs {
        EngineValue::Int(n) => Some(*n),
        EngineValue::Float(f) => Some(trunc_f64_to_i64(*f)),
        EngineValue::Str(_) => None,
    };
    let float_rhs = || match rhs {
        EngineValue::Int(n) => Some(*n as f64),
        EngineValue::Float(f) => Some(*f),
        EngineValue::Str(_) => None,
    };
    let transition = layer.transition.as_ref();
    let affine = &layer.transform.affine;
    match name {
        "E" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(layer.visible), n, op))),
        "A" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(layer.alpha), n, op))),
        "X" => int_rhs()
            .map(|n| EngineValue::Int(compound_int(trunc_f64_to_i64(layer.transform.x), n, op))),
        "Y" => int_rhs()
            .map(|n| EngineValue::Int(compound_int(trunc_f64_to_i64(layer.transform.y), n, op))),
        "Z" => int_rhs().map(|n| EngineValue::Int(compound_int(layer.z, n, op))),
        "SX" | "SY" => int_rhs().map(|n| {
            let size = layer.image_size().unwrap_or(SizeU32 {
                width: 0,
                height: 0,
            });
            let old = if name == "SX" {
                size.width
            } else {
                size.height
            };
            EngineValue::Int(compound_int(i64::from(old), n, op))
        }),
        "TEX" => int_rhs().map(|n| EngineValue::Int(compound_int(layer.tex, n, op))),
        "MODE" => {
            int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(layer.blend.code()), n, op)))
        }
        "T" | "TA" => int_rhs().map(|n| {
            let old = transition.map_or(0, |t| if name == "T" { t.t } else { t.ta });
            EngineValue::Int(compound_int(i64::from(old), n, op))
        }),
        "TIDNO" => int_rhs().map(|n| {
            let old = transition.and_then(|t| t.tid_no).unwrap_or(0);
            EngineValue::Int(compound_int(old, n, op))
        }),
        "FX" => float_rhs()
            .map(|n| EngineValue::Float(compound_float(layer.transform.x, n / 100.0, op) * 100.0)),
        "FY" => float_rhs()
            .map(|n| EngineValue::Float(compound_float(layer.transform.y, n / 100.0, op) * 100.0)),
        "FBX" | "FBY" | "FCX" | "FCY" | "FEX" | "FEY" | "FEZ" | "FRX" | "FRY" | "FRZ" => {
            float_rhs().map(|n| {
                let old = match name {
                    "FBX" => affine.bx,
                    "FBY" => affine.by,
                    "FCX" => affine.cx,
                    "FCY" => affine.cy,
                    "FEX" => affine.ex,
                    "FEY" => affine.ey,
                    "FEZ" => affine.ez,
                    "FRX" => affine.rx,
                    "FRY" => affine.ry,
                    _ => affine.rz,
                };
                EngineValue::Float(compound_float(old, n, op))
            })
        }
        "FSD" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(affine.sd), n, op))),
        "FMD" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(affine.md), n, op))),
        "FQU" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(affine.qu), n, op))),
        "F" => int_rhs().map(|n| EngineValue::Int(compound_int(i64::from(affine.flags), n, op))),
        _ => int_rhs().map(|n| {
            let old = layer
                .extra
                .get(name)
                .and_then(EngineValue::as_int)
                .unwrap_or(0);
            EngineValue::Int(compound_int(old, n, op))
        }),
    }
    .unwrap_or_else(|| rhs.clone())
}

fn apply_layer_params(
    layer: &mut Layer,
    params: &[(std::rc::Rc<str>, EngineValue, bool)],
    compound: &[(std::rc::Rc<str>, u8)],
    is_group: bool,
    copy_rect: Option<Option<SizeU32>>,
) -> Vec<Diag> {
    let mut diags = Vec::new();

    layer.param_status = LayerStatus::Executable;
    let mut sx: Option<i64> = None;
    let mut sy: Option<i64> = None;

    let kw_int = |v: &EngineValue| -> Option<i64> {
        match v {
            EngineValue::Int(i) => Some(*i),
            EngineValue::Float(f) => Some(trunc_f64_to_i64(*f)),
            EngineValue::Str(_) => None,
        }
    };

    let mut affine_touched = false;

    let effect_fields_before = layer.transform.affine.has_unimplemented_effect_fields();
    for (name, value, offset) in params {
        let op = compound
            .iter()
            .find_map(|(candidate, op)| (candidate == name).then_some(*op))
            .unwrap_or(0);
        let computed = (op >= 3).then(|| compound_cg_value(layer, name, value, op));
        let value = computed.as_ref().unwrap_or(value);
        let offset = if op >= 3 { &false } else { offset };
        match &**name {
            "FILE" | "ID" | "IDNO" => {}
            "E" => match kw_int(value) {
                Some(n) => layer.set_pending_visible(n != 0),
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `E` expects an integer",
                )),
            },
            "A" => match kw_int(value) {
                Some(n) => layer.set_pending_alpha(n, *offset),
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `A` expects an integer",
                )),
            },

            "X" => match kw_int(value) {
                Some(n) => {
                    let v = n as f64;
                    layer.transform.x = if *offset { layer.transform.x + v } else { v };
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `X` expects a number",
                )),
            },
            "Y" => match kw_int(value) {
                Some(n) => {
                    let v = n as f64;
                    layer.transform.y = if *offset { layer.transform.y + v } else { v };
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `Y` expects a number",
                )),
            },
            "Z" => match kw_int(value) {
                Some(n) => {
                    layer.z = if *offset { layer.z + n } else { n };
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `Z` expects a number",
                )),
            },
            "SX" => sx = kw_int(value),
            "SY" => sy = kw_int(value),

            "TEX" => match kw_int(value) {
                Some(n) => {
                    layer
                        .extra
                        .insert(std::rc::Rc::from("TEX"), EngineValue::Int(n));
                    layer.tex = n;
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `TEX` expects an integer",
                )),
            },
            "MODE" => match kw_int(value) {
                Some(n) => match BlendMode::from_code(n) {
                    Some(m) => {
                        layer.blend = m;
                        match m.confidence() {
                            BlendConfidence::Confirmed | BlendConfidence::Likely => {}

                            BlendConfidence::Unsupported => {}
                            BlendConfidence::Unverified => {
                                mark_param_unimplemented(layer, "gfx.blend.unverified");
                                diags.push(error::unimplemented(
                                    error::code::BLEND_UNVERIFIED,
                                    format!("MODE={n} ({}) fixed-pipeline state is evidenced; semantics not cross-checked", m.name()),
                                ));
                            }
                            BlendConfidence::Unimplemented => {
                                mark_param_unimplemented(layer, "gfx.blend.unsupported");
                                diags.push(error::unimplemented(
                                    error::code::BLEND_UNSUPPORTED,
                                    format!("MODE={n} ({}) shader path is not evidenced", m.name()),
                                ));
                            }
                        }
                    }
                    None => {
                        layer
                            .extra
                            .insert(std::rc::Rc::from("MODE"), EngineValue::Int(n));
                        mark_param_unimplemented(layer, "gfx.blend.unsupported");
                        diags.push(error::unimplemented(
                            error::code::BLEND_UNSUPPORTED,
                            format!("MODE={n} outside the manual's 0..18"),
                        ));
                    }
                },
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `MODE` expects an integer",
                )),
            },
            "T" | "TA" => {
                let Some(n) = kw_int(value) else {
                    diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("argument `{name}` expects an integer"),
                    ));
                    continue;
                };
                let Ok(v) = i16::try_from(n) else {
                    diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("argument `{name}={n}` exceeds the s16 storage range"),
                    ));
                    continue;
                };
                let t = layer.transition.get_or_insert_with(Transition::default);
                if &**name == "T" {
                    t.t = v;
                } else {
                    t.ta = v;
                }
            }

            "TIDNO" => match kw_int(value) {
                Some(n) => {
                    let t = layer.transition.get_or_insert_with(Transition::default);
                    t.tid_no = Some(n);
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `TIDNO` expects an integer",
                )),
            },
            "TID" => match value.as_bytes() {
                Some([]) => {
                    let t = layer.transition.get_or_insert_with(Transition::default);
                    t.tid = None;
                    t.tid_raw = Some(Vec::new());
                    t.tid_no = None;
                }
                Some(b) => {
                    let t = layer.transition.get_or_insert_with(Transition::default);
                    t.tid_raw = Some(b.to_vec());
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `TID` expects a string",
                )),
            },
            "MID" => match value.as_bytes() {
                Some([]) => layer.mask = None,
                Some(b) => {
                    layer.mask = Some(path::normalize(b, None, false).path);
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `MID` expects a string",
                )),
            },

            "RID" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
                mark_param_unimplemented(layer, "gfx.image.rid.unsupported");
                diags.push(error::unimplemented(
                    error::code::IMAGE_RID_UNSUPPORTED,
                    "the `RID` resource-map image path is not implemented (no resource provider)",
                ));
            }

            "LINT" | "LINT2" | "REMALLOC" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }

            "TSX" | "TSY" | "MFILE" | "CASH" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }

            "DXDRAW" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }

            "MIPMAP" | "DXBUF" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }

            "FX" => match kw_int(value) {
                Some(n) => {
                    affine_touched = true;
                    let v = n as f64 / 100.0;
                    layer.transform.x = if *offset { layer.transform.x + v } else { v }
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `FX` expects a number",
                )),
            },
            "FY" => match kw_int(value) {
                Some(n) => {
                    affine_touched = true;
                    let v = n as f64 / 100.0;
                    layer.transform.y = if *offset { layer.transform.y + v } else { v }
                }
                None => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    "argument `FY` expects a number",
                )),
            },

            "FBX" | "FBY" | "FCX" | "FCY" | "FEX" | "FEY" | "FEZ" | "FRX" | "FRY" | "FRZ" => {
                let Some(v) = kw_int(value).map(|n| n as f64) else {
                    diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("argument `{name}` expects a number"),
                    ));
                    continue;
                };
                let Some(slot) = affine_slot(&mut layer.transform.affine, name) else {
                    diags.push(error::recoverable(
                        error::code::PARAM_NONVISUAL,
                        format!("argument `{name}` has no matching affine field"),
                    ));
                    continue;
                };
                affine_touched = true;
                *slot = if *offset { *slot + v } else { v };
            }
            "FSD" | "FMD" | "FQU" | "F" => {
                let Some(n) = kw_int(value) else {
                    diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("argument `{name}` expects an integer"),
                    ));
                    continue;
                };

                affine_touched = true;
                let a = &mut layer.transform.affine;
                match &**name {
                    "FSD" => {
                        let v = n as i32;
                        a.sd = if *offset { a.sd.wrapping_add(v) } else { v };
                    }
                    "FMD" => {
                        let v = n as i32;
                        a.md = if *offset { a.md.wrapping_add(v) } else { v };
                    }

                    "FQU" => a.qu = n as i8,
                    _ => {
                        let v = n as i16;
                        a.flags = if *offset { a.flags.wrapping_add(v) } else { v };
                    }
                }
            }

            "FID" => {
                layer.extra.insert(std::rc::Rc::clone(name), value.clone());
            }
            other => {
                layer.extra.insert(std::rc::Rc::from(other), value.clone());
                diags.push(error::unimplemented(
                    error::code::PARAM_NONVISUAL,
                    format!("argument `{other}` kept as-is; visual semantics unclassified"),
                ));
            }
        }
    }

    if let Some(t) = &mut layer.transition {
        if let Some(raw) = &t.tid_raw {
            t.tid = if raw.is_empty() {
                None
            } else {
                Some(path::normalize(raw, t.tid_no, false).path)
            };
        }
    }

    if layer.extra.contains_key("MODE") {
        mark_param_unimplemented(layer, "gfx.blend.unsupported");
    } else {
        match layer.blend.confidence() {
            BlendConfidence::Unverified => mark_param_unimplemented(layer, "gfx.blend.unverified"),
            BlendConfidence::Unimplemented => {
                mark_param_unimplemented(layer, "gfx.blend.unsupported")
            }
            _ => {}
        }
    }

    if affine_touched
        && !effect_fields_before
        && layer.transform.affine.has_unimplemented_effect_fields()
    {
        diags.push(error::recoverable(
            error::code::AFFINE_EFFECT_UNVERIFIED,
            "affine geometry is implemented; this layer carries main-window/filter fields (rz/ex/ey/sd/md/F), so ordinary draws are no-ops",
        ));
    }
    if layer.mask.is_some() {}

    if is_group {
        let current = layer.group_size();
        let sx = sx.or(current.map(|s| i64::from(s.width)));
        let sy = sy.or(current.map(|s| i64::from(s.height)));
        if let (Some(sx), Some(sy)) = (sx, sy) {
            match (u32::try_from(sx), u32::try_from(sy)) {
                (Ok(w), Ok(h)) => {
                    layer.kind = LayerKind::Group {
                        size: Some(SizeU32 {
                            width: w,
                            height: h,
                        }),
                    };
                }
                _ => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    format!("layer group SX={sx} SY={sy} exceeds u32"),
                )),
            }
        }
    } else {
        if let Some(v) = sx {
            layer
                .extra
                .insert(std::rc::Rc::from("SX"), EngineValue::Int(v));
        }
        if let Some(v) = sy {
            layer
                .extra
                .insert(std::rc::Rc::from("SY"), EngineValue::Int(v));
        }

        let current = if sx.is_some() || sy.is_some() {
            copy_rect.unwrap_or_else(|| layer.image_size())
        } else {
            None
        };
        let w = sx.or_else(|| current.map(|s| i64::from(s.width)));
        let h = sy.or_else(|| current.map(|s| i64::from(s.height)));
        match (w, h) {
            (Some(w), Some(h)) => match (u32::try_from(w), u32::try_from(h)) {
                (Ok(w), Ok(h)) => {
                    layer.kind = LayerKind::Image {
                        size: Some(SizeU32 {
                            width: w,
                            height: h,
                        }),
                    };

                    layer.display_rect = None;
                }
                _ => diags.push(error::recoverable(
                    error::code::ARG_TYPE,
                    format!("image layer SX={w} SY={h} exceeds u32"),
                )),
            },
            (Some(w), None) | (None, Some(w)) => {
                let other = 1i64;
                let (w, h) = if h.is_none() { (w, other) } else { (other, w) };
                match (u32::try_from(w), u32::try_from(h)) {
                    (Ok(w), Ok(h)) => {
                        layer.kind = LayerKind::Image {
                            size: Some(SizeU32 {
                                width: w,
                                height: h,
                            }),
                        };

                        layer.display_rect = None;
                        diags.push(error::recoverable(
                            error::code::IMAGE_SIZE_UNSUPPORTED,
                            "image layer given only one of SX/SY: the missing axis defaults to 1 per the engine layer constructor",
                        ));
                    }
                    _ => diags.push(error::recoverable(
                        error::code::ARG_TYPE,
                        format!("image layer SX={w} SY={h} exceeds u32"),
                    )),
                }
            }
            (None, None) => {}
        }
    }
    layer.refresh_status();
    diags
}

fn text_layer_path(raw: &[u8]) -> LayerId {
    if raw.is_empty() {
        return LayerId::new(Vec::new());
    }
    crate::path::normalize(raw, None, raw.ends_with(b"/")).path
}

#[cfg(test)]
mod snapshot_index_tests {
    use super::*;
    use yu_rt::tables::YscmTable;

    fn state() -> GfxState {
        let table = yu_format::yscm::CommandTable {
            version: 495,
            commands: Vec::new(),
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        };
        let params = ParamTable::new(YscmTable::from_format(table).unwrap());
        GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
    }

    fn snapshot_image_op(seq: u64, source: &LayerId, snapshot: CopyId) -> ImageOp {
        ImageOp {
            seq,
            source: source.clone(),
            source2: None,
            source3: None,
            target: None,
            source_texture: Some(TextureRef::Snapshot(snapshot)),
            target_base: None,
            texts: Vec::new(),
            texts_signature: 0,
            action: ImageAction::Merge,
            set: None,
            set2: None,
            set_str: None,
            sx: None,
            sy: None,
            x: None,
            y: None,
            x2: None,
            y2: None,
            region_from_fixed: false,
            alpha_aware: false,
            source_alpha: 256,
            target_alpha: 256,
            resize_base: None,
            status: OpStatus::Executable,
        }
    }

    #[test]
    fn image_log_compaction_is_explicit_per_state_config() {
        fn remaining(compact: bool) -> usize {
            let mut state = state();
            state.config.compact_image_log = compact;
            let source = LayerId::new(b"src");
            state.create_image(&source, TextureRef::SolidBlack1x1, None);
            state
                .baked_images
                .borrow_mut()
                .insert(source.clone(), (TextureRef::SolidBlack1x1, 256, 1));
            for _ in 0..4_096 {
                let op = snapshot_image_op(1, &source, CopyId(1));
                state.push_image_log(op);
            }
            state.on_event(&VmEvent::FrameStart { frame: 60 });
            state.image_log.len()
        }

        assert_eq!(remaining(false), 4_096);
        assert_eq!(remaining(true), 0);
    }

    #[test]
    fn replacing_copy_keeps_readers_and_releases_unreferenced_metadata() {
        let mut state = state();
        let source = LayerId::new(b"src");
        let dest = LayerId::new(b"dest");
        let other = LayerId::new(b"other");
        state.create_image(&source, TextureRef::SolidBlack1x1, None);
        let copy = |state: &mut GfxState, from: &LayerId, to: &LayerId| {
            state.cgact_copy(CopyKind::Copy2, from, to, None, None, None, None);
            state.copy_log.last().unwrap().id
        };
        let first = copy(&mut state, &source, &dest);
        state.baked_copies.borrow_mut().insert(first);
        let next = copy(&mut state, &source, &dest);
        assert_eq!(state.copy_dest_counts[&dest], 1);
        assert!(!state.snapshot_regions.contains_key(&first));
        assert!(!state.baked_copies.borrow().contains(&first));
        assert!(state.snapshot_regions.contains_key(&next));
        copy(&mut state, &dest, &other);
        copy(&mut state, &source, &dest);
        assert_eq!(state.copy_dest_counts[&dest], 2);
        assert!(state.lookup_copy(next).is_some());
        assert!(state.snapshot_reads.contains_key(&next));
        copy(&mut state, &source, &other);
        assert!(!state.snapshot_reads.contains_key(&next));
        copy(&mut state, &source, &dest);
        assert_eq!(state.copy_dest_counts[&dest], 1);
        assert!(state.lookup_copy(next).is_none());
        let stale = state.copy_log.last().unwrap().id;
        state.set_layer_asset(
            &dest,
            b"replacement".to_vec(),
            SizeU32 {
                width: 4,
                height: 4,
            },
        );
        copy(&mut state, &source, &dest);
        assert_eq!(state.copy_dest_counts[&dest], 1);
        assert!(state.lookup_copy(stale).is_none());
        assert!(!state.snapshot_regions.contains_key(&stale));
        let _ = state.snapshot_readers();
    }

    #[test]
    fn cgend_prunes_logs_once_at_frame_end() {
        let mut state = state();
        let path = LayerId::new(b"tmp".to_vec());
        state.create_image(&path, TextureRef::SolidBlack1x1, None);
        state.push_image_log(snapshot_image_op(10, &path, CopyId(9)));
        assert_eq!(state.image_log.len(), 1);

        let removed = state.remove_subtree(&path);
        state.pending_removed.extend(removed.iter().cloned());
        assert_eq!(state.image_log.len(), 1, "no log trimming at command time");
        state.on_event(&yu_rt::event::VmEvent::FrameEnd { frame: 11 });
        assert!(
            state.image_log.is_empty(),
            "FrameEnd trims all of the frame's deletions at once"
        );
    }

    #[test]
    fn recreated_layer_is_not_pruned_by_pending_removal() {
        let mut state = state();
        let path = LayerId::new(b"tmp".to_vec());
        state.create_image(&path, TextureRef::SolidBlack1x1, None);
        let removed = state.remove_subtree(&path);
        state.pending_removed.extend(removed.iter().cloned());

        state.create_image(&path, TextureRef::SolidBlack1x1, None);
        state.push_image_log(snapshot_image_op(20, &path, CopyId(19)));
        state.on_event(&yu_rt::event::VmEvent::FrameEnd { frame: 21 });
        assert_eq!(
            state.image_log.len(),
            1,
            "image-op entries of rebuilt layers must be kept"
        );
    }

    #[test]
    fn file_reset_forgets_cross_layer_ops_and_preserves_immutable_sources() {
        let mut state = state();
        let dest = LayerId::new(b"dest".to_vec());
        let target = LayerId::new(b"target".to_vec());
        let mut mutable = snapshot_image_op(10, &dest, CopyId(1));
        mutable.target = Some(target.clone());
        mutable.source_texture = None;
        state.push_image_log(mutable);
        let mut immutable = snapshot_image_op(11, &dest, CopyId(2));
        immutable.target = Some(target.clone());
        immutable.source_texture = Some(TextureRef::Asset(b"asset.png".to_vec()));
        state.push_image_log(immutable);

        state.prune_rebound_image_ops(&dest, true);

        assert_eq!(state.image_log.len(), 1);
        assert_eq!(state.image_target_counts.get(&target), Some(&1));
        assert_eq!(
            state.image_log[0].source_texture,
            Some(TextureRef::Asset(b"asset.png".to_vec()))
        );
    }

    #[test]
    fn recreated_temporary_layer_keeps_old_immutable_cross_layer_merge() {
        let mut state = state();
        let source = LayerId::new(b"tmp".to_vec());
        let target = LayerId::new(b"target".to_vec());
        let mut immutable = snapshot_image_op(10, &source, CopyId(1));
        immutable.target = Some(target.clone());
        immutable.source_texture = Some(TextureRef::Asset(b"asset.png".to_vec()));
        state.push_image_log(immutable);
        let mut mutable = snapshot_image_op(11, &source, CopyId(2));
        mutable.target = Some(target);
        mutable.source_texture = None;
        state.push_image_log(mutable);
        state.frame_start_seq = 100;

        state.create_image(&source, TextureRef::SolidBlack1x1, None);

        assert_eq!(state.image_log.len(), 1);
        assert_eq!(state.image_log[0].seq, 10);
        assert_eq!(state.image_target_counts.len(), 1);
    }

    #[test]
    fn absent_cgend_diagnostic_dedupes_across_different_layer_names() {
        let mut state = state();
        state.cgend_names = vec![Some(std::rc::Rc::from("ID"))];
        for id in [b"MISSING_A".as_slice(), b"MISSING_B".as_slice()] {
            state.apply_cgend(&[ArgValue::new(0, Value::Str(id.to_vec()))]);
        }
        let frame = state.frame();
        let diagnostics: Vec<_> = frame
            .diagnostics
            .iter()
            .filter(|diag| diag.code == error::code::LAYER_ALREADY_ABSENT)
            .collect();
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(
            diagnostics[0].detail,
            "deleting layer that never existed (idempotent no-op)"
        );
    }

    #[test]
    fn cross_layer_scale_freezes_hidden_source_text_at_command_time() {
        let mut state = state();
        let source = LayerId::new(b":/W0/BUF".to_vec());
        let dst = LayerId::new(b":/W0/DST".to_vec());
        state.create_image(
            &source,
            TextureRef::SolidBlack1x1,
            Some(SizeU32 {
                width: 64,
                height: 24,
            }),
        );
        Arc::make_mut(&mut state.nodes.get_mut(&source).unwrap().layer).visible = false;
        let draw = TextDraw {
            target: source.clone(),
            bytes: b"A".to_vec(),
            codec: yu_format::Codec::Cp932,
            x: 0,
            y: 0,
            style: TextStyle::default(),
            set: 0,
            bno: None,
            image: None,
        };
        state.push_text_draw(&source, draw.clone());
        state.cgact_image(
            "SIZE",
            ImageAction::SizeBilinear,
            &source,
            Some(dst),
            None,
            None,
            None,
            Some(64.0),
            Some(24.0),
            None,
            None,
            None,
            None,
            false,
        );
        state.clear_layer_texts(&source);
        let image = state.image_log.last().unwrap();
        assert_eq!(image.texts, [draw]);
        assert_ne!(image.texts_signature, 0);
    }

    #[test]
    fn repeated_cross_scale_reuse_follows_the_input_texture_not_a_buffer_address() {
        let mut state = state();
        let assets = crate::ResidentAssets::default();
        // The store keeps the decoded files alive; the state only holds weak references.
        let mut store = Vec::new();
        let publish =
            |store: &mut Vec<std::rc::Rc<crate::surface::Texture>>, name: &[u8], base: u8| {
                let key: std::rc::Rc<[u8]> = std::rc::Rc::from(name);
                let pixels = std::rc::Rc::new(crate::surface::Texture {
                    width: 4,
                    height: 2,
                    rgba: (0..8u8)
                        .flat_map(|n| [base.wrapping_add(n * 3), n, 255 - n, 255])
                        .collect(),
                });
                assets.publish(key.clone(), &pixels);
                store.push(pixels);
                key.to_vec()
            };
        let a = LayerId::new(b":/W0/A".to_vec());
        let b = LayerId::new(b":/W0/B".to_vec());
        let c = LayerId::new(b":/W0/C".to_vec());
        let d = LayerId::new(b":/W0/D".to_vec());
        for (layer, name, base) in [(&a, b"a.png".as_slice(), 0), (&d, b"d.png".as_slice(), 40)] {
            state.create_image(
                layer,
                TextureRef::Asset(publish(&mut store, name, base)),
                Some(SizeU32 {
                    width: 4,
                    height: 2,
                }),
            );
        }
        state.set_resident_assets(assets);
        // C is a frozen copy of A: the SIZE2 input is a frozen version with its own buffer.
        state.cgact_copy(CopyKind::Copy2, &a, &c, None, None, None, None);
        let clean = |state: &GfxState| {
            assert!(
                state
                    .diagnostics()
                    .iter()
                    .all(|diag| matches!(diag.severity, "Info" | "Verbose")),
                "{:?}",
                state.diagnostics()
            );
        };
        let size2 = |state: &mut GfxState, input: &LayerId| {
            state.cgact_image(
                "SIZE2",
                ImageAction::SizeBilinear,
                input,
                Some(b.clone()),
                None,
                None,
                None,
                Some(2.0),
                Some(1.0),
                None,
                None,
                None,
                None,
                false,
            );
            clean(state);
        };
        let version = |state: &GfxState| match &state.nodes[&b].layer.texture {
            TextureRef::Snapshot(id) => *id,
            other => panic!("B shows {other:?}"),
        };
        let pixels = |state: &GfxState, id: CopyId| {
            state
                .frozen_surface(id)
                .unwrap()
                .pixel(0, 0)
                .unwrap()
                .to_vec()
        };
        size2(&mut state, &c);
        let first = version(&state);
        // The script re-issues the same SIZE2 every frame: the frozen version is reused.
        size2(&mut state, &c);
        assert_eq!(version(&state), first);
        let first_pixels = pixels(&state, first);
        // C's version is replaced (its buffer freed) right before C shows other pixels and
        // drives the same SIZE2: a reuse record keyed on the buffer address can meet the
        // fresh buffer on the freed address and keep the old scaled pixels for it.
        state.cgact_copy(CopyKind::Copy2, &d, &c, None, None, None, None);
        clean(&state);
        assert!(matches!(
            state.nodes[&c].layer.texture,
            TextureRef::Snapshot(_)
        ));
        size2(&mut state, &c);
        let second = version(&state);
        assert_ne!(second, first);
        assert_ne!(pixels(&state, second), first_pixels);
        size2(&mut state, &c);
        assert_eq!(version(&state), second);
    }

    /// The settings reopen scales one input into three targets with the same SIZE2/SIZE4;
    /// the second and third target show the pixels of the first result instead of a
    /// third resampling, and a different request still resamples.
    #[test]
    fn identical_scales_of_one_input_share_pixels_across_targets() {
        let mut state = state();
        let assets = crate::ResidentAssets::default();
        let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"a.png".as_slice());
        let pixels = std::rc::Rc::new(crate::surface::Texture {
            width: 4,
            height: 2,
            rgba: (0..8u8).flat_map(|n| [n * 3, n, 255 - n, 255]).collect(),
        });
        assets.publish(key.clone(), &pixels);
        let a = LayerId::new(b":/W0/A".to_vec());
        let b = LayerId::new(b":/W0/B".to_vec());
        let c = LayerId::new(b":/W0/C".to_vec());
        let d = LayerId::new(b":/W0/D".to_vec());
        state.create_image(
            &a,
            TextureRef::Asset(key.to_vec()),
            Some(SizeU32 {
                width: 4,
                height: 2,
            }),
        );
        state.set_resident_assets(assets);
        let _ = pixels;
        let size2 = |state: &mut GfxState, target: &LayerId, width: f64, height: f64| {
            state.cgact_image(
                "SIZE2",
                ImageAction::SizeBilinear,
                &a,
                Some(target.clone()),
                None,
                None,
                None,
                Some(width),
                Some(height),
                None,
                None,
                None,
                None,
                false,
            );
            assert!(
                state
                    .diagnostics()
                    .iter()
                    .all(|diag| matches!(diag.severity, "Info" | "Verbose")),
                "{:?}",
                state.diagnostics()
            );
        };
        let version = |state: &GfxState, layer: &LayerId| match &state.nodes[layer].layer.texture {
            TextureRef::Snapshot(id) => *id,
            other => panic!("{:?} shows {other:?}", layer.display()),
        };
        size2(&mut state, &b, 2.0, 1.0);
        size2(&mut state, &c, 2.0, 1.0);
        size2(&mut state, &d, 1.0, 1.0);
        let (sb, sc, sd) = (
            version(&state, &b),
            version(&state, &c),
            version(&state, &d),
        );
        assert_ne!(sb, sc);
        let rgba =
            |state: &GfxState, id: CopyId| state.frozen_surface(id).unwrap().to_texture().rgba;
        let fresh = state
            .layer_surface(&a)
            .unwrap()
            .scaled(
                SizeU32 {
                    width: 2,
                    height: 1,
                },
                true,
                None,
                state.config.scale_profile,
            )
            .to_texture()
            .rgba;
        assert_eq!(rgba(&state, sb), fresh);
        assert_eq!(rgba(&state, sc), fresh);
        assert_ne!(rgba(&state, sd), fresh);
    }

    /// The SIZE4 keyword value selects the kernel (§7.8a): `4` is the integer box filter the
    /// corpus uses, `1` the mode-41 supersampler, and any other value is skipped with an
    /// `IMAGEOP_UNSUPPORTED` diagnostic that leaves the target untouched.
    #[test]
    fn size4_value_selects_box_filter_or_supersampler() {
        use yu_rt::event::{ArgValue, Domain, VmEvent};
        let params = ["ID", "ID2", "SIZE4", "SX", "SY"];
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![yu_format::yscm::Command {
                    name: "CGACT".into(),
                    argc: params.len() as u8,
                    args: params
                        .iter()
                        .map(|n| yu_format::yscm::Arg {
                            name: (*n).into(),
                            flag: u8::from(matches!(*n, "ID" | "ID2")),
                            kind: 0,
                        })
                        .collect(),
                }],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let slot = |n: &str| {
            table
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let assets = crate::ResidentAssets::default();
        let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"a.png".as_slice());
        let pixels = std::rc::Rc::new(crate::surface::Texture {
            width: 5,
            height: 4,
            rgba: (0..20u8)
                .flat_map(|i| [i, 10 + i, 20 + i, 30 + i])
                .collect(),
        });
        assets.publish(key.clone(), &pixels);
        let a = LayerId::new(b":/W0/A".to_vec());
        let b = LayerId::new(b":/W0/B".to_vec());
        let size = SizeU32 {
            width: 5,
            height: 4,
        };
        state.create_image(&a, TextureRef::Asset(key.to_vec()), Some(size));
        state.create_image(&b, TextureRef::SolidBlack1x1, Some(size));
        state.set_resident_assets(assets);
        let act = |state: &mut GfxState, value: i64| {
            let args = vec![
                ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
                ArgValue::new(slot("ID2"), Value::Str(b"B".to_vec())),
                ArgValue::new(slot("SIZE4"), Value::Int(value)),
                ArgValue::new(slot("SX"), Value::Int(3)),
                ArgValue::new(slot("SY"), Value::Int(3)),
            ];
            let before = state.diagnostics().len();
            state.consume_events(&[VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args,
                script: None,
                pc: None,
            }]);
            state.diagnostics()[before..]
                .iter()
                .map(|d| (d.code.clone(), d.severity.clone()))
                .collect::<Vec<_>>()
        };
        let source = state.layer_surface(&a).unwrap();
        let shown = |state: &GfxState| match &state.nodes[&b].layer.texture {
            TextureRef::Snapshot(id) => state.frozen_surface(*id).unwrap().to_texture().rgba,
            other => panic!("B shows {other:?}"),
        };
        assert!(act(&mut state, 4).is_empty());
        assert_eq!(
            shown(&state),
            source
                .clone()
                .size4(
                    SizeU32 {
                        width: 3,
                        height: 3
                    },
                    None,
                    state.config.scale_profile
                )
                .unwrap()
                .to_texture()
                .rgba
        );
        let second = act(&mut state, 1);
        assert!(
            second.is_empty(),
            "{second:?} all={:?}",
            state.diagnostics()
        );
        assert_eq!(
            shown(&state),
            source
                .size4_supersample(
                    SizeU32 {
                        width: 3,
                        height: 3
                    },
                    None
                )
                .unwrap()
                .to_texture()
                .rgba
        );
        let supersampled = shown(&state);
        let diags = act(&mut state, 2);
        assert_eq!(diags.len(), 1, "{diags:?}");
        assert_eq!(diags[0].1, "Unimplemented");
        assert_eq!(shown(&state), supersampled);
    }

    #[test]
    fn diagnostic_cache_and_extra_image_diagnostics_remain_sorted() {
        let mut state = state();
        state.push_diag("ZTEST", error::verbose("zz.test", "last"));
        state.push_diag("ATEST", error::verbose("aa.test", "first"));
        let id = LayerId::new(b"TEXT".to_vec());
        state
            .text_draws
            .entry(id.clone())
            .or_default()
            .draws
            .push_back(TextDraw {
                target: id,
                bytes: vec![b'A'],
                codec: yu_format::Codec::Cp932,
                x: 0,
                y: 0,
                style: TextStyle::default(),
                set: 0,
                bno: None,
                image: Some(crate::text::TextImage {
                    asset: b"glyph.png".to_vec(),
                    cell: None,
                    width: 1,
                    height: 1,
                    tint: None,
                }),
            });

        for _ in 0..2 {
            let frame = state.frame();
            assert!(frame.diagnostics.windows(2).all(|pair| (
                &pair[0].code,
                &pair[0].command,
                &pair[0].detail
            ) <= (
                &pair[1].code,
                &pair[1].command,
                &pair[1].detail
            )));
            assert_eq!(
                frame
                    .diagnostics
                    .iter()
                    .filter(|diag| diag.code == "gfx.text.image_draws")
                    .count(),
                1
            );
        }
    }

    #[test]
    fn reusing_a_source_only_layer_prunes_mutable_image_reads() {
        let mut state = state();
        let path = LayerId::new(b"tmp".to_vec());
        let mut op = snapshot_image_op(571, &path, CopyId(551));
        op.target = Some(LayerId::new(b"dest".to_vec()));
        op.source_texture = None;
        state.push_image_log(op);
        state.frame_start_seq = 1000;
        state.create_image(&path, TextureRef::SolidBlack1x1, None);
        assert!(state.image_log.is_empty());
        assert!(state.image_source_counts.is_empty());
    }

    #[test]
    fn create_image_rebuilds_snapshot_readers_after_pruning_old_layers() {
        let mut state = state();
        let path = LayerId::new(b"tmp".to_vec());
        state.push_image_log(snapshot_image_op(571, &path, CopyId(551)));
        state.push_image_log(snapshot_image_op(574, &path, CopyId(553)));
        state.frame_start_seq = 1_000;

        state.create_image(&path, TextureRef::SolidBlack1x1, None);

        assert_eq!(state.snapshot_readers(), state.scan_snapshot_readers());
        assert!(!state.snapshot_reads.contains_key(&CopyId(551)));
        assert!(!state.snapshot_reads.contains_key(&CopyId(553)));
    }

    #[test]
    fn deferred_image_op_retries_after_target_creation() {
        let mut state = state();
        let source = LayerId::new(b"src");
        let target = LayerId::new(b"dst");
        state.create_image(&source, TextureRef::SolidBlack1x1, None);
        let mut op = snapshot_image_op(10, &source, CopyId(1));
        op.target = Some(target.clone());
        op.source_texture = None;
        op.action = ImageAction::Merge;
        state.push_image_log(op);
        state.on_event(&VmEvent::FrameStart { frame: 1 });
        assert_eq!(state.image_log.len(), 1);
        assert_eq!(state.image_log[0].seq, 10);
        state.create_image(&target, TextureRef::SolidBlack1x1, None);
        state.on_event(&VmEvent::FrameStart { frame: 2 });
        assert!(state.image_log.iter().all(|entry| entry.seq != 10));
    }

    #[test]
    fn trace_snapshot_escapes_bytes_as_json() {
        let mut state = state();
        let id = LayerId::new(b":/W0/a\"b\\c\x94\x5c\x01".to_vec());
        let mask = LayerId::new(b"m\x81\x40".to_vec());
        state.create_image(
            &id,
            TextureRef::Asset(b"cg/\x93\x5c\x01.png".to_vec()),
            None,
        );
        let node = state.nodes.get_mut(&id).unwrap();
        std::sync::Arc::make_mut(&mut node.layer).mask = Some(mask);
        let line = state.trace_snapshot();
        assert!(
            line.contains(":/W0/a\\\"b\\\\c\\u0094\\\\\\u0001\",\"image\","),
            "{line}"
        );
        assert!(
            line.contains(",\"asset:cg/\\u0093\\\\\\u0001.png\","),
            "{line}"
        );
        assert!(line.ends_with("\"m\\u0081@\"]]}"), "{line}");
    }

    /// `trace_command_rows` answers the `trace_snapshot` rows of the layers a command names, in
    /// the port's own resolution: `null` for an absent layer, the `IDNO` suffix applied, `null`
    /// for a command that names no layer.
    #[test]
    fn trace_command_rows_follow_the_command_targets() {
        use yu_rt::event::ArgValue;
        let mut state = state();
        let a = LayerId::new(b":/W0/A".to_vec());
        let numbered = LayerId::new(b":/W0/es.BT.NO.7".to_vec());
        state.create_image(&a, TextureRef::SolidBlack1x1, None);
        state.create_image(&numbered, TextureRef::SolidBlack1x1, None);
        let arg = |slot: u8, text: &str| ArgValue::new(slot, Value::Str(text.as_bytes().to_vec()));
        let snapshot_row = |state: &GfxState, path: &str| {
            let text = state.trace_snapshot();
            let start = text.find(&format!("[\"{path}\"")).unwrap();
            let mut depth = 0usize;
            let mut end = text.len();
            for (i, ch) in text[start..].char_indices() {
                if ch == '[' {
                    depth += 1;
                } else if ch == ']' {
                    depth -= 1;
                    if depth == 0 {
                        end = start + i + 1;
                        break;
                    }
                }
            }
            text[start..end].to_string()
        };
        let rows = state.trace_command_rows("CG", &[arg(0, "A")], None);
        let expected = snapshot_row(&state, ":/W0/A");
        assert_eq!(rows, format!("[{expected}]"));
        assert_eq!(
            state.trace_command_rows("CGEND", &[arg(0, "ZZZ")], None),
            "[null]"
        );
        let both = state.trace_command_rows("CGACT", &[arg(0, "A"), arg(1, "ZZZ")], None);
        assert_eq!(both, format!("[{expected},null]"));
        let direct = state.trace_command_rows("CG", &[], Some((b"es.BT.NO", Some(7))));
        assert_eq!(
            direct,
            format!("[{}]", snapshot_row(&state, ":/W0/es.BT.NO.7"))
        );
        assert_eq!(
            state.trace_command_rows("FONT", &[arg(0, "A")], None),
            "null"
        );
    }

    #[test]
    fn trace_state_snapshot_carries_layers_text_and_buffer_digest() {
        let mut state = state();
        let id = path::normalize(b"A", None, false).path;
        state.create_image(&id, TextureRef::SolidBlack1x1, None);
        let layer = std::sync::Arc::make_mut(&mut state.nodes.get_mut(&id).unwrap().layer);
        layer.kind = LayerKind::Image {
            size: Some(SizeU32 {
                width: 1,
                height: 1,
            }),
        };
        layer.fill = Some([1, 2, 3, 4]);
        state.style.color = 0x112233;
        let text = state.trace_state_snapshot();
        assert!(text.starts_with("{\"layers\":["), "{text}");
        assert!(text.contains("\"text\":{\"size_x\":20,\"size_y\":20,\"color\":1122867,\"color2\":16777215,\"bold\":0,\"antialias\":1,\"draw_mode\":0,\"gradation\":1,\"rotation\":0}"), "{text}");
        assert!(
            text.contains("\":/W0/A\":{\"w\":1,\"h\":1,\"hash\":\"9f64a747e1b97f131fabb6b447296c9b6f0201e79fb3c5356e6c77e89b6a806a\"}"),
            "{text}"
        );
        assert!(text.ends_with("}}"), "{text}");
    }

    /// `cgact_implicit_vectors{_game}.flat.tsv` (`run_cgact_implicit.py`): the layers a CGACT
    /// creates implicitly. A missing `ID` is never created; a missing `ID2`/`ID3`/`ID4` is
    /// created at the handler's entry lookups with `Z=1`, live `A=256` and `E=1`, whatever the
    /// operation. The port replays each vector's recorded arguments and must land on the same
    /// creation state.
    #[test]
    fn cgact_implicit_layers_match_the_engine() {
        use crate::test_evidence::{get, rows};
        let cgact_slots: [(&str, u8); 17] = [
            ("ID", 0),
            ("ID2", 1),
            ("ID3", 2),
            ("ID4", 3),
            ("SET", 5),
            ("SX", 12),
            ("SY", 13),
            ("SIZE", 20),
            ("MERGE", 30),
            ("RESIZE", 37),
            ("VERTICAL", 40),
            ("HORIZONTAL", 41),
            ("REVERSE", 51),
            ("RECTPAINT2", 53),
            ("COPY", 58),
            ("COPY2", 59),
            ("SWAP", 60),
        ];
        let named = |slot: u8| -> Box<str> {
            cgact_slots
                .iter()
                .find(|(_, s)| *s == slot)
                .map_or_else(|| format!("@{slot}").into(), |(n, _)| (*n).into())
        };
        let is_text = |slot: u8| slot < 4;
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![yu_format::yscm::Command {
                    name: "CGACT".into(),
                    argc: 61,
                    args: (0..61u8)
                        .map(|slot| yu_format::yscm::Arg {
                            name: named(slot),
                            flag: u8::from(is_text(slot)),
                            kind: 0,
                        })
                        .collect(),
                }],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let parse_args = |text: &str| -> Vec<yu_rt::event::ArgValue> {
            text.trim_matches(|c| c == '[' || c == ']')
                .split("],[")
                .map(|item| {
                    let mut parts = item.splitn(2, ',');
                    let slot: u8 = parts.next().unwrap().parse().unwrap();
                    let raw = parts.next().unwrap();
                    let value = if let Some(text) = raw.strip_prefix('"') {
                        Value::Str(text.trim_matches('"').as_bytes().to_vec())
                    } else {
                        Value::Int(raw.parse().unwrap())
                    };
                    yu_rt::event::ArgValue::new(slot, value)
                })
                .collect()
        };
        let mut cases = 0;
        for text in [
            include_str!("../../../../reverse/evidence/cgact_implicit_vectors.flat.tsv"),
            include_str!("../../../../reverse/evidence/cgact_implicit_vectors_game.flat.tsv"),
        ] {
            let evidence = rows(text);
            let names = evidence
                .iter()
                .filter_map(|(path, _)| path.strip_suffix(".created"))
                .map(str::to_owned)
                .collect::<Vec<_>>();
            assert_eq!(names.len(), 20, "{names:?}");
            for case in names {
                let mut state =
                    GfxState::new(table.clone(), GfxConfig::new(Viewport::new(1024, 768)));
                let src = LayerId::new(b":/W0/SRC".to_vec());
                state.create_image(
                    &src,
                    TextureRef::SolidBlack1x1,
                    Some(crate::layer::SizeU32 {
                        width: 575,
                        height: 768,
                    }),
                );
                state.consume_events(&[VmEvent::DomainCall {
                    frame: 0,
                    domain: Domain::Graphics,
                    name: "CGACT".into(),
                    args: parse_args(get(&evidence, &format!("{case}.args"))),
                    script: None,
                    pc: None,
                }]);
                let new = LayerId::new(b":/W0/NEW".to_vec());
                let created = get(&evidence, &format!("{case}.created")) == "true";
                assert_eq!(
                    state.nodes.contains_key(&new),
                    created,
                    "{case}: created {}",
                    state.nodes.contains_key(&new)
                );
                if created {
                    let layer = &state.nodes[&new].layer;
                    assert_eq!(layer.z, 1, "{case}: z");
                    assert_eq!(
                        get(&evidence, &format!("{case}.layer.z"))
                            .parse::<i64>()
                            .unwrap(),
                        layer.z,
                        "{case}: evidence z"
                    );
                    assert_eq!(layer.alpha, 256, "{case}: alpha");
                    assert_eq!(
                        get(&evidence, &format!("{case}.layer.alpha"))
                            .parse::<i16>()
                            .unwrap(),
                        layer.alpha,
                        "{case}: evidence alpha"
                    );
                    assert!(layer.visible, "{case}: visible");
                    assert_eq!(
                        get(&evidence, &format!("{case}.layer.visible")),
                        "1",
                        "{case}"
                    );
                    // The size a CGINFO would answer; a target that only received the 1x1
                    // black placeholder is the engine's 1x1 placeholder image. RESIZE on a
                    // missing ID2 is left out: the engine's 1149x1535 there has no rule yet
                    // (no corpus site resizes into ID2).
                    if case != "RESIZE.ID2" {
                        let size =
                            state
                                .layer_surface_size(&new)
                                .unwrap_or(crate::layer::SizeU32 {
                                    width: 1,
                                    height: 1,
                                });
                        assert_eq!(
                            (
                                get(&evidence, &format!("{case}.layer.w"))
                                    .parse::<u32>()
                                    .unwrap(),
                                get(&evidence, &format!("{case}.layer.h"))
                                    .parse::<u32>()
                                    .unwrap()
                            ),
                            (size.width, size.height),
                            "{case}: evidence size"
                        );
                    }
                }
                cases += 1;
            }
        }
        assert_eq!(cases, 40);
        let diff = rows(include_str!(
            "../../../../reverse/evidence/cgact_implicit_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "identical_cases"), "20");
        assert_eq!(get(&diff, "compared_cases"), "20");
        for (path, value) in &diff {
            if path.ends_with(".identical") {
                assert_eq!(value, "true", "{path}");
            }
        }
    }

    /// `resize_id2_vectors{_game}.flat.tsv` (`run_resize_id2.py`): `RESIZE` into a missing or
    /// existing ID2, and the same-layer control. The kernel receives the region keywords as
    /// border deltas with their whole-area default `(0, 0, w-1, h-1)` of the source when
    /// omitted, `SX/SY` are ignored, the source image is the input, and the target ends at
    /// `Z=1`, `A=256`, `E=1` with the transparency flag set.
    #[test]
    fn resize_into_id2_matches_the_engine() {
        use crate::test_evidence::{children, get, ints, rows};
        let named: [(&str, u8); 9] = [
            ("ID", 0),
            ("ID2", 1),
            ("X", 8),
            ("Y", 9),
            ("X2", 10),
            ("Y2", 11),
            ("SX", 12),
            ("SY", 13),
            ("RESIZE", 37),
        ];
        let cg_named: [(&str, u8); 6] = [
            ("ID", 0),
            ("E", 1),
            ("Z", 5),
            ("SX", 6),
            ("SY", 7),
            ("FILE", 29),
        ];
        let command = |name: &str, argc: u8, named: &[(&str, u8)]| yu_format::yscm::Command {
            name: name.into(),
            argc,
            args: (0..argc)
                .map(|slot| yu_format::yscm::Arg {
                    name: named
                        .iter()
                        .find(|(_, s)| *s == slot)
                        .map_or_else(|| format!("@{slot}").into(), |(n, _)| (*n).into()),
                    flag: u8::from(named.iter().any(|(n, _)| *n == "FILE") && slot == 29),
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![command("CG", 38, &cg_named), command("CGACT", 61, &named)],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let parse_args = |text: &str| -> Vec<yu_rt::event::ArgValue> {
            text.trim_matches(|c| c == '[' || c == ']')
                .split("],[")
                .filter(|item| !item.is_empty())
                .map(|item| {
                    let mut parts = item.splitn(2, ',');
                    let slot: u8 = parts.next().unwrap().parse().unwrap();
                    let raw = parts.next().unwrap();
                    let value = if let Some(text) = raw.strip_prefix('"') {
                        Value::Str(text.trim_matches('"').as_bytes().to_vec())
                    } else {
                        Value::Int(raw.parse().unwrap())
                    };
                    yu_rt::event::ArgValue::new(slot, value)
                })
                .collect()
        };
        let mut cases = 0;
        for text in [
            include_str!("../../../../reverse/evidence/resize_id2_vectors.flat.tsv"),
            include_str!("../../../../reverse/evidence/resize_id2_vectors_game.flat.tsv"),
        ] {
            let evidence = rows(text);
            for case in ["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "R9"] {
                let mut state =
                    GfxState::new(table.clone(), GfxConfig::new(Viewport::new(1024, 768)));
                let (w, h) = (
                    get(&evidence, &format!("{case}.source.layer.w"))
                        .parse::<u32>()
                        .unwrap(),
                    get(&evidence, &format!("{case}.source.layer.h"))
                        .parse::<u32>()
                        .unwrap(),
                );
                let src = LayerId::new(b":/W0/SRC".to_vec());
                let new = LayerId::new(b":/W0/NEW".to_vec());
                // A resident RGBA file behind the source layer, as the engine's loaded asset.
                let assets = crate::ResidentAssets::default();
                let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"tip_c01.png".as_slice());
                // A coordinate-coded source: pixel (x, y) is `(x, y, 7, 200)`, so where the
                // retained rectangle lands tells the deltas apart.
                let pixels = std::rc::Rc::new(crate::surface::Texture {
                    width: w,
                    height: h,
                    rgba: (0..w as usize * h as usize)
                        .flat_map(|n| [(n % w as usize) as u8, (n / w as usize) as u8, 7, 200])
                        .collect(),
                });
                assets.publish(key.clone(), &pixels);
                assets.set_alpha_channel(key.clone(), true);
                state.set_resident_assets(assets);
                state.create_image(
                    &src,
                    TextureRef::Asset(key.to_vec()),
                    Some(crate::layer::SizeU32 {
                        width: w,
                        height: h,
                    }),
                );
                {
                    let node = state.nodes.get_mut(&src).unwrap();
                    let layer = Arc::make_mut(&mut node.layer);
                    layer.z = 9;
                }
                for pre in children(&evidence, &format!("{case}.pre")) {
                    let path = format!("{case}.pre.{pre}");
                    let name = get(&evidence, &format!("{path}.command")).trim_matches('"');
                    state.consume_events(&[VmEvent::DomainCall {
                        frame: 0,
                        domain: Domain::Graphics,
                        name: name.into(),
                        args: parse_args(get(&evidence, &format!("{path}.args"))),
                        script: None,
                        pc: None,
                    }]);
                }
                assert_eq!(
                    state.nodes.contains_key(&new),
                    get(&evidence, &format!("{case}.existed_before")) == "true",
                    "{case}: existed before"
                );
                state.consume_events(&[VmEvent::DomainCall {
                    frame: 0,
                    domain: Domain::Graphics,
                    name: "CGACT".into(),
                    args: parse_args(get(&evidence, &format!("{case}.args"))),
                    script: None,
                    pc: None,
                }]);
                assert!(
                    state
                        .diagnostics()
                        .iter()
                        .all(|d| matches!(d.severity, "Info" | "Verbose")),
                    "{case}: {:?}",
                    state.diagnostics()
                );
                assert_eq!(
                    state.nodes.contains_key(&new),
                    get(&evidence, &format!("{case}.created")) == "true",
                    "{case}: created"
                );
                let target = if get(&evidence, &format!("{case}.target")).trim_matches('"') == "NEW"
                {
                    &new
                } else {
                    &src
                };
                let layer = &state.nodes[target].layer;
                assert_eq!(
                    layer.z,
                    get(&evidence, &format!("{case}.layer.z"))
                        .parse::<i64>()
                        .unwrap(),
                    "{case}: z"
                );
                assert_eq!(layer.alpha, 256, "{case}: alpha");
                assert!(layer.visible, "{case}: visible");
                assert_eq!(
                    u8::from(layer.alpha_aware),
                    get(&evidence, &format!("{case}.layer.flag7e"))
                        .parse::<u8>()
                        .unwrap(),
                    "{case}: flag7e"
                );
                let size = state.layer_surface_size(target).expect("target size");
                assert_eq!(
                    (size.width, size.height),
                    (
                        get(&evidence, &format!("{case}.layer.w"))
                            .parse::<u32>()
                            .unwrap(),
                        get(&evidence, &format!("{case}.layer.h"))
                            .parse::<u32>()
                            .unwrap()
                    ),
                    "{case}: size"
                );
                // The kernel's argument order is `(X, X2, Y, Y2)`: the retained source
                // rectangle starts at `(-X, -Y)` and lands at `(X, Y)` in the new canvas.
                let deltas: Vec<i64> = ints(get(&evidence, &format!("{case}.resize_kernel_calls")));
                let (dx, dy) = (deltas[0], deltas[2]);
                let surface = state.layer_surface(target).expect("frozen target");
                let (sx, sy) = ((-dx).max(0), (-dy).max(0));
                let (px, py) = (dx.max(0) + sx, dy.max(0) + sy);
                assert_eq!(
                    surface.pixel(px, py),
                    Some([sx as u8, sy as u8, 7, 200]),
                    "{case}: retained rectangle origin"
                );
                if dx > 0 || dy > 0 {
                    assert_eq!(
                        surface.pixel(dx.max(0) - 1, dy.max(0)),
                        Some([128, 128, 128, 0]),
                        "{case}: expanded border fill"
                    );
                }
                cases += 1;
            }
        }
        assert_eq!(cases, 18);
        let diff = rows(include_str!(
            "../../../../reverse/evidence/resize_id2_vectors_game_diff.flat.tsv"
        ));
        for (path, value) in &diff {
            if path.ends_with(".identical") {
                assert_eq!(value, "true", "{path}");
            }
        }
    }

    /// The classifier's space error (`path_normalize_vectors.tsv`: -1 after `0x45cb10`): the
    /// command is skipped, no layer is touched; a lead byte takes its trail byte with it and an
    /// ID without a path-special byte skips the check.
    #[test]
    fn space_in_id_is_the_classifier_error() {
        let mut state = state();
        state.create_group(&path::normalize(b"W0/", None, true).path);
        let params = |file: &[u8]| {
            vec![
                (
                    std::rc::Rc::from("FILE"),
                    EngineValue::Str(file.to_vec()),
                    false,
                ),
                (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
                (std::rc::Rc::from("E"), EngineValue::Int(1), false),
            ]
        };
        for id in [b"W0/CG 1".as_slice(), b"W0/ ", b"a b/c"] {
            state.apply_cg_resolved(id, None, &params(b""));
            let path = path::normalize(id, None, false).path;
            assert!(!state.nodes.contains_key(&path), "{id:?}");
        }
        let errors: Vec<_> = state
            .diags
            .values()
            .filter(|d| d.code == error::code::LAYER_INVALID_ID)
            .collect();
        assert_eq!(errors.len(), 3, "{:?}", state.diags.keys());
        assert!(errors.iter().all(|d| d.count == 1));
        for id in [b"W0/\x81 ".as_slice(), b"CG 1"] {
            state.apply_cg_resolved(id, None, &params(b""));
            let path = path::normalize(id, None, false).path;
            assert!(state.nodes.contains_key(&path), "{id:?}");
        }
    }
}

#[cfg(test)]
mod subtitle_overlay_tests {
    use super::*;
    use crate::RectI;
    use yu_rt::tables::YscmTable;

    fn state() -> GfxState {
        let table = yu_format::yscm::CommandTable {
            version: 495,
            commands: Vec::new(),
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        };
        let params = ParamTable::new(YscmTable::from_format(table).unwrap());
        GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
    }

    fn subtitle() -> SubtitleOverlay {
        SubtitleOverlay {
            asset: b":subtitle/current".to_vec(),
            rect: RectI {
                x: 312,
                y: 700,
                width: 400,
                height: 40,
            },
        }
    }

    #[test]
    fn normal_frame_draws_subtitle_topmost() {
        let mut state = state();
        state.set_subtitle_overlay(Some(subtitle()));
        let frame = state.frame();
        let screen = frame
            .passes
            .iter()
            .find(|p| p.target == PassTarget::Screen)
            .expect("the screen pass");
        let Some(Op::Layer(last)) = screen.ops.last() else {
            panic!("subtitles should be the screen pass's last op");
        };
        assert_eq!(last.id.display(), ":/SUBTITLE");

        assert_eq!(
            frame.layers.last().unwrap().id.display(),
            ":/SUBTITLE",
            "the subtitle layer should be last in f.layers (max z)"
        );
    }

    #[test]
    fn movie_frame_draws_subtitle_above_movie() {
        let mut state = state();
        state.set_movie_overlay(Some(MovieOverlay {
            asset: b":movie/current".to_vec(),
            rect: RectI {
                x: 0,
                y: 0,
                width: 1024,
                height: 768,
            },
        }));
        state.set_subtitle_overlay(Some(subtitle()));
        let frame = state.frame();
        assert!(frame.layers.iter().any(|l| l.id.display() == ":/MOVIE"));
        let last = frame.layers.last().unwrap();
        assert_eq!(last.id.display(), ":/SUBTITLE");
        assert_eq!(
            frame.passes.len(),
            1,
            "movie mode is still a single screen pass"
        );
        assert_eq!(frame.passes[0].ops.len(), 2, "movie layer + subtitle layer");
    }

    #[test]
    fn clearing_subtitle_removes_layer() {
        let mut state = state();
        state.set_subtitle_overlay(Some(subtitle()));
        state.set_subtitle_overlay(None);
        let frame = state.frame();
        assert!(!frame.layers.iter().any(|l| l.id.display() == ":/SUBTITLE"));
    }

    #[test]
    fn snapshot_capture_excludes_subtitle() {
        let mut state = state();
        state.set_subtitle_overlay(Some(subtitle()));
        if let Some(snapshot) = state.capture_screen_snapshot() {
            assert!(
                snapshot
                    .layer_ids
                    .iter()
                    .all(|id| id.display() != ":/SUBTITLE"),
                "screen snapshots must not include the subtitle layer"
            );
        }
    }
}

#[cfg(test)]
mod rectpaint_flag_tests {
    use super::*;
    use crate::test_evidence::{children, get, int, ints, rows};

    /// `reverse/evidence/rectpaint_flag_vectors.json` (real `0x42ba64`): the transparency flag after
    /// every RECTPAINT variant, through the same decision the command handler uses.
    #[test]
    fn paint_flag_matches_0474_rectpaint_vectors() {
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/rectpaint_flag_vectors.flat.tsv"
        ));
        let action = |name: &str| match name {
            "RECTPAINT" => ImageAction::RectPaint,
            "RECTPAINT2" => ImageAction::RectPaint2,
            "RECTPAINT3" => ImageAction::RectPaint3,
            other => panic!("unknown action {other}"),
        };
        let mut checked = 0;
        for i in children(&evidence, "cases") {
            let case = format!("cases.{i}");
            let name = get(&evidence, &format!("{case}.action")).trim_matches('"');
            let set = int(get(&evidence, &format!("{case}.set")));
            let region = ints(get(&evidence, &format!("{case}.region")));
            let initial = int(get(&evidence, &format!("{case}.initial_flag"))) == 1;
            let flag = int(get(&evidence, &format!("{case}.flag"))) == 1;
            let whole = region.iter().all(|v| *v < 0);
            let got = paint_flag(&action(name), Some(&EngineValue::Int(set)), whole);
            match got {
                Some(value) => assert_eq!(value, flag, "{case}: {name} set={set}"),
                None => assert_eq!(initial, flag, "{case}: {name} must leave the flag alone"),
            }
            checked += 1;
        }
        assert_eq!(checked, 14);
    }

    /// `rectpaint_flag_vectors_game.json` against the SDK run: the transparency flag after every
    /// RECTPAINT variant (12 cases, both initial flag states) is identical on the game build
    /// (`0x42ba64 -> 0x42b528`; the flag lives at `img+0x86` there, `+0x7e` on 0.474).
    #[test]
    fn rectpaint_flag_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/rectpaint_flag_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/rectpaint_flag_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/rectpaint_flag_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "1");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&check, "code.rectpaint.generated"),
            get(&diff, "twins.rectpaint")
        );
    }

    /// `render_boundary_vectors_game.json` against the SDK run: every leaf identical (RESIZE
    /// crops, ROTATION, SIZE2, RECTPAINT clipping/flag, COPY2 cases on the game build's
    /// handlers) and the diff report says so for all 21 cases.
    #[test]
    fn boundary_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/render_boundary_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/render_boundary_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/render_boundary_vectors_game_diff.flat.tsv"
        ));
        let mut identical = 0;
        for (path, value) in &diff {
            if path.ends_with(".identical") {
                assert_eq!(value, "true", "{path}");
                identical += 1;
            }
        }
        assert_eq!(identical, 21);
        assert_eq!(get(&diff, "identical_cases"), "21");
    }

    /// `reverse/evidence/render_boundary_vectors.json` `rectpaint*` (real handler, 4x4 layer):
    /// the flag after each clipped, reversed and whole-cover region, through the same
    /// `whole_layer` decision the command handler and the image log use. A reversed region
    /// writes nothing (`changed = []`) and still sets the flag.
    #[test]
    fn paint_flag_boundary_regions_match_0474_vectors() {
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/render_boundary_vectors.flat.tsv"
        ));
        let size = Some(SizeU32 {
            width: 4,
            height: 4,
        });
        for key in [
            "rectpaint52_2_2_9_9_set020304",
            "rectpaint52_-1_-1_2_2_set020304",
            "rectpaint53_2_2_9_9_set000080",
            "rectpaint53_2_2_1_1_set000080",
            "rectpaint54_-1_-1_2_2_set020304",
            "rectpaint53_0_0_3_3_set0000ff",
        ] {
            let fields: Vec<&str> = key.split('_').collect();
            let action = match fields[0] {
                "rectpaint52" => ImageAction::RectPaint,
                "rectpaint53" => ImageAction::RectPaint2,
                "rectpaint54" => ImageAction::RectPaint3,
                other => panic!("{other}"),
            };
            let region: Vec<i64> = fields[1..5].iter().map(|v| v.parse().unwrap()).collect();
            let set = i64::from_str_radix(fields[5].trim_start_matches("set"), 16).unwrap();
            let changed = ints(get(&evidence, &format!("{key}.changed")));
            if region[2] < region[0] || region[3] < region[1] {
                assert!(
                    changed.is_empty(),
                    "{key}: a reversed region writes nothing"
                );
            }
            let whole = region_covers_whole(
                size,
                Some(region[0] as f64),
                Some(region[1] as f64),
                Some(region[2] as f64),
                Some(region[3] as f64),
            );
            let flag = paint_flag(&action, Some(&EngineValue::Int(set)), whole);
            let recorded = int(get(&evidence, &format!("{key}.flag")));
            match flag {
                Some(value) => assert_eq!(value, recorded == 1, "{key}"),
                // The harness layer starts with flag 0; "leave it alone" keeps it 0.
                None => assert_eq!(recorded, 0, "{key}: RECTPAINT leaves the flag alone"),
            }
        }
        assert!(region_covers_whole(size, None, None, None, None));
        assert!(!region_covers_whole(
            size,
            Some(0.0),
            Some(0.0),
            Some(2.0),
            Some(3.0)
        ));
        assert!(!region_covers_whole(
            size,
            Some(0.0),
            Some(0.0),
            Some(3.0),
            Some(2.0)
        ));
        assert!(region_covers_whole(
            size,
            Some(-9.0),
            Some(-9.0),
            Some(99.0),
            Some(99.0)
        ));
        assert!(region_covers_whole(None, None, None, None, None));
        assert!(!region_covers_whole(None, Some(0.0), None, None, None));
    }
}

#[cfg(test)]
mod alpha_zero_leaf_tests {
    use super::*;
    use yu_rt::tables::YscmTable;

    fn state() -> GfxState {
        let table = yu_format::yscm::CommandTable {
            version: 495,
            commands: Vec::new(),
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        };
        let params = ParamTable::new(YscmTable::from_format(table).unwrap());
        GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
    }

    fn add(state: &mut GfxState, name: &str, alpha: i16, z: i64) -> LayerId {
        let id = LayerId::new(format!(":/W0/{name}").into_bytes());
        state.create_image(
            &id,
            TextureRef::SolidBlack1x1,
            Some(SizeU32 {
                width: 8,
                height: 8,
            }),
        );
        let layer = Arc::make_mut(&mut state.nodes.get_mut(&id).expect("layer").layer);
        layer.alpha = alpha;
        layer.z = z;
        state.invalidate_order(&id);
        id
    }

    #[test]
    fn missing_cg_property_writes_do_not_create_layers() {
        let mut state = state();
        let before = state.nodes.len();
        for (index, name) in ["E", "A", "X", "Y", "Z", "MODE"].into_iter().enumerate() {
            let raw = format!("MISSING{index}");
            state.apply_cg_resolved(
                raw.as_bytes(),
                None,
                &[(std::rc::Rc::from(name), EngineValue::Int(0), false)],
            );
            let path = path::normalize(raw.as_bytes(), None, false).path;
            assert!(!state.nodes.contains_key(&path), "{name} created {raw}");
        }
        assert_eq!(state.nodes.len(), before);
    }

    #[test]
    fn empty_file_still_creates_a_layer() {
        let mut state = state();
        state.apply_cg_resolved(
            b"EMPTY",
            None,
            &[
                (
                    std::rc::Rc::from("FILE"),
                    EngineValue::Str(Vec::new()),
                    false,
                ),
                (std::rc::Rc::from("E"), EngineValue::Int(1), false),
                (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
            ],
        );
        let path = path::normalize(b"EMPTY", None, false).path;
        let layer = state.layer(&path).expect("FILE='' creates the layer");
        assert!(matches!(layer.texture, TextureRef::SolidBlack1x1));
        assert_eq!(
            layer.image_size(),
            Some(SizeU32 {
                width: 1,
                height: 1
            })
        );
        assert_eq!(layer.fill, Some([128, 128, 128, 0]));
    }

    fn screen_layer_ids(frame: &CompositorFrame) -> Vec<String> {
        let screen = frame
            .passes
            .iter()
            .find(|p| p.target == PassTarget::Screen)
            .expect("the screen pass");
        screen
            .ops
            .iter()
            .filter_map(|op| match op {
                Op::Layer(layer) => Some(layer.id.display()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn root_order_tracks_removal_recreation_and_hidden_leaves() {
        let mut state = state();
        let root = LayerId::new(b":/OVERLAY");
        let roots = |s: &GfxState| {
            s.sorted_children(None, &mut ProbeCache::default())
                .iter()
                .map(|id| (*id).clone())
                .collect::<Vec<_>>()
        };
        let initial = roots(&state);
        state.create_group(&root);
        assert!(roots(&state).contains(&root));
        state.remove_subtree(&root);
        assert_eq!(roots(&state), initial);
        state.create_image(&root, TextureRef::SolidBlack1x1, None);
        Arc::make_mut(&mut state.nodes.get_mut(&root).unwrap().layer).alpha = 0;
        assert_eq!(roots(&state), initial);
        Arc::make_mut(&mut state.nodes.get_mut(&root).unwrap().layer).alpha = 256;
        assert!(roots(&state).contains(&root));
    }

    #[test]
    fn snapshot_replay_keeps_referenced_layers_in_draw_order() {
        let mut state = state();
        let top = add(&mut state, "A", 256, 2);
        let hidden = add(&mut state, "HIDDEN", 0, 1);
        let bottom = add(&mut state, "Z", 256, 0);
        let snapshot = state.capture_screen_snapshot().unwrap();
        assert!(snapshot.layers.iter().any(|l| l.id == hidden));
        let replay = snapshot.replay_layers();
        assert_eq!(
            replay.iter().map(|l| &l.id).collect::<Vec<_>>(),
            [&bottom, &top]
        );
        assert!(replay
            .iter()
            .all(|l| Arc::ptr_eq(l, &state.nodes[&l.id].layer)));
    }

    #[test]
    fn alpha_zero_leaf_is_not_drawn_until_revealed() {
        let mut state = state();
        let shown = add(&mut state, "SHOWN", 256, 0);
        let hidden = add(&mut state, "HIDDEN", 0, 1);

        let frame = state.frame();
        let ops = screen_layer_ids(&frame);
        assert!(
            ops.contains(&shown.display()),
            "visible layers should be on screen: {ops:?}"
        );
        assert!(
            !ops.contains(&hidden.display()),
            "an A=0 empty leaf must not emit draw ops: {ops:?}"
        );
        assert!(
            !frame.layers.iter().any(|l| l.id == hidden),
            "an A=0 unreferenced empty leaf does not enter the frame state table"
        );
        assert!(frame.layers.iter().any(|l| l.id == shown));

        Arc::make_mut(&mut state.nodes.get_mut(&hidden).expect("layer").layer).alpha = 256;
        state.invalidate_order(&hidden);
        let frame = state.frame();
        let ops = screen_layer_ids(&frame);
        assert_eq!(
            ops,
            vec![shown.display(), hidden.display()],
            "after display it sorts after visible layers by (z, seq)"
        );
    }

    /// `unsized_set_vectors.json` (real CG/CGINFO/CGACT handlers and compositor on both builds,
    /// identical 14/14): a group is created only with Z/SX/SY (zero dimensions own no canvas and
    /// are never composed, children included); sized sets compose and clip children; CGINFO 0;
    /// COPY2 leaves the target alone; a child of a missing or non-group parent is rejected with
    /// no implicit parent set created; FILE/RID on a group is rejected.
    #[test]
    fn unsized_set_is_never_composed() {
        use crate::test_evidence::{get, int, ints, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/unsized_set_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/unsized_set_vectors_game.flat.tsv"
        ));
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/unsized_set_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "identical_cases"), "14");
        assert_eq!(get(&diff, "differing_leaves"), "0");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&diff, "twins.cginfo"),
            get(&check, "derived.cginfo_handler.game")
        );
        assert_eq!(
            get(&diff, "twins.lookup"),
            get(&check, "code.lookup.generated")
        );
        assert_eq!(get(&diff, "twins.cg"), get(&check, "handlers.1.game"));
        for case in ["unsized", "explicit_0x0", "unsized_e0", "unsized_a128"] {
            let base = format!("{case}.");
            assert_eq!(int(get(&sdk, &format!("{base}pixels.red"))), 0, "{case}");
            assert_eq!(int(get(&sdk, &format!("{base}pixels.green"))), 16, "{case}");
            assert_eq!(
                get(&sdk, &format!("{base}jobs.0.child")),
                "\"BG\"",
                "{case}"
            );
            assert!(
                !sdk.iter().any(|(k, _)| k == &format!("{base}jobs.1.job")),
                "{case}: no job for the set or its child"
            );
        }
        assert_eq!(get(&sdk, "sized_4x4.jobs.0.child"), "\"A\"");
        assert_eq!(get(&sdk, "sized_4x4.jobs.1.child"), "\"G\"");
        assert_eq!(int(get(&sdk, "sized_4x4.pixels.red")), 4);
        assert_eq!(ints(get(&sdk, "sized_2x2_child_1_1.jobs.1.dst_xy")), [1, 1]);
        assert_eq!(int(get(&sdk, "sized_2x2_child_1_1.pixels.red")), 1);
        assert_eq!(get(&sdk, "sized_2x2_child_outside.jobs.0.child"), "\"BG\"");
        assert_eq!(get(&sdk, "sized_2x2_child_outside.jobs.1.child"), "\"G\"");
        assert_eq!(ints(get(&sdk, "cginfo.unsized_sx.let")), [0]);
        assert_eq!(ints(get(&sdk, "cginfo.unsized_sy.let")), [0]);
        assert_eq!(ints(get(&sdk, "cginfo.sized_sx.let")), [2]);
        assert_eq!(ints(get(&sdk, "cginfo.sized_sy.let")), [3]);
        assert_eq!(int(get(&sdk, "copy2_from_unsized.d_w")), 2);
        assert_eq!(int(get(&sdk, "copy2_from_unsized.d_h")), 2);
        // a child command whose parent set does not exist creates nothing
        assert_eq!(int(get(&sdk, "child_of_missing_set.ret")), 4294967295);
        assert_eq!(
            ints(get(&sdk, "child_of_missing_set.errors")),
            [100230, 100240]
        );
        assert_eq!(int(get(&sdk, "child_of_missing_set.root_children")), 0);
        for name in [
            "no_params",
            "z_only",
            "sx_sy_no_z",
            "z_sx_no_sy",
            "z_sy_no_sx",
        ] {
            assert_eq!(
                get(&sdk, &format!("cg_group_creation.{name}.group.exists")),
                "false",
                "{name}: a group needs Z, SX and SY"
            );
        }
        for (name, w, h) in [
            ("z_sx_sy", 2, 2),
            ("z_sx0_sy0", 0, 0),
            ("z_sx0_sy2", 0, 2),
            ("z_sx2_sy0", 2, 0),
        ] {
            let base = format!("cg_group_creation.{name}");
            assert_eq!(get(&sdk, &format!("{base}.group.exists")), "true", "{name}");
            assert_eq!(int(get(&sdk, &format!("{base}.group.w"))), w, "{name}");
            assert_eq!(int(get(&sdk, &format!("{base}.group.h"))), h, "{name}");
        }
        for name in ["file_empty", "file_image", "rid"] {
            let base = format!("cg_group_rejected.{name}");
            assert_eq!(int(get(&sdk, &format!("{base}.ret"))), 4294967295, "{name}");
            assert_eq!(
                ints(get(&sdk, &format!("{base}.errors"))),
                [101280],
                "{name}"
            );
            assert_eq!(
                get(&sdk, &format!("{base}.group.exists")),
                "false",
                "{name}"
            );
        }
        assert_eq!(
            ints(get(&sdk, "child_missing_parent.missing_set_with_z.errors")),
            [100230, 100230]
        );
        assert_eq!(
            int(get(&sdk, "child_missing_parent.missing_set_with_z.layers")),
            0
        );
        assert_eq!(
            ints(get(&sdk, "child_missing_parent.parent_is_image.errors")),
            [100230, 100230]
        );
        assert_eq!(
            get(&sdk, "child_missing_parent.parent_is_image.child_exists"),
            "false"
        );
        for name in ["0x0", "0x2", "2x0", "no_sx_sy"] {
            let base = format!("cg_created_cases.{name}");
            assert_eq!(
                int(get(&sdk, &format!("{base}.pixels.green"))),
                16,
                "{name}"
            );
            assert_eq!(int(get(&sdk, &format!("{base}.pixels.red"))), 0, "{name}");
        }
        for (name, w, h) in [("0x0", 0, 0), ("0x2", 0, 2), ("2x0", 2, 0)] {
            let base = format!("cg_created_cases.{name}");
            assert_eq!(int(get(&sdk, &format!("{base}.group.w"))), w, "{name}");
            assert_eq!(int(get(&sdk, &format!("{base}.group.h"))), h, "{name}");
            assert_eq!(get(&sdk, &format!("{base}.child.exists")), "true", "{name}");
        }
        assert_eq!(get(&sdk, "cg_created_cases.no_sx_sy.group.exists"), "false");
        assert_eq!(get(&sdk, "cg_created_cases.no_sx_sy.child.exists"), "false");
        assert_eq!(int(get(&sdk, "cg_created_cases.2x2.pixels.green")), 12);
        assert_eq!(int(get(&sdk, "cg_created_cases.2x2.pixels.red")), 4);
        assert_eq!(
            get(&sdk, "cg_created_cases.2x2_empty.child.exists"),
            "false"
        );
        assert_eq!(
            int(get(&sdk, "cg_created_cases.2x2_empty.pixels.transparent")),
            4
        );
        assert_eq!(
            int(get(&sdk, "cg_created_cases.created_cginfo.sx.value")),
            0
        );
        assert_eq!(
            int(get(&sdk, "cg_created_cases.created_cginfo.sy.value")),
            0
        );

        let params = |pairs: &[(&str, EngineValue)]| -> Vec<(std::rc::Rc<str>, EngineValue, bool)> {
            pairs
                .iter()
                .map(|(name, value)| (std::rc::Rc::from(*name), value.clone(), false))
                .collect()
        };
        let iv = EngineValue::Int;
        let empty = || params(&[("FILE", EngineValue::Str(Vec::new()))]);
        for extra in [
            vec![],
            vec![("Z", iv(1))],
            vec![("SX", iv(2)), ("SY", iv(2))],
            vec![("Z", iv(1)), ("SX", iv(2))],
            vec![("Z", iv(1)), ("SY", iv(2))],
        ] {
            let mut st = state();
            st.apply_cg_resolved(b"G/", None, &params(&extra));
            assert!(
                !st.nodes
                    .contains_key(&path::normalize(b"G/", None, true).path),
                "{extra:?}: no group without Z, SX and SY"
            );
        }
        let mut st = state();
        st.apply_cg_resolved(
            b"G/",
            None,
            &params(&[("Z", iv(1)), ("SX", iv(0)), ("SY", iv(0))]),
        );
        let g = path::normalize(b"G/", None, true).path;
        assert!(st.nodes.contains_key(&g), "Z, SX and SY create the set");
        assert_eq!(st.query_layer_size(&st.nodes[&g].layer, true).unwrap(), 0);
        st.apply_cg_resolved(
            b"G/A",
            None,
            &[
                (
                    std::rc::Rc::from("FILE"),
                    EngineValue::Str(Vec::new()),
                    false,
                ),
                (std::rc::Rc::from("Z"), iv(1), false),
                (std::rc::Rc::from("E"), iv(1), false),
                (std::rc::Rc::from("A"), iv(256), false),
            ],
        );
        let a = path::normalize(b"G/A", None, false).path;
        assert!(
            st.nodes.contains_key(&a),
            "a child of an unsized set exists"
        );
        let frame = st.frame();
        assert!(
            !screen_layer_ids(&frame).contains(&a.display()),
            "neither the unsized set nor its child is drawn"
        );
        assert!(st.diagnostics().iter().all(|d| d.severity != "Recoverable"));
        for (label, file) in [
            ("file_empty", vec![("FILE", EngineValue::Str(Vec::new()))]),
            (
                "file_image",
                vec![("FILE", EngineValue::Str(b"red".to_vec()))],
            ),
            ("rid", vec![("RID", iv(1))]),
        ] {
            let mut extra = vec![("Z", iv(1)), ("SX", iv(2)), ("SY", iv(2))];
            extra.extend(file);
            let mut st = state();
            st.apply_cg_resolved(b"G/", None, &params(&extra));
            assert!(!st.nodes.contains_key(&g), "{label}: rejected on a group");
            assert!(st
                .diagnostics()
                .iter()
                .any(|d| d.code == error::code::LAYER_KIND));
        }
        let mut st = state();
        st.apply_cg_resolved(b"G/A", None, &empty());
        assert!(!st.nodes.contains_key(&a), "missing parent set rejects CG");
        assert!(st
            .diagnostics()
            .iter()
            .any(|d| d.code == error::code::LAYER_MISSING && d.detail.contains("0x18786")));
        let mut st = state();
        st.apply_cg_resolved(
            b"G",
            None,
            &params(&[("FILE", EngineValue::Str(Vec::new())), ("Z", iv(1))]),
        );
        st.apply_cg_resolved(b"G/A", None, &empty());
        assert!(!st.nodes.contains_key(&a), "image parent rejects child CG");
        let mut st = state();
        st.create_image(
            &path::normalize(b"A", None, false).path,
            TextureRef::SolidBlack1x1,
            None,
        );
        let source = path::normalize(b"A", None, false).path;
        let dest = path::normalize(b"G/A", None, false).path;
        st.cgact_copy(CopyKind::Copy2, &source, &dest, None, None, None, None);
        assert!(
            !st.nodes.contains_key(&dest),
            "CGACT does not create an implicit parent set"
        );
        assert!(st
            .diagnostics()
            .iter()
            .any(|d| d.code == error::code::LAYER_MISSING && d.detail.contains("0x18786")));

        let scene = |sized: bool| {
            let mut state = state();
            let g = LayerId::new(b":/W0/G".to_vec());
            state.create_group(&g);
            if sized {
                state.apply_cg_resolved(
                    b"G/",
                    None,
                    &[
                        (std::rc::Rc::from("SX"), EngineValue::Int(2), false),
                        (std::rc::Rc::from("SY"), EngineValue::Int(2), false),
                    ],
                );
            }
            let a = add(&mut state, "G/A", 256, 1);
            add(&mut state, "BG", 256, 0);
            (state, g, a)
        };
        let (state, g, a) = scene(false);
        assert_eq!(
            state
                .query_layer_size(&state.nodes[&g].layer, true)
                .unwrap(),
            0,
            "CGINFO[SX] of an unsized set is 0"
        );
        let frame = state.frame();
        let screen = frame
            .passes
            .iter()
            .find(|p| p.target == PassTarget::Screen)
            .expect("the screen pass");
        assert!(
            !screen
                .ops
                .iter()
                .any(|op| matches!(op, Op::Group(draw) if draw.offscreen == g)),
            "an unsized set is not drawn"
        );
        assert!(
            !screen_layer_ids(&frame).contains(&a.display()),
            "its children do not reach the screen"
        );
        assert!(
            !frame
                .passes
                .iter()
                .any(|p| p.target == PassTarget::Offscreen(g.clone())),
            "an unsized set gets no offscreen pass"
        );
        let (state, g, a) = scene(true);
        assert_eq!(
            state
                .query_layer_size(&state.nodes[&g].layer, false)
                .unwrap(),
            2
        );
        let frame = state.frame();
        let offscreen = frame
            .passes
            .iter()
            .find(|p| p.target == PassTarget::Offscreen(g.clone()))
            .expect("a sized set composes its children into its canvas");
        assert!(offscreen
            .ops
            .iter()
            .any(|op| matches!(op, Op::Layer(l) if l.id == a)));
        let screen = frame
            .passes
            .iter()
            .find(|p| p.target == PassTarget::Screen)
            .expect("the screen pass");
        assert!(screen
            .ops
            .iter()
            .any(|op| matches!(op, Op::Group(draw) if draw.offscreen == g)));
    }
    #[test]
    fn zz_probe_es53back_z() {
        use yu_rt::event::{ArgValue, Domain, VmEvent};
        let cg_args: Vec<&str> = "ID E A X Y Z SX SY TSX TSY MIPMAP TEX DXBUF DXDRAW FX FY FBX FBY FRX FRY FRZ FCX FCY FSD FMD FQU FID F REMALLOC FILE RID MID MFILE T TID TA MODE CASH LINT LINT2".split(' ').collect();
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![yu_format::yscm::Command {
                    name: "CG".into(),
                    argc: cg_args.len() as u8,
                    args: cg_args
                        .iter()
                        .map(|n| yu_format::yscm::Arg {
                            name: (*n).into(),
                            flag: u8::from(*n == "ID" || *n == "FILE"),
                            kind: 0,
                        })
                        .collect(),
                }],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let mut state = GfxState::new(table, GfxConfig::new(Viewport::new(1024, 768)));
        // the layer already exists (created earlier in the boot script) when the traced command runs
        state.consume_events(&[VmEvent::DomainCall {
            frame: 0,
            domain: Domain::Graphics,
            name: "CG".into(),
            args: vec![
                ArgValue::new(0, Value::Str(b"ES.53BACK".to_vec())),
                ArgValue::new(5, Value::Int(1)),
                ArgValue::new(1, Value::Int(1)),
                ArgValue::new(29, Value::Str(Vec::new())),
            ],
            script: Some(9),
            pc: Some(90),
        }]);
        let before = state
            .layer(&LayerId::new(b":/W0/ES.53BACK".to_vec()))
            .unwrap()
            .z;
        eprintln!("ZZ before={before}");
        let args = vec![
            ArgValue::new(0, Value::Str(b"ES.53BACK".to_vec())),
            ArgValue::new(5, Value::Float(9.9e9)),
            ArgValue::new(3, Value::Int(9999)),
            ArgValue::new(4, Value::Int(0)),
            ArgValue::new(6, Value::Int(256)),
            ArgValue::new(7, Value::Int(768)),
            ArgValue::new(29, Value::Str(Vec::new())),
        ];
        state.consume_events(&[VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CG".into(),
            args,
            script: Some(9),
            pc: Some(100),
        }]);
        let layer = state
            .layer(&LayerId::new(b":/W0/ES.53BACK".to_vec()))
            .expect("layer");
        eprintln!(
            "ZZ z={} x={} y={} w={:?} alpha_aware={}",
            layer.z,
            layer.transform.x,
            layer.transform.y,
            layer.image_size(),
            layer.alpha_aware
        );
        assert_eq!(layer.z, 9900000000);
    }

    #[test]
    fn hidden_setting_layers_reuse_order_and_remain_addressable() {
        let mut state = state();
        let shown = add(&mut state, "SHOWN", 256, 1);
        let hidden = add(&mut state, "HIDDEN", 0, 0);
        let parent = state.nodes[&hidden].parent.clone().unwrap();
        let _ = state.frame();
        let order = state.child_order(&state.nodes[&parent]);
        let mut probe = ProbeCache::default();
        let children = state.sorted_children(Some(&parent), &mut probe);
        assert_eq!(children.as_ref(), &[&shown]);
        assert!(std::rc::Rc::ptr_eq(
            &order,
            &state.child_order(&state.nodes[&parent])
        ));
        state.set_layer_asset(
            &hidden,
            b"test".to_vec(),
            SizeU32 {
                width: 8,
                height: 8,
            },
        );
        assert!(state.child_order(&state.nodes[&parent]).contains(&hidden));
        assert!(state.frame().layers.iter().any(|l| l.id == hidden));
    }

    #[test]
    fn z_change_reorders_cached_children() {
        let mut state = state();
        let a = add(&mut state, "A", 256, 0);
        let b = add(&mut state, "B", 256, 1);
        let c = add(&mut state, "C", 256, 2);
        assert_eq!(
            screen_layer_ids(&state.frame()),
            vec![a.display(), b.display(), c.display()]
        );

        Arc::make_mut(&mut state.nodes.get_mut(&b).expect("layer").layer).z = 10;
        state.invalidate_order(&b);
        assert_eq!(
            screen_layer_ids(&state.frame()),
            vec![a.display(), c.display(), b.display()],
            "after a Z change it reorders by the new order"
        );
    }

    #[test]
    /// `render_compositor_vectors.json` `r1_z_order_and_reinsert` (real `0x457c44` / `0x429ecc`) and
    /// its game-build twin (`render_compositor_vectors_game.json`, `0x459df4` / `0x429954`):
    /// siblings ascend in Z with FIFO ties, a `CG[Z=]` update moves the layer to the tail of the
    /// target bucket, extreme Z values keep their order.
    fn cg_z_update_reinserts_at_tail_of_target_z_bucket() {
        use crate::test_evidence::{get, rows};
        for evidence in [
            rows(include_str!(
                "../../../../reverse/evidence/render_compositor_vectors.flat.tsv"
            )),
            rows(include_str!(
                "../../../../reverse/evidence/render_compositor_vectors_game.flat.tsv"
            )),
        ] {
            let base = "r1_z_order_and_reinsert";
            // `[["zneg",-5],["z0",0]]` -> [("zneg", -5), ("z0", 0)]
            let order = |path: &str| -> Vec<(String, i64)> {
                let text = get(&evidence, &format!("{base}.{path}"));
                let mut pairs = Vec::new();
                let mut name = String::new();
                let mut number = String::new();
                let mut in_name = false;
                for ch in text.chars() {
                    match ch {
                        '"' => {
                            if in_name {
                                in_name = false;
                            } else {
                                in_name = true;
                                name.clear();
                            }
                        }
                        _ if in_name => name.push(ch),
                        '-' | '0'..='9' => number.push(ch),
                        ',' | ']' if !number.is_empty() => {
                            pairs.push((name.clone(), number.parse().expect("z")));
                            number.clear();
                        }
                        _ => {}
                    }
                }
                pairs
            };
            let names = |pairs: &[(String, i64)]| -> Vec<String> {
                pairs
                    .iter()
                    .map(|(name, _)| format!(":/W0/{name}"))
                    .collect()
            };
            let mut state = state();
            for (name, z) in order("ascending_order") {
                add(&mut state, &name, 256, z);
            }
            let drawn: Vec<String> = get(&evidence, &format!("{base}.ascending_drawn"))
                .split('"')
                .filter(|cell| {
                    !cell.trim().is_empty()
                        && !cell.contains(',')
                        && !cell.contains('[')
                        && !cell.contains(']')
                })
                .map(|name| format!(":/W0/{name}"))
                .collect();
            assert_eq!(
                screen_layer_ids(&state.frame()),
                drawn,
                "siblings ascend in Z"
            );
            // The reinsert scenario is a fresh sibling set A/B/C (Z 10/20/20).
            let mut state = super::alpha_zero_leaf_tests::state();
            for (name, z) in order("before_reinsert") {
                add(&mut state, &name, 256, z);
            }
            assert_eq!(
                screen_layer_ids(&state.frame()),
                names(&order("before_reinsert"))
            );
            state.apply_cg_resolved(
                b"A",
                None,
                &[(std::rc::Rc::from("Z"), EngineValue::Int(20), false)],
            );
            assert_eq!(
                screen_layer_ids(&state.frame()),
                names(&order("after_z_change_to_20")),
                "moving A into Z=20 places it at the tail, matching 0x429ecc -> 0x457c44"
            );
            state.apply_cg_resolved(
                b"B",
                None,
                &[(std::rc::Rc::from("Z"), EngineValue::Int(20), false)],
            );
            assert_eq!(
                screen_layer_ids(&state.frame()),
                names(&order("after_same_z_reassign")),
                "re-assigning B to its existing Z=20 moves it to the tail"
            );
            let before = state.frame();
            state.apply_cg_resolved(
                b"B",
                None,
                &[(std::rc::Rc::from("Z"), EngineValue::Int(20), false)],
            );
            let after = state.frame();
            assert!(
                before.same_output(&after),
                "re-assigning the tail layer to its own Z leaves frame output unchanged"
            );
            let mut extreme = super::alpha_zero_leaf_tests::state();
            for (name, z) in [("lo", i64::MIN), ("mid", 0), ("hi", i64::MAX)] {
                add(&mut extreme, name, 256, z);
            }
            let drawn: Vec<String> = get(&evidence, &format!("{base}.extreme_i64_drawn"))
                .trim_matches(|c| c == '[' || c == ']')
                .split(',')
                .map(|name| format!(":/W0/{}", name.trim().trim_matches('"')))
                .collect();
            assert_eq!(screen_layer_ids(&extreme.frame()), drawn);
        }
    }

    /// `p0_cginfo_vectors_game.json` against the SDK run: every leaf identical, the diff report
    /// says so for all three sections, and the SET/SET2 keyword numbers it recorded are the
    /// handler-pair derivation of the address check.
    #[test]
    fn cginfo_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p0_cginfo_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p0_cginfo_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p0_cginfo_vectors_game_diff.flat.tsv"
        ));
        for case in ["basic_queries", "onmouse", "trim"] {
            assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
        }
        assert_eq!(get(&diff, "identical_cases"), "3");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        for (twins, derived) in [
            ("twins.cginfo", "derived.cginfo_handler.game"),
            ("twins.info_read", "derived.cginfo_value_read.game"),
        ] {
            assert_eq!(get(&diff, twins), get(&check, derived), "{twins}");
        }
        assert_eq!(get(&diff, "twins.set_set2_keywords"), "[22,23]");
        assert_eq!(get(&check, "keywords.set.game"), "22");
        assert_eq!(get(&check, "keywords.set2.game"), "23");
    }

    #[test]
    fn cginfo_onmouse_accumulates_group_offset_checks_window_bounds_and_packs_rrggbb() {
        struct FixedSampler;
        impl TextureSampler for FixedSampler {
            fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
                Some(SizeU32 {
                    width: 4,
                    height: 4,
                })
            }
            fn sample(&mut self, _: &TextureRef, x: i64, y: i64) -> Option<[u8; 4]> {
                Some(match (x, y) {
                    (0, 0) => [0x33, 0x22, 0x11, 0x00],
                    (1, 1) => [0x66, 0x55, 0x44, 0x80],
                    (2, 2) => [0x99, 0x88, 0x77, 0xff],
                    _ => [0, 0, 0, 0],
                })
            }
        }
        let params = [
            "ID", "ONMOUSE", "ONMOUSE2", "ONMOUSE3", "COLOR", "SET", "SET2",
        ];
        let cmd = yu_format::yscm::Command {
            name: "CGINFO".into(),
            argc: params.len() as u8,
            args: params
                .into_iter()
                .map(|n| yu_format::yscm::Arg {
                    name: n.into(),
                    flag: u8::from(n == "ID"),
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![cmd],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(100, 100)));
        state.apply_cg_resolved(
            b"G/",
            None,
            &[
                (std::rc::Rc::from("X"), EngineValue::Int(10), false),
                (std::rc::Rc::from("Y"), EngineValue::Int(20), false),
                (std::rc::Rc::from("SX"), EngineValue::Int(40), false),
                (std::rc::Rc::from("SY"), EngineValue::Int(40), false),
                (std::rc::Rc::from("Z"), EngineValue::Int(5), false),
            ],
        );
        state.apply_cg_resolved(
            b"G/L",
            None,
            &[
                (
                    std::rc::Rc::from("FILE"),
                    EngineValue::Str(b"img".to_vec()),
                    false,
                ),
                (std::rc::Rc::from("X"), EngineValue::Int(5), false),
                (std::rc::Rc::from("Y"), EngineValue::Int(6), false),
                (std::rc::Rc::from("Z"), EngineValue::Int(10), false),
            ],
        );
        let q = |state: &GfxState, flag: &str, x: i64, y: i64| {
            let slot = |n: &str| {
                table
                    .params("CGINFO")
                    .unwrap()
                    .iter()
                    .position(|p| p.name == n)
                    .unwrap() as u8
            };
            let args = vec![
                yu_rt::event::ArgValue {
                    slot: slot("ID"),
                    value: Value::Str(b"G/L".to_vec()),
                    offset: false,
                    compound: 0,
                    reference: None,
                },
                yu_rt::event::ArgValue {
                    slot: slot(flag),
                    value: Value::Int(i64::from(flag == "COLOR")),
                    offset: false,
                    compound: 0,
                    reference: None,
                },
                yu_rt::event::ArgValue {
                    slot: slot("SET"),
                    value: Value::Int(x),
                    offset: false,
                    compound: 0,
                    reference: None,
                },
                yu_rt::event::ArgValue {
                    slot: slot("SET2"),
                    value: Value::Int(y),
                    offset: false,
                    compound: 0,
                    reference: None,
                },
            ];
            state
                .query_info_with("CGINFO", &args, Some(&mut FixedSampler))
                .unwrap()
        };
        // `p0_cginfo_vectors.json` `onmouse` (real CGINFO handler; the game-build twin
        // `p0_cginfo_vectors_game.json` is leaf-for-leaf identical — the 2014 handler reads
        // SET/SET2 at keywords 22/23 instead of 21/22, recorded in
        // `p0_cginfo_vectors_game_diff.json`): every query below with the
        // value the engine returned. World (15,26) is local (0,0) = RGBA(0x33,0x22,0x11,0x00)
        // -> 0x332211 (B|G<<8|R<<16); ONMOUSE2 reads alpha, ONMOUSE3 both.
        use crate::test_evidence::{get, int, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p0_cginfo_vectors.flat.tsv"
        ));
        let expect = |name: &str| int(get(&evidence, &format!("onmouse.{name}.val")));
        assert_eq!(
            q(&state, "ONMOUSE", 15, 26),
            Value::Int(expect("onmouse_cursor_15_26_transp"))
        );
        assert_eq!(
            q(&state, "ONMOUSE2", 15, 26),
            Value::Int(expect("onmouse2_cursor_15_26_transp"))
        );
        assert_eq!(
            q(&state, "ONMOUSE3", 15, 26),
            Value::Int(expect("onmouse3_cursor_15_26_transp"))
        );
        assert_eq!(
            q(&state, "ONMOUSE", 16, 27),
            Value::Int(expect("onmouse_override_16_27_semi"))
        );
        assert_eq!(
            q(&state, "ONMOUSE2", 16, 27),
            Value::Int(expect("onmouse2_override_16_27_semi"))
        );
        assert_eq!(
            q(&state, "ONMOUSE3", 16, 27),
            Value::Int(expect("onmouse3_override_16_27_semi"))
        );
        assert_eq!(
            q(&state, "ONMOUSE", 17, 28),
            Value::Int(expect("onmouse_override_17_28_opaque"))
        );
        assert_eq!(
            q(&state, "ONMOUSE2", 17, 28),
            Value::Int(expect("onmouse2_override_17_28_opaque"))
        );
        assert_eq!(
            q(&state, "ONMOUSE3", 17, 28),
            Value::Int(expect("onmouse3_override_17_28_opaque"))
        );
        assert_eq!(
            q(&state, "ONMOUSE", 14, 26),
            Value::Int(expect("onmouse_outside_layer_14_26"))
        );
        assert_eq!(
            q(&state, "ONMOUSE2", 19, 26),
            Value::Int(expect("onmouse2_outside_layer_19_26"))
        );
        assert_eq!(
            q(&state, "ONMOUSE", 100, 26),
            Value::Int(expect("onmouse_outside_window_100_26"))
        );
        assert_eq!(
            q(&state, "ONMOUSE", -1, 26),
            Value::Int(expect("onmouse_neg_window_-1_26"))
        );
        assert_eq!(q(&state, "COLOR", 1, 1), Value::Int(0x665544));
        // Hidden (E=0) and A=0 layers still answer ONMOUSE2 with the pixel alpha.
        fn layer_of(state: &mut GfxState) -> &mut Layer {
            Arc::make_mut(
                &mut state
                    .nodes
                    .get_mut(&path::normalize(b"G/L", None, false).path)
                    .expect("layer")
                    .layer,
            )
        }
        layer_of(&mut state).visible = false;
        assert_eq!(
            q(&state, "ONMOUSE2", 17, 28),
            Value::Int(int(get(&evidence, "onmouse.onmouse2_when_E0")))
        );
        layer_of(&mut state).visible = true;
        layer_of(&mut state).alpha = 0;
        assert_eq!(
            q(&state, "ONMOUSE2", 17, 28),
            Value::Int(int(get(&evidence, "onmouse.onmouse2_when_A0")))
        );
    }

    /// `p0_cginfo_vectors.json` `basic_queries`: the CGINFO property reads of a layer created
    #[test]
    fn lint_and_lint2_queries_match_numbered_and_scalar_writes() {
        fn configured() -> (GfxState, ParamTable) {
            let params = ["ID", "LINT", "LINT2"];
            let cmd = yu_format::yscm::Command {
                name: "CGINFO".into(),
                argc: params.len() as u8,
                args: params
                    .into_iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: n.into(),
                        flag: u8::from(n == "ID"),
                        kind: 0,
                    })
                    .collect(),
            };
            let table = ParamTable::new(
                YscmTable::from_format(yu_format::yscm::CommandTable {
                    version: 474,
                    commands: vec![cmd],
                    messages: Vec::new(),
                    key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
                })
                .unwrap(),
            );
            let mut state = GfxState::new(
                table.clone(),
                GfxConfig::new(Viewport::new(100, 100)).with_button_number_info(true),
            );
            state.cg_names = vec![
                Some(std::rc::Rc::from("LINT")),
                Some(std::rc::Rc::from("LINT2")),
            ];
            state.apply_cg_resolved(
                b"BTN_A1",
                None,
                &[
                    (
                        std::rc::Rc::from("FILE"),
                        EngineValue::Str(b"img".to_vec()),
                        false,
                    ),
                    (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
                ],
            );
            (state, table)
        }

        fn query(state: &GfxState, table: &ParamTable, id: &[u8], field: &str) -> Value {
            let slot = |name: &str| {
                table
                    .params("CGINFO")
                    .unwrap()
                    .iter()
                    .position(|p| p.name == name)
                    .unwrap() as u8
            };
            state
                .query_info(
                    "CGINFO",
                    &[
                        ArgValue::new(slot("ID"), Value::Str(id.to_vec())),
                        ArgValue::new(slot(field), Value::Int(1)),
                    ],
                )
                .unwrap()
        }

        let (mut scalar, table) = configured();
        scalar.apply_cg_parts(
            b"BTN_A1",
            None,
            &[
                ArgValue::new(0, Value::Int(11)),
                ArgValue::new(1, Value::Int(22)),
            ],
            5,
            Some(1),
            Some(2),
        );
        assert_eq!(query(&scalar, &table, b"BTN_A1", "LINT"), Value::Int(11));
        assert_eq!(query(&scalar, &table, b"BTN_A1", "LINT2"), Value::Int(22));
        assert_eq!(query(&scalar, &table, b"MISSING", "LINT"), Value::Int(0));
        assert_eq!(query(&scalar, &table, b"MISSING", "LINT2"), Value::Int(0));

        let (mut batch, table) = configured();
        let names = [b"A".to_vec()];
        for slot in [0, 1] {
            batch.apply_numbered_cg(yu_rt::event::NumberedCg {
                prefix: b"BTN_",
                names: &names,
                suffix: b"1",
                slot,
                frame: 5,
                script: 1,
                pc: 2,
            });
        }
        assert_eq!(query(&batch, &table, b"BTN_A1", "LINT"), Value::Int(1));
        assert_eq!(query(&batch, &table, b"BTN_A1", "LINT2"), Value::Int(1));
        assert_eq!(query(&batch, &table, b"MISSING", "LINT"), Value::Int(0));
        assert_eq!(query(&batch, &table, b"MISSING", "LINT2"), Value::Int(0));
    }

    #[test]
    fn numbered_cg_matches_individual_writes_including_aliases_and_missing_layers() {
        let mut batch = state();
        let mut scalar = state();
        for s in [&mut batch, &mut scalar] {
            s.cg_names = vec![Some(std::rc::Rc::from("LINT2"))];
            add(s, "BTN_A1", 256, 0);
            add(s, "BTN_B1", 256, 1);
        }
        let a = LayerId::new(b":/W0/BTN_A1");
        let held = Arc::clone(&batch.nodes[&a].layer);
        let names = [
            b"A".to_vec(),
            b"B".to_vec(),
            b"new".to_vec(),
            b"A".to_vec(),
            b"x/../BTN_B".to_vec(),
        ];
        let mut host = crate::host::GfxHost::new(std::rc::Rc::new(std::cell::RefCell::new(batch)));
        for (i, name) in names.iter().enumerate() {
            let id = [b"BTN_".as_slice(), name, b"1"].concat();
            scalar.apply_cg_parts(
                &id,
                None,
                &[ArgValue::new(0, Value::Int(i as i64 + 1))],
                5,
                Some(1),
                Some(2),
            );
        }
        yu_rt::event::GraphicsHost::apply_numbered_cg(
            &mut host,
            yu_rt::event::NumberedCg {
                prefix: b"BTN_",
                names: &names,
                suffix: b"1",
                slot: 0,
                frame: 5,
                script: 1,
                pc: 2,
            },
        );
        let shared = host.state();
        let actual = shared.borrow();
        assert_eq!(actual.nodes.len(), scalar.nodes.len());
        for (id, expected) in &scalar.nodes {
            assert_eq!(actual.nodes[id].layer, expected.layer);
        }
        assert_eq!(
            actual.nodes[&a].layer.extra.get("LINT2"),
            Some(&EngineValue::Int(4))
        );
        assert!(!held.extra.contains_key("LINT2"));
    }

    #[test]
    fn button_number_rewrites_preserve_held_layers_and_skip_identical_values() {
        let mut state = state();
        state.cg_names = vec![
            Some(std::rc::Rc::from("LINT2")),
            Some(std::rc::Rc::from("LINT")),
        ];
        let id = add(&mut state, "BUTTON", 256, 0);
        for (slot, name) in [(0, "LINT2"), (1, "LINT")] {
            let set = |value| ArgValue::new(slot, Value::Int(value));
            state.apply_cg_parts(b"BUTTON", None, &[set(17)], 1, None, None);
            let snapshot = Arc::clone(&state.nodes[&id].layer);
            state.apply_cg_parts(b"BUTTON", None, &[set(17)], 2, None, None);
            assert!(Arc::ptr_eq(&snapshot, &state.nodes[&id].layer));
            state.apply_cg_parts(b"BUTTON", None, &[set(18)], 3, None, None);
            assert_eq!(snapshot.extra.get(name), Some(&EngineValue::Int(17)));
            assert_eq!(
                state.nodes[&id].layer.extra.get(name),
                Some(&EngineValue::Int(18))
            );
        }
    }

    #[test]
    fn cg_fast_path_skips_layer_clone_on_noop_and_applies_mutations() {
        let mut state = state();
        state.cg_names = vec![
            Some(std::rc::Rc::from("ID")),
            Some(std::rc::Rc::from("A")),
            Some(std::rc::Rc::from("Z")),
            Some(std::rc::Rc::from("X")),
        ];
        let a = add(&mut state, "A", 0, 0);
        let b = add(&mut state, "B", 256, 1);
        state.apply_cg_parts(
            b"A",
            None,
            &[ArgValue::new(1, Value::Int(0))],
            1,
            None,
            None,
        );
        let held = Arc::clone(&state.nodes.get(&a).expect("A").layer);
        state.apply_cg_parts(
            b"A",
            None,
            &[ArgValue::new(1, Value::Int(0))],
            1,
            None,
            None,
        );
        assert!(Arc::ptr_eq(&held, &state.nodes.get(&a).expect("A").layer));

        state.apply_cg_parts(
            b"A",
            None,
            &[
                ArgValue::new(1, Value::Int(256)),
                ArgValue::new(2, Value::Int(10)),
                ArgValue::new(3, Value::Int(12)),
            ],
            2,
            None,
            None,
        );
        let updated = &state.nodes.get(&a).expect("A").layer;
        assert_eq!(updated.alpha, 0);
        assert_eq!(updated.pending_alpha, 256);
        assert_eq!(updated.z, 10);
        assert_eq!(updated.transform.x, 12.0);
        assert_eq!(screen_layer_ids(&state.frame()), vec![b.display()]);
        state.on_event(&VmEvent::FrameEnd { frame: 2 });
        assert_eq!(state.nodes.get(&a).expect("A").layer.alpha, 256);
        assert_eq!(
            screen_layer_ids(&state.frame()),
            vec![b.display(), a.display()]
        );
    }

    #[test]
    fn window_and_windowinfo_match_0474_unicorn_vectors() {
        // reverse/evidence/p0_window_vectors.json (run_p0_window.py, real 0x458458 init and
        // WINDOW handler): every caption, alpha/E pair, size and default below is read from it.
        use crate::test_evidence::{get, int, ints, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p0_window_vectors.flat.tsv"
        ));
        let text = |path: &str| get(&evidence, path).trim_matches('"').to_string();
        let hex_bytes = |path: &str| -> Vec<u8> {
            let hex = text(path);
            assert!(hex.len() % 2 == 0, "{path}");
            (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex byte"))
                .collect()
        };
        let win_params = [
            "NO",
            "CAPTION",
            "A",
            "E",
            "X",
            "Y",
            "Z",
            "SX",
            "SY",
            "WSX",
            "WSY",
            "ACTIVE",
            "FULLSCREENBUTTON",
            "FULLSCREEN",
            "MINIMIZE",
            "MAXIMIZE",
            "MAXMODE",
            "MINMODE",
            "CLOSEMODE",
            "FLASH",
            "FLASHTIME",
            "CGID",
        ];
        let info_params = [
            "NO",
            "LET",
            "EXIST",
            "A",
            "E",
            "ACTIVE",
            "CAPTION",
            "X",
            "Y",
            "Z",
            "SX",
            "SY",
            "WSX",
            "WSY",
            "DISPLAYNO",
            "FULLSCREEN",
            "FULLSCREEN2",
            "MINIMIZE",
            "MAXMODE",
            "MINMODE",
            "CLOSEMODE",
        ];
        let mk = |name: &str, args: &[&str]| yu_format::yscm::Command {
            name: name.into(),
            argc: args.len() as u8,
            args: args
                .iter()
                .map(|a| yu_format::yscm::Arg {
                    name: (*a).into(),
                    flag: 0,
                    kind: 0,
                })
                .collect(),
        };
        let table = yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![mk("WINDOW", &win_params), mk("WINDOWINFO", &info_params)],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        };
        let params = ParamTable::new(YscmTable::from_format(table).unwrap());
        let init_caption = hex_bytes("window_caption_ae_flash.init_caption_hex");
        let mut cfg = GfxConfig::new(Viewport::new(1024, 768));
        cfg.window_title = init_caption.clone();
        let mut state = GfxState::new(params, cfg);

        let wslot = |name: &str| win_params.iter().position(|p| *p == name).unwrap() as u8;
        let islot = |name: &str| info_params.iter().position(|p| *p == name).unwrap() as u8;
        let q = |st: &GfxState, no: i64, field: &str| {
            st.query_info(
                "WINDOWINFO",
                &[
                    ArgValue::new(islot("NO"), Value::Int(no)),
                    ArgValue::new(islot(field), Value::Int(1)),
                ],
            )
            .unwrap()
        };

        assert_eq!(q(&state, 0, "CAPTION"), Value::Str(init_caption));
        assert_eq!(q(&state, 0, "A"), Value::Int(256));
        assert_eq!(q(&state, 0, "E"), Value::Int(1));

        // Update CAPTION, "" -> " " fallback, A=0 leaves E=1, FLASH/FLASHTIME emit no diag.
        let updated_caption = hex_bytes("window_caption_ae_flash.updated_caption_hex");
        let (a0, e0) = (
            int(get(&evidence, "window_caption_ae_flash.a0_keeps_e1.A")),
            int(get(&evidence, "window_caption_ae_flash.a0_keeps_e1.E")),
        );
        state.apply_window(&[
            ArgValue::new(wslot("CAPTION"), Value::Str(updated_caption.clone())),
            ArgValue::new(wslot("NO"), Value::Int(0)),
            ArgValue::new(wslot("A"), Value::Int(a0)),
            ArgValue::new(wslot("FLASH"), Value::Int(5)),
            ArgValue::new(wslot("FLASHTIME"), Value::Int(250)),
        ]);
        assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());
        assert_eq!(q(&state, 0, "CAPTION"), Value::Str(updated_caption));
        assert_eq!(q(&state, 0, "A"), Value::Int(a0));
        assert_eq!(q(&state, 0, "E"), Value::Int(e0));

        let fallback = text("window_caption_ae_flash.empty_caption_fallback");
        state.apply_window(&[
            ArgValue::new(wslot("NO"), Value::Int(0)),
            ArgValue::new(wslot("CAPTION"), Value::Str(Vec::new())),
        ]);
        assert_eq!(q(&state, 0, "CAPTION"), Value::Str(fallback.into_bytes()));

        // Partial SX / SY and aspect-preserving WSX / WSY.
        let after_sx = ints(get(
            &evidence,
            "window_sizing_and_constraints.after_sx_1280",
        ));
        state.apply_window(&[
            ArgValue::new(wslot("NO"), Value::Int(0)),
            ArgValue::new(wslot("SX"), Value::Int(after_sx[0])),
        ]);
        assert_eq!(q(&state, 0, "SX"), Value::Int(after_sx[0]));
        assert_eq!(q(&state, 0, "SY"), Value::Int(after_sx[1]));

        let after_sy = ints(get(&evidence, "window_sizing_and_constraints.after_sy_720"));
        state.apply_window(&[
            ArgValue::new(wslot("NO"), Value::Int(0)),
            ArgValue::new(wslot("SY"), Value::Int(after_sy[1])),
        ]);
        assert_eq!(q(&state, 0, "SX"), Value::Int(after_sy[0]));
        assert_eq!(q(&state, 0, "SY"), Value::Int(after_sy[1]));

        let wsx = ints(get(
            &evidence,
            "window_sizing_and_constraints.wsx_640_client_rect",
        ));
        state.apply_window(&[
            ArgValue::new(wslot("NO"), Value::Int(0)),
            ArgValue::new(wslot("WSX"), Value::Int(wsx[0])),
        ]);
        assert_eq!(q(&state, 0, "WSX"), Value::Int(wsx[0]));
        assert_eq!(q(&state, 0, "WSY"), Value::Int(wsx[1]));

        let wsy = ints(get(
            &evidence,
            "window_sizing_and_constraints.wsy_540_client_rect",
        ));
        state.apply_window(&[
            ArgValue::new(wslot("NO"), Value::Int(0)),
            ArgValue::new(wslot("WSY"), Value::Int(wsy[1])),
        ]);
        assert_eq!(q(&state, 0, "WSX"), Value::Int(wsy[0]));
        assert_eq!(q(&state, 0, "WSY"), Value::Int(wsy[1]));

        // Missing window 3 queries return 0 / "" with no error.
        let missing = "secondary_window_and_missing_queries.missing_win3";
        assert_eq!(
            q(&state, 3, "EXIST"),
            Value::Int(int(get(&evidence, &format!("{missing}.EXIST"))))
        );
        assert_eq!(
            q(&state, 3, "SX"),
            Value::Int(int(get(&evidence, &format!("{missing}.SX_int"))))
        );
        assert_eq!(
            q(&state, 3, "CAPTION"),
            Value::Str(text(&format!("{missing}.CAPTION_str")).into_bytes())
        );

        // New secondary window 1 defaults.
        let defaults = "secondary_window_and_missing_queries.new_win1_defaults";
        let field = |name: &str| int(get(&evidence, &format!("{defaults}.{name}")));
        let sub_caption = text(&format!("{defaults}.CAPTION"));
        state.apply_window(&[
            ArgValue::new(
                wslot("CAPTION"),
                Value::Str(sub_caption.clone().into_bytes()),
            ),
            ArgValue::new(wslot("NO"), Value::Int(1)),
        ]);
        assert_eq!(q(&state, 1, "EXIST"), Value::Int(field("EXIST")));
        assert_eq!(q(&state, 1, "SX"), Value::Int(field("SX")));
        assert_eq!(q(&state, 1, "SY"), Value::Int(field("SY")));
        assert_eq!(q(&state, 1, "A"), Value::Int(field("A")));
        assert_eq!(q(&state, 1, "E"), Value::Int(field("E")));
        assert_eq!(
            q(&state, 1, "CAPTION"),
            Value::Str(sub_caption.into_bytes())
        );
        assert_eq!(q(&state, 1, "CLOSEMODE"), Value::Int(field("CLOSEMODE")));
        assert_eq!(q(&state, 1, "MAXMODE"), Value::Int(field("MAXMODE")));
        assert_eq!(q(&state, 1, "MINMODE"), Value::Int(field("MINMODE")));
        assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());
    }

    /// `p0_window_vectors_game.json` against the SDK run: WINDOW (caption, A/E, FLASH,
    /// SX/SY/WSX/WSY, window-0 constraints) and WINDOWINFO (defaults, secondary windows, missing
    /// window queries) are leaf-identical on the game build (handlers `0x44e4f0 -> 0x44f814`,
    /// `0x450130 -> 0x4514a8`, the 25 Win32 import slots paired by imported name, the window
    /// struct displacements their own twins).
    #[test]
    fn window_and_windowinfo_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p0_window_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p0_window_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p0_window_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "5");
        assert_eq!(
            get(&sdk, "window_chrome_modes.minimize.show_calls.0.cmd"),
            "6"
        );
        assert_eq!(
            get(&sdk, "window_chrome_modes.minimize.show_calls.1.cmd"),
            "0"
        );
        assert_eq!(get(&sdk, "window_chrome_modes.maximize.show_calls"), "[]");
        assert_eq!(get(&sdk, "window_chrome_modes.modes.maxmode"), "3");
        assert_eq!(get(&sdk, "window_chrome_modes.modes.minmode"), "2");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(get(&diff, "twins.window"), get(&check, "handlers.87.game"));
        assert_eq!(
            get(&diff, "twins.windowinfo"),
            get(&check, "handlers.89.game")
        );
    }

    /// `p0_arg_range_vectors.json` `cg.float_args` (real `CG` handler `0x42041c` with type-2
    /// float records): every numeric keyword is an integer keyword, so the decoder truncates the
    /// double toward zero before the handler, which stores `X`/`Y` into the int64 fields
    /// (`img+0x60/0x68`; the harness reads the low dword, so `2500000000.0` shows as −1794967296)
    /// and `A` as the pending alpha (`100.6` → 100, `256.9` → 256).
    /// Both port paths are checked: the fast `E/A/X/Y/Z` path (`apply_cg_parts`) and the general
    /// one (`apply_cg_resolved` → `apply_layer_params`), each replaying the cumulative sequence.
    #[test]
    fn float_typed_integer_keywords_truncate_toward_zero() {
        use crate::test_evidence::{get, int, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p0_arg_range_vectors.flat.tsv"
        ));
        let cg_params = ["ID", "E", "A", "X", "Y", "Z", "SX", "SY", "MODE", "FILE"];
        let table = yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::yscm::Command {
                name: "CG".into(),
                argc: cg_params.len() as u8,
                args: cg_params
                    .iter()
                    .map(|a| yu_format::yscm::Arg {
                        name: (*a).into(),
                        flag: 0,
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        };
        let params = ParamTable::new(YscmTable::from_format(table).unwrap());
        let cases: [(&str, &str, f64); 11] = [
            ("X=28.7", "X", 28.7),
            ("X=-28.7", "X", -28.7),
            ("X=0.999", "X", 0.999),
            ("X=-0.999", "X", -0.999),
            ("X=2500000000.0", "X", 2.5e9),
            ("X=-2500000000.0", "X", -2.5e9),
            ("Y=7.5", "Y", 7.5),
            ("A=100.6", "A", 100.6),
            ("A=256.9", "A", 256.9),
            ("A=256.0", "A", 256.0),
            ("Z=10.5", "Z", 10.5),
        ];
        // The harness applies the sequence to one layer; the recorded x/y/pendA are cumulative.
        let mut fast = GfxState::new(params.clone(), GfxConfig::new(Viewport::new(1024, 768)));
        let id = add(&mut fast, "A", 256, 0);
        let mut slow = GfxState::new(params.clone(), GfxConfig::new(Viewport::new(1024, 768)));
        let slow_id = add(&mut slow, "A", 256, 0);
        for (label, kw, value) in cases {
            let base = format!("cg.float_args.{label}");
            assert_eq!(int(get(&evidence, &format!("{base}.ret"))), 0, "{label}");
            assert_eq!(
                get(&evidence, &format!("{base}.errors")).trim(),
                "[]",
                "{label}"
            );
            let slot = |n: &str| {
                params
                    .params("CG")
                    .unwrap()
                    .iter()
                    .position(|p| p.name == n)
                    .unwrap() as u8
            };
            fast.apply_cg_parts(
                b"A",
                None,
                &[ArgValue::new(slot(kw), Value::Float(value))],
                1,
                None,
                None,
            );
            slow.apply_cg_resolved(
                b"A",
                None,
                &[(std::rc::Rc::from(kw), EngineValue::Float(value), false)],
            );
            for (name, state, id) in [("fast", &fast, &id), ("general", &slow, &slow_id)] {
                let layer = &state.nodes[id].layer;
                let low_dword = |v: f64| (v as i64) as i32 as i64;
                assert_eq!(
                    low_dword(layer.transform.x),
                    int(get(&evidence, &format!("{base}.x"))),
                    "{label} ({name} path) x"
                );
                assert_eq!(
                    low_dword(layer.transform.y),
                    int(get(&evidence, &format!("{base}.y"))),
                    "{label} ({name} path) y"
                );
                assert_eq!(
                    i64::from(layer.pending_alpha),
                    int(get(&evidence, &format!("{base}.pendA"))),
                    "{label} ({name} path) pending alpha"
                );
                assert!(
                    state.diagnostics().is_empty(),
                    "{label} ({name}): {:?}",
                    state.diagnostics()
                );
            }
        }
    }

    #[test]
    fn composite_masked_transition_matches_compositor_evidence() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/render_compositor_vectors_game.flat.tsv"
        ));
        let mask_from_evidence = |base: &str| -> Vec<u8> {
            nested_u8(get(&evidence, &format!("{base}.mask")))
                .chunks_exact(4)
                .flat_map(|m| [m[2], m[1], m[0], m[3]])
                .collect()
        };
        let group_path = path::normalize(b"G/", None, false).path;
        for tag in [
            "op_ta0_t256",
            "op_ta0_t0",
            "op_ta0_t128_a128",
            "op_ta1_t256",
            "op_ta128_t64",
            "op_ta128_t64_a128",
            "op_ta128_t256",
            "op_ta256_t256",
            "op_ta64_t256",
            "op_ta256_t64",
            "op_ta256_t64_a128",
            "al_ta0_t256",
            "al_ta1_t64_a128",
            "al_ta128_t256",
            "al_ta128_t64_a128",
            "al_ta256_t64_a128",
            "al_ta256_t64_sa128",
            "al_ta256_t64_sa255",
        ] {
            let base = format!("r2_mask_transition_tid_ta.{tag}");
            let mask_rgba = mask_from_evidence(&base);
            let field = |name: &str| int(get(&evidence, &format!("{base}.params.{name}")));
            let (t, ta, la, flag7e, sa) = (
                field("progress") as i16,
                field("softness") as i16,
                field("layer_a") as i16,
                field("flag7e") == 1,
                field("src_alpha") as u8,
            );
            let expected = nested_u8(get(&evidence, &format!("{base}.pixels")));
            let mut state = state();
            state.apply_cg_resolved(
                b"G/",
                None,
                &[
                    (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
                    (std::rc::Rc::from("SX"), EngineValue::Int(4), false),
                    (std::rc::Rc::from("SY"), EngineValue::Int(1), false),
                ],
            );
            let group = group_path.clone();
            let image = |state: &mut GfxState, id: &LayerId, pixels: Vec<u8>, key: &str| {
                let texture = std::rc::Rc::new(crate::surface::Texture {
                    width: 4,
                    height: 1,
                    rgba: pixels,
                });
                let frozen = CopyId(state.next_copy());
                let surface = crate::FrozenSurface::Asset(
                    crate::FrozenAsset::from_pixels(
                        std::rc::Rc::from(key.as_bytes()),
                        std::rc::Rc::clone(&texture),
                    )
                    .unwrap(),
                );
                state.frozen_pixels.insert(
                    frozen,
                    FrozenVersion {
                        owner: id.clone(),
                        surface,
                        tinted_glyph: false,
                    },
                );
                state.create_image(
                    id,
                    TextureRef::Snapshot(frozen),
                    Some(SizeU32 {
                        width: 4,
                        height: 1,
                    }),
                );
            };
            let background = path::normalize(b"G/D", None, false).path;
            image(&mut state, &background, [60, 40, 20, 255].repeat(4), "D");
            {
                let layer = Arc::make_mut(&mut state.nodes.get_mut(&background).unwrap().layer);
                layer.z = 10;
            }
            let mask = path::normalize(b"G/M", None, false).path;
            image(&mut state, &mask, mask_rgba.clone(), "M");
            {
                let layer = Arc::make_mut(&mut state.nodes.get_mut(&mask).unwrap().layer);
                layer.z = 1;
                layer.visible = false;
            }
            let source = path::normalize(b"G/S", None, false).path;
            image(&mut state, &source, [180, 200, 220, sa].repeat(4), "S");
            {
                let layer = Arc::make_mut(&mut state.nodes.get_mut(&source).unwrap().layer);
                layer.z = 20;
                layer.alpha = la;
                layer.alpha_aware = flag7e;
            }
            state.apply_cg_resolved(
                b"G/S",
                None,
                &[
                    (
                        std::rc::Rc::from("T"),
                        EngineValue::Int(i64::from(t)),
                        false,
                    ),
                    (
                        std::rc::Rc::from("TA"),
                        EngineValue::Int(i64::from(ta)),
                        false,
                    ),
                    (
                        std::rc::Rc::from("TID"),
                        EngineValue::Str(b"G/M".to_vec()),
                        false,
                    ),
                ],
            );
            let surface = state
                .freeze_composite(&group, CopyRegion::Full)
                .unwrap_or_else(|| panic!("{tag}: composition"));
            let mut got = Vec::new();
            for x in 0..4 {
                let px = surface.pixel(x, 0).expect("pixel");
                got.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }
            assert_eq!(got, expected, "{tag}");
        }
    }

    #[test]
    fn non_normal_composite_uses_cropped_asset_origin() {
        let mut state = state();
        let path = LayerId::new(b"crop");
        state.create_image(&path, TextureRef::SolidBlack1x1, None);
        let mut layer = state.layer(&path).unwrap().clone();
        layer.blend = BlendMode::Add;
        layer.alpha = 256;
        let pixels = crate::surface::Texture {
            width: 2,
            height: 2,
            rgba: vec![
                10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255,
            ],
        };
        let asset = crate::FrozenAsset::from_pixels(
            std::rc::Rc::from(b"crop".as_slice()),
            std::rc::Rc::new(pixels),
        )
        .unwrap();
        let surface = crate::FrozenSurface::Asset(asset).copy_region(
            CopyRegion::Partial {
                x: Some(1),
                y: Some(0),
                x2: Some(1),
                y2: Some(1),
            },
            SizeU32 {
                width: 1,
                height: 2,
            },
        );
        let mut composite = crate::surface::composite::Composite::new(
            SizeU32 {
                width: 1,
                height: 2,
            },
            [0; 4],
        );
        composite
            .push(
                surface,
                SizeU32 {
                    width: 1,
                    height: 2,
                },
                0,
                0,
                &layer,
                false,
                TextureFilter::unknown(),
                None,
            )
            .unwrap();
        let output = composite
            .finish(&crate::surface::composite::PendingCache::default())
            .unwrap();
        assert_eq!(output.pixel(0, 0), Some([40, 50, 60, 255]));
        assert_eq!(output.pixel(0, 1), Some([100, 110, 120, 255]));
    }

    /// `merge_copy_vectors.json` `copy2_freeze` (real CGACT handler): `COPY2` copies the pixels
    /// into an immutable snapshot of ID2; overwriting, destroying or rebinding the ID source
    /// afterwards leaves the target unchanged.
    #[test]
    fn copy2_freezes_the_copy_independently_of_the_source() {
        use crate::test_evidence::{get, nested_u8, rows};
        use yu_rt::event::{ArgValue, Domain, VmEvent};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/merge_copy_vectors.flat.tsv"
        ));
        let params = ["ID", "ID2", "COPY", "COPY2"];
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![yu_format::yscm::Command {
                    name: "CGACT".into(),
                    argc: params.len() as u8,
                    args: params
                        .iter()
                        .map(|n| yu_format::yscm::Arg {
                            name: (*n).into(),
                            flag: u8::from(matches!(*n, "ID" | "ID2")),
                            kind: 0,
                        })
                        .collect(),
                }],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let v = nested_u8(get(&evidence, "copy2_freeze.copied_pixel"));
        let copied = [v[0], v[1], v[2], v[3]];
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 256, 0);
        let b = add(&mut state, "B", 256, 1);
        for (id, fill) in [(&a, copied), (&b, [1, 2, 3, 4])] {
            let l = Arc::make_mut(&mut state.nodes.get_mut(id).expect("layer").layer);
            l.fill = Some(fill);
            l.kind = LayerKind::Image {
                size: Some(SizeU32 {
                    width: 4,
                    height: 4,
                }),
            };
        }
        let slot = |n: &str| {
            table
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        state.consume_events(&[VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: vec![
                ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
                ArgValue::new(slot("ID2"), Value::Str(b"B".to_vec())),
                ArgValue::new(slot("COPY2"), Value::Int(1)),
            ],
            script: None,
            pc: None,
        }]);
        let TextureRef::Snapshot(id) = state.nodes[&b].layer.texture else {
            panic!(
                "COPY2 must leave ID2 on a frozen snapshot: {:?}",
                state.nodes[&b].layer.texture
            );
        };
        let frozen = state
            .frozen_surface(id)
            .expect("frozen copy")
            .to_texture()
            .rgba;
        assert_eq!(frozen.chunks_exact(4).count(), 16);
        assert!(frozen.chunks_exact(4).all(|p| p == copied));
        let rebind = |state: &mut GfxState, texture: TextureRef, fill: Option<[u8; 4]>| {
            let l = Arc::make_mut(&mut state.nodes.get_mut(&a).expect("A").layer);
            l.texture = texture;
            l.fill = fill;
        };
        assert_eq!(
            get(&evidence, "copy2_freeze.source_overwrite_ignored"),
            "true"
        );
        rebind(&mut state, TextureRef::SolidBlack1x1, Some([0x99; 4]));
        assert_eq!(
            state
                .frozen_surface(id)
                .expect("frozen copy")
                .to_texture()
                .rgba,
            frozen
        );
        assert_eq!(
            get(&evidence, "copy2_freeze.source_destroy_ignored"),
            "true"
        );
        rebind(&mut state, TextureRef::None, None);
        assert_eq!(
            state
                .frozen_surface(id)
                .expect("frozen copy")
                .to_texture()
                .rgba,
            frozen
        );
        assert_eq!(
            get(&evidence, "copy2_freeze.same_name_rebind_ignored"),
            "true"
        );
        rebind(&mut state, TextureRef::SolidBlack1x1, Some([0x77; 4]));
        assert_eq!(
            state
                .frozen_surface(id)
                .expect("frozen copy")
                .to_texture()
                .rgba,
            frozen
        );
        assert_eq!(get(&evidence, "copy2_freeze.site_count"), "90");
    }

    /// `render_boundary_vectors.json` `copy2_*` (real CGACT COPY2): a region copy keeps the
    /// inclusive (X,Y)-(X2,Y2) window, clips the overhang to the source, copies a 1x1 layer
    /// whole, and a reversed region does not fault — the engine stores a degenerate size of
    /// `w = h = 0xfffffffe` (`x2 - x + 1` in u32) where the port produces a 1x1 copy of the
    /// clamped corner; no corpus site uses a reversed region.
    #[test]
    fn copy2_region_boundaries_match_0474_vectors() {
        use crate::test_evidence::{get, nested_u8, rows};
        use yu_rt::event::{ArgValue, Domain, VmEvent};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/render_boundary_vectors.flat.tsv"
        ));
        let params = ["ID", "ID2", "X", "Y", "X2", "Y2", "COPY2"];
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![yu_format::yscm::Command {
                    name: "CGACT".into(),
                    argc: params.len() as u8,
                    args: params
                        .iter()
                        .map(|n| yu_format::yscm::Arg {
                            name: (*n).into(),
                            flag: u8::from(matches!(*n, "ID" | "ID2")),
                            kind: 0,
                        })
                        .collect(),
                }],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        // The recorded result is the 2x2 window [P10, P11; P14, P15] of the ramp; the port's
        // uniform-fill source stands in for the ramp, so the window's top-left pixel is it.
        let v = nested_u8(get(&evidence, "copy2_same_layer_region.state.pixels"));
        let corner = [v[0], v[1], v[2], v[3]];
        assert_eq!(v.len(), 16, "a 2x2 window");
        let size_of = |key: &str| -> (u32, u32) {
            (
                get(&evidence, &format!("{key}.state.w")).parse().unwrap(),
                get(&evidence, &format!("{key}.state.h")).parse().unwrap(),
            )
        };
        let copy = |args: &[(i64, i64, i64, i64)], same_layer: bool| -> GfxState {
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 256, 0);
            let b = add(&mut state, "B", 256, 1);
            for (id, fill) in [(&a, corner), (&b, [9; 4])] {
                let l = Arc::make_mut(&mut state.nodes.get_mut(id).expect("layer").layer);
                l.fill = Some(fill);
                l.kind = LayerKind::Image {
                    size: Some(SizeU32 {
                        width: 4,
                        height: 4,
                    }),
                };
            }
            let slot = |n: &str| {
                table
                    .params("CGACT")
                    .unwrap()
                    .iter()
                    .position(|p| p.name == n)
                    .unwrap() as u8
            };
            let mut ev = vec![
                ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
                ArgValue::new(
                    slot("ID2"),
                    Value::Str(if same_layer { b"A" } else { b"B" }.to_vec()),
                ),
            ];
            for (x, y, x2, y2) in args {
                ev.push(ArgValue::new(slot("X"), Value::Int(*x)));
                ev.push(ArgValue::new(slot("Y"), Value::Int(*y)));
                ev.push(ArgValue::new(slot("X2"), Value::Int(*x2)));
                ev.push(ArgValue::new(slot("Y2"), Value::Int(*y2)));
            }
            ev.push(ArgValue::new(slot("COPY2"), Value::Int(1)));
            state.consume_events(&[VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args: ev,
                script: None,
                pc: None,
            }]);
            state
        };
        for (key, region, same_layer) in [
            ("copy2_same_layer_region", [(2, 2, 3, 3)], true),
            ("copy2_overhang_clips_to_source", [(2, 2, 9, 9)], false),
        ] {
            let state = copy(&region, same_layer);
            let target = if same_layer {
                LayerId::new(b":/W0/A".to_vec())
            } else {
                LayerId::new(b":/W0/B".to_vec())
            };
            let TextureRef::Snapshot(id) = state.nodes[&target].layer.texture else {
                panic!("{key}: COPY2 leaves a frozen snapshot");
            };
            let tex = state.frozen_surface(id).expect("frozen copy").to_texture();
            assert_eq!((tex.width, tex.height), size_of(key), "{key}");
            assert!(
                tex.rgba.chunks_exact(4).all(|p| p == corner),
                "{key}: the (2,2) corner pixel everywhere"
            );
        }
        // 1x1 layers copy whole.
        let one = nested_u8(get(&evidence, "copy2_1x1.state.pixels"));
        let source_one = [one[0], one[1], one[2], one[3]];
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 256, 0);
        let b = add(&mut state, "B", 256, 1);
        for (id, fill) in [(&a, source_one), (&b, [1, 2, 3, 4])] {
            let l = Arc::make_mut(&mut state.nodes.get_mut(id).expect("layer").layer);
            l.fill = Some(fill);
            l.kind = LayerKind::Image {
                size: Some(SizeU32 {
                    width: 1,
                    height: 1,
                }),
            };
        }
        let slot = |n: &str| {
            table
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        state.consume_events(&[VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: vec![
                ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
                ArgValue::new(slot("ID2"), Value::Str(b"B".to_vec())),
                ArgValue::new(slot("COPY2"), Value::Int(1)),
            ],
            script: None,
            pc: None,
        }]);
        let TextureRef::Snapshot(id) = state.nodes[&b].layer.texture else {
            panic!("copy2_1x1 onto B: COPY2 leaves a frozen snapshot");
        };
        let tex = state.frozen_surface(id).expect("copy").to_texture();
        assert_eq!((tex.width, tex.height), size_of("copy2_1x1"));
        assert_eq!(tex.rgba, source_one);

        assert_eq!(get(&evidence, "copy2_reversed_degenerate.fault"), "null");
        assert_eq!(
            (
                get(&evidence, "copy2_reversed_degenerate.w")
                    .parse::<u32>()
                    .unwrap(),
                get(&evidence, "copy2_reversed_degenerate.h")
                    .parse::<u32>()
                    .unwrap(),
            ),
            (0xffff_fffe, 0xffff_fffe),
            "the engine keeps the wrapped size; the port clamps to the corner pixel"
        );
        let state = copy(&[(3, 3, 0, 0)], false);
        let TextureRef::Snapshot(id) = state.nodes[&LayerId::new(b":/W0/B".to_vec())].layer.texture
        else {
            panic!("reversed region: COPY2 leaves a frozen snapshot");
        };
        let tex = state.frozen_surface(id).expect("frozen copy").to_texture();
        assert_eq!((tex.width, tex.height), (1, 1));
        assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());
    }

    /// `ea_lifecycle_vectors.json` (real CG / CGACT handlers and the frame flush) and its
    /// game-build twin `ea_lifecycle_vectors_game.json` (handler `0x420900`, flush entry
    /// `0x426730`, release `0x43700c`, E/A fields +8 — every pair confirmed against the
    /// generated maps; `ea_lifecycle_vectors_game_diff.json`: all six cases identical): a repeated
    /// `CG[E=0]` in the same tick keeps the live E; a normal-image CGACT does not flush pending
    /// E/A; the frame flush applies the pending E/A of the whole tree in preorder and clears the
    /// flags; a group-ID CGACT flushes early; a FILE rebind keeps the pending values.
    #[test]
    fn ea_lifecycle_matches_0474_vectors() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        use yu_rt::event::{ArgValue, Domain, VmEvent};
        for evidence in [
            rows(include_str!(
                "../../../../reverse/evidence/ea_lifecycle_vectors.flat.tsv"
            )),
            rows(include_str!(
                "../../../../reverse/evidence/ea_lifecycle_vectors_game.flat.tsv"
            )),
        ] {
            let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
                name: name.into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "ID2" | "FILE")),
                        kind: 0,
                    })
                    .collect(),
            };
            let table = ParamTable::new(
                YscmTable::from_format(yu_format::yscm::CommandTable {
                    version: 474,
                    commands: vec![
                        command("CG", &["ID", "E", "A", "FILE", "X", "Y", "Z", "SX", "SY"]),
                        command("CGACT", &["ID", "ID2", "SET", "RECTPAINT3"]),
                    ],
                    messages: Vec::new(),
                    key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
                })
                .unwrap(),
            );
            let slot = |cmd: &str, n: &str| {
                table
                    .params(cmd)
                    .unwrap()
                    .iter()
                    .position(|p| p.name == n)
                    .unwrap() as u8
            };
            let cgact = |state: &mut GfxState, args: &[(&str, Value)]| {
                let args: Vec<ArgValue> = args
                    .iter()
                    .map(|(k, v)| ArgValue::new(slot("CGACT", k), v.clone()))
                    .collect();
                state.consume_events(&[VmEvent::DomainCall {
                    frame: 1,
                    domain: Domain::Graphics,
                    name: "CGACT".into(),
                    args,
                    script: None,
                    pc: None,
                }]);
            };
            let cg = |state: &mut GfxState, id: &[u8], params: &[(&str, EngineValue)]| {
                state.apply_cg_resolved(
                    id,
                    None,
                    &params
                        .iter()
                        .map(|(k, v)| (std::rc::Rc::from(*k), v.clone(), false))
                        .collect::<Vec<_>>(),
                );
            };
            let intv = |v: i64| EngineValue::Int(v);

            // same_tick_repeated_e
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 256, 0);
            for _ in 0..2 {
                cg(&mut state, b"A", &[("E", intv(0))]);
            }
            let layer = &state.nodes[&a].layer;
            assert_eq!(
                i64::from(layer.visible),
                int(get(&evidence, "same_tick_repeated_e.live_e"))
            );
            assert_eq!(
                i64::from(layer.pending_visible),
                int(get(&evidence, "same_tick_repeated_e.pending_e"))
            );
            assert_eq!(
                i64::from(layer.pending_visible_dirty),
                int(get(&evidence, "same_tick_repeated_e.flag"))
            );

            // normal_cgact_no_flush
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 256, 0);
            cg(&mut state, b"A", &[("E", intv(0)), ("A", intv(128))]);
            cgact(
                &mut state,
                &[
                    ("ID", Value::Str(b"A".to_vec())),
                    ("SET", Value::Int(1)),
                    ("RECTPAINT3", Value::Int(1)),
                ],
            );
            let base = "normal_cgact_no_flush";
            let layer = &state.nodes[&a].layer;
            assert_eq!(
                i64::from(layer.pending_visible),
                int(get(&evidence, &format!("{base}.pending_e")))
            );
            assert_eq!(
                i64::from(layer.pending_visible_dirty),
                int(get(&evidence, &format!("{base}.pending_e_flag")))
            );
            assert_eq!(
                i64::from(layer.pending_alpha),
                int(get(&evidence, &format!("{base}.pending_a")))
            );
            assert_eq!(
                i64::from(layer.pending_alpha_dirty),
                int(get(&evidence, &format!("{base}.pending_a_flag")))
            );
            assert_eq!(
                i64::from(layer.visible),
                int(get(&evidence, &format!("{base}.live_e")))
            );
            assert_eq!(
                i64::from(layer.alpha),
                int(get(&evidence, &format!("{base}.live_a")))
            );

            // frame_flush_preorder and group_cgact_early_flush: A/ with children B and C.
            let tree = |state: &mut GfxState| {
                cg(
                    state,
                    b"A/",
                    &[
                        ("X", intv(0)),
                        ("Y", intv(0)),
                        ("Z", intv(0)),
                        ("SX", intv(2)),
                        ("SY", intv(2)),
                    ],
                );
                for name in ["B", "C"] {
                    let path = format!("A/{name}");
                    cg(
                        state,
                        path.as_bytes(),
                        &[
                            ("FILE", EngineValue::Str(b"img".to_vec())),
                            ("Z", intv(1)),
                            ("X", intv(0)),
                            ("Y", intv(0)),
                        ],
                    );
                }
            };
            let pending = |state: &mut GfxState, name: &str, e: Option<i64>, a: i64| {
                let path = if name == "A" {
                    "A/".to_string()
                } else {
                    format!("A/{name}")
                };
                let mut params = Vec::new();
                if let Some(e) = e {
                    params.push(("E", intv(e)));
                }
                params.push(("A", intv(a)));
                cg(state, path.as_bytes(), &params);
            };
            for (key, early) in [
                ("frame_flush_preorder", false),
                ("group_cgact_early_flush", true),
            ] {
                let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
                tree(&mut state);
                // The early-flush case starts with C's live E at 0 (the harness writes the field).
                if early {
                    cg(&mut state, b"A/C", &[("E", intv(0))]);
                    state.flush_pending_ea();
                }
                pending(&mut state, "A", Some(0), 128);
                pending(&mut state, "B", Some(0), 64);
                pending(&mut state, "C", None, 32);
                if early {
                    cgact(
                        &mut state,
                        &[
                            ("ID", Value::Str(b"A/".to_vec())),
                            ("RECTPAINT3", Value::Int(1)),
                        ],
                    );
                } else {
                    state.on_event(&VmEvent::FrameEnd { frame: 1 });
                }
                let order: Vec<String> = get(&evidence, &format!("{key}.order"))
                    .trim()
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .split(',')
                    .map(|s| s.trim().trim_matches('"').to_string())
                    .collect();
                // The group-ID CGACT flushes the tree and then the group once more after its own operation.
                let expected_order: Vec<String> = if early {
                    vec!["A", "B", "C", "A"]
                } else {
                    vec!["A", "B", "C"]
                }
                .into_iter()
                .map(String::from)
                .collect();
                assert_eq!(order, expected_order, "{key}: preorder");
                for (i, name) in ["A", "B", "C"].iter().enumerate() {
                    let layer_path = if *name == "A" {
                        path::normalize(b"A/", None, true).path
                    } else {
                        path::normalize(format!("A/{name}").as_bytes(), None, false).path
                    };
                    let layer = &state.nodes[&layer_path].layer;
                    let base = format!("{key}.live.{i}");
                    assert_eq!(
                        i64::from(layer.visible),
                        int(get(&evidence, &format!("{base}.live_e"))),
                        "{key} {name} live E"
                    );
                    assert_eq!(
                        i64::from(layer.alpha),
                        int(get(&evidence, &format!("{base}.live_a"))),
                        "{key} {name} live A"
                    );
                    assert_eq!(
                        i64::from(layer.pending_visible_dirty),
                        int(get(&evidence, &format!("{base}.pending_e_flag"))),
                        "{key} {name} E flag"
                    );
                    assert_eq!(
                        i64::from(layer.pending_alpha_dirty),
                        int(get(&evidence, &format!("{base}.pending_a_flag"))),
                        "{key} {name} A flag"
                    );
                }
            }
            assert_eq!(
                get(&evidence, "frame_flush_preorder.pending_flags_cleared"),
                "true"
            );

            // file_rebind_keeps_pending
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 256, 0);
            cg(&mut state, b"A", &[("E", intv(0)), ("A", intv(128))]);
            cg(
                &mut state,
                b"A",
                &[("FILE", EngineValue::Str(b"x".to_vec()))],
            );
            let layer = &state.nodes[&a].layer;
            assert_eq!(
                i64::from(layer.pending_visible),
                int(get(&evidence, "file_rebind_keeps_pending.pending_e"))
            );
            assert_eq!(
                i64::from(layer.pending_alpha),
                int(get(&evidence, "file_rebind_keeps_pending.pending_a"))
            );
            assert!(layer.pending_visible_dirty && layer.pending_alpha_dirty);
            assert_eq!(
                nested_u8(get(&evidence, "file_rebind_keeps_pending.new_pixels")),
                vec![0x21; 16],
                "the loader stub returns 0x21 pixels"
            );
            assert_eq!(get(&evidence, "cgend_release_path.buffer_kept"), "true");
            assert_eq!(int(get(&evidence, "cgend_release_path.refcount")), 1);
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/ea_lifecycle_vectors_game_diff.flat.tsv"
        ));
        for case in [
            "same_tick_repeated_e",
            "normal_cgact_no_flush",
            "frame_flush_preorder",
            "group_cgact_early_flush",
            "file_rebind_keeps_pending",
            "cgend_release_path",
        ] {
            assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
        }
        assert_eq!(get(&diff, "identical_cases"), "6");
    }

    /// `ea_sequence_vectors.json` (real CG / CGACT / CGINFO handlers and the frame flush) and its
    /// game-build twin `ea_sequence_vectors_game.json` (CGINFO handler derived as the function
    /// after the mapped release function, CGEND as an instruction of the mapped sub-dispatcher,
    /// the CGINFO value-read site as an instruction of its mapped function;
    /// `ea_sequence_vectors_game_diff.json`: all nine scenarios identical): CGINFO reads the live
    /// E/A while a normal CGACT leaves the pending values alone; relative `A+=30` is based on the
    /// live alpha (two writes both give pending 230, CGINFO still 200, 230 after the flush); COPY
    /// keeps the target's pending E and takes the source's live alpha; `A`/`Z` writes on a missing
    /// layer create nothing and load nothing.
    /// `screen_copy_timing_vectors.json` (the real compositor and CGACT handler; the `--game`
    /// run is identical, 3/3 cases, 0 leaves): a layer-set CGACT (`ID=':/W0/'`) marks the set's
    /// canvas fully dirty, flushes the pending E/A of the root tree and composes the set
    /// synchronously (`0x421911` with `in_dl = 1`) before it resolves ID2 and runs COPY2; the
    /// frame-end compose (`0x408662`) passes `in_dl = 0` and leaves the root's flag7e at 1 where
    /// the CGACT compose leaves it at 0. The screen copy therefore holds the composition at the
    /// command after the flush: after `CG[ID=FG E=0]` the copy is the composition without FG
    /// (red, not the frame-end purple), and a RECTPAINT on FG is copied at once. The port
    /// flushes the pending E/A for a trailing-slash ID and snapshots the screen from the state
    /// at that point.
    #[test]
    fn screen_copy_reads_the_command_time_composition_after_the_flush() {
        use crate::test_evidence::{get, int, ints, rows};
        use yu_rt::event::{ArgValue, Domain, VmEvent};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/screen_copy_timing_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/screen_copy_timing_vectors_game.flat.tsv"
        ));
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/screen_copy_timing_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "identical_cases"), "3");
        assert_eq!(get(&diff, "differing_leaves"), "0");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        let normalized = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_map_normalized.flat.tsv"
        ));
        for (twin, key) in [
            ("classify", "code.pathnorm.generated"),
            ("lookup", "code.lookup.generated"),
            ("flush", "code.flush.generated"),
            ("compose", "paired.compose.game"),
            ("dirty", "code.dirty.generated"),
            ("cgact", "code.cgact.generated"),
        ] {
            assert_eq!(
                get(&diff, &format!("twins.{twin}")),
                get(&check, key),
                "{twin}"
            );
        }
        assert_eq!(get(&diff, "twins.copy2"), get(&normalized, "0x42bc48.game"));
        for case in ["hide_fg", "repaint_fg"] {
            let base = format!("{case}.");
            assert_eq!(
                get(&sdk, &format!("{base}key_steps")),
                r#"["classify","lookup","flush","compose(in_dl=1)","classify","lookup","copy2"]"#,
                "{case}"
            );
            assert_eq!(
                get(&sdk, &format!("{base}frame_end_steps")),
                r#"["compose(in_dl=0)"]"#
            );
            assert_eq!(int(get(&sdk, &format!("{base}root_flag7e_frame_end"))), 1);
            assert_eq!(int(get(&sdk, &format!("{base}root_flag7e_cgact"))), 0);
            assert_eq!(
                get(&sdk, &format!("{base}copy")),
                get(&sdk, &format!("{base}root_after_cgact")),
                "{case}: the copy is the composition made inside the CGACT"
            );
            assert_ne!(
                get(&sdk, &format!("{base}copy")),
                get(&sdk, &format!("{base}c1")),
                "{case}: the copy is not the frame-end buffer"
            );
            assert_eq!(
                get(&sdk, &format!("{base}copy")),
                get(&sdk, &format!("{base}copy2"))
            );
            assert_eq!(
                get(&sdk, &format!("{base}jobs_during_cgact.0.parent")),
                "\":/W0\""
            );
        }
        assert_eq!(ints(get(&sdk, "hide_fg.c1")), [128, 0, 128, 255]);
        assert_eq!(ints(get(&sdk, "hide_fg.copy")), [0, 0, 255, 255]);
        assert_eq!(int(get(&sdk, "hide_fg.fg_live_e")), 0);
        assert_eq!(ints(get(&sdk, "repaint_fg.copy")), [0, 128, 128, 255]);

        let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|n| yu_format::yscm::Arg {
                    name: (*n).into(),
                    flag: u8::from(matches!(*n, "ID" | "ID2")),
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![
                    command("CG", &["ID", "E", "A", "Z"]),
                    command("CGACT", &["ID", "ID2", "SET", "COPY2", "RECTPAINT"]),
                ],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let slot = |cmd: &str, n: &str| {
            table
                .params(cmd)
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        let cgact = |state: &mut GfxState, args: &[(&str, Value)]| {
            let args: Vec<ArgValue> = args
                .iter()
                .map(|(k, v)| ArgValue::new(slot("CGACT", k), v.clone()))
                .collect();
            state.consume_events(&[VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args,
                script: None,
                pc: None,
            }]);
        };
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let d = add(&mut state, "D", 256, -1);
        Arc::make_mut(&mut state.nodes.get_mut(&d).unwrap().layer).visible = false;
        let bg = add(&mut state, "BG", 256, 0);
        let fg = add(&mut state, "FG", 128, 1);
        state.apply_cg_resolved(
            b"FG",
            None,
            &[(std::rc::Rc::from("E"), EngineValue::Int(0), false)],
        );
        assert_eq!(i64::from(state.nodes[&fg].layer.pending_visible), 0);
        cgact(
            &mut state,
            &[
                ("ID", Value::Str(b":/W0/".to_vec())),
                ("ID2", Value::Str(b"D".to_vec())),
                ("COPY2", Value::Int(1)),
            ],
        );
        let layer = &state.nodes[&fg].layer;
        assert_eq!(
            i64::from(layer.visible),
            0,
            "the layer-set CGACT flushed pending E first"
        );
        assert_eq!(i64::from(layer.pending_visible_dirty), 0);
        let op = state.copy_log.last().expect("the copy op");
        assert!(
            matches!(op.source, CopySource::Screen(_)),
            "{:?}",
            op.source
        );
        assert_eq!(op.dest, d);
        let snapshot = state
            .screen_snapshots
            .get(&op.id)
            .expect("the screen snapshot taken at the command");
        let drawn: Vec<LayerId> = snapshot
            .replay_layers()
            .iter()
            .map(|l| l.id.clone())
            .collect();
        assert!(drawn.contains(&bg), "{drawn:?}");
        assert!(
            !drawn.contains(&fg),
            "the snapshot is composed after the flush: {drawn:?}"
        );
    }

    #[test]
    fn ea_sequence_matches_0474_vectors() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        for evidence in [
            rows(include_str!(
                "../../../../reverse/evidence/ea_sequence_vectors.flat.tsv"
            )),
            rows(include_str!(
                "../../../../reverse/evidence/ea_sequence_vectors_game.flat.tsv"
            )),
        ] {
            let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
                name: name.into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "ID2" | "FILE")),
                        kind: 0,
                    })
                    .collect(),
            };
            let table = ParamTable::new(
                YscmTable::from_format(yu_format::yscm::CommandTable {
                    version: 474,
                    commands: vec![
                        command("CG", &["ID", "E", "A", "FILE", "Z", "X", "Y"]),
                        command("CGACT", &["ID", "ID2", "SET", "RECTPAINT3", "COPY"]),
                        command("CGINFO", &["ID", "E", "A"]),
                    ],
                    messages: Vec::new(),
                    key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
                })
                .unwrap(),
            );
            let slot = |cmd: &str, n: &str| {
                table
                    .params(cmd)
                    .unwrap()
                    .iter()
                    .position(|p| p.name == n)
                    .unwrap() as u8
            };
            let cgact = |state: &mut GfxState, args: &[(&str, Value)]| {
                let args: Vec<ArgValue> = args
                    .iter()
                    .map(|(k, v)| ArgValue::new(slot("CGACT", k), v.clone()))
                    .collect();
                state.consume_events(&[VmEvent::DomainCall {
                    frame: 1,
                    domain: Domain::Graphics,
                    name: "CGACT".into(),
                    args,
                    script: None,
                    pc: None,
                }]);
            };
            let cg = |state: &mut GfxState, id: &[u8], params: &[(&str, EngineValue, bool)]| {
                state.apply_cg_resolved(
                    id,
                    None,
                    &params
                        .iter()
                        .map(|(k, v, o)| (std::rc::Rc::from(*k), v.clone(), *o))
                        .collect::<Vec<_>>(),
                );
            };
            let info = |state: &GfxState, id: &[u8], field: &str| -> i64 {
                match state
                    .query_info(
                        "CGINFO",
                        &[
                            ArgValue::new(slot("CGINFO", "ID"), Value::Str(id.to_vec())),
                            ArgValue::new(slot("CGINFO", field), Value::Int(1)),
                        ],
                    )
                    .unwrap()
                {
                    Value::Int(v) => v,
                    other => panic!("{other:?}"),
                }
            };
            let intv = |v: i64| EngineValue::Int(v);

            // cg_cginfo_cgact_flush
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 256, 0);
            cg(
                &mut state,
                b"A",
                &[("E", intv(0), false), ("A", intv(128), false)],
            );
            cgact(
                &mut state,
                &[
                    ("ID", Value::Str(b"A".to_vec())),
                    ("SET", Value::Int(0x8080)),
                    ("RECTPAINT3", Value::Int(1)),
                ],
            );
            let base = "cg_cginfo_cgact_flush";
            assert_eq!(
                info(&state, b"A", "E"),
                int(get(&evidence, &format!("{base}.before_flush.live_e")))
            );
            assert_eq!(
                info(&state, b"A", "A"),
                int(get(&evidence, &format!("{base}.before_flush.live_a")))
            );
            {
                let layer = &state.nodes[&a].layer;
                assert_eq!(
                    i64::from(layer.pending_visible),
                    int(get(&evidence, &format!("{base}.pending.pending_e")))
                );
                assert_eq!(
                    i64::from(layer.pending_visible_dirty),
                    int(get(&evidence, &format!("{base}.pending.pending_e_flag")))
                );
                assert_eq!(
                    i64::from(layer.pending_alpha),
                    int(get(&evidence, &format!("{base}.pending.pending_a")))
                );
                assert_eq!(
                    i64::from(layer.pending_alpha_dirty),
                    int(get(&evidence, &format!("{base}.pending.pending_a_flag")))
                );
            }
            state.on_event(&VmEvent::FrameEnd { frame: 1 });
            assert_eq!(
                info(&state, b"A", "E"),
                int(get(&evidence, &format!("{base}.after_flush.live_e")))
            );
            assert_eq!(
                info(&state, b"A", "A"),
                int(get(&evidence, &format!("{base}.after_flush.live_a")))
            );
            assert_eq!(
                get(&evidence, &format!("{base}.flush_order")).trim(),
                "[\"A\"]"
            );

            // relative_alpha_uses_live
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 200, 0);
            for _ in 0..2 {
                cg(&mut state, b"A", &[("A", intv(30), true)]);
            }
            let base = "relative_alpha_uses_live";
            let layer = &state.nodes[&a].layer;
            assert_eq!(
                i64::from(layer.pending_alpha),
                int(get(
                    &evidence,
                    &format!("{base}.after_two_writes.pending_a")
                ))
            );
            assert_eq!(
                i64::from(layer.pending_alpha_dirty),
                int(get(
                    &evidence,
                    &format!("{base}.after_two_writes.pending_a_flag")
                ))
            );
            assert_eq!(
                i64::from(layer.alpha),
                int(get(&evidence, &format!("{base}.after_two_writes.live_a")))
            );
            assert_eq!(
                info(&state, b"A", "A"),
                int(get(&evidence, &format!("{base}.cginfo_before_flush")))
            );
            state.on_event(&VmEvent::FrameEnd { frame: 1 });
            assert_eq!(
                info(&state, b"A", "A"),
                int(get(&evidence, &format!("{base}.after_flush.live_a")))
            );
            assert_eq!(
                int(get(&evidence, &format!("{base}.after_flush.live_a"))),
                230
            );

            // cg_alpha_operator_matrix
            for i in 0.. {
                let base = format!("cg_alpha_operator_matrix.operators.{i}");
                if !evidence
                    .iter()
                    .any(|(path, _)| path == &format!("{base}.operator"))
                {
                    break;
                }
                let op = int(get(&evidence, &format!("{base}.operator"))) as u8;
                let expected = int(get(&evidence, &format!("{base}.pending_a")));
                let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
                let a = add(&mut state, "A", 200, 0);
                let mut arg =
                    ArgValue::new(slot("CG", "A"), Value::Int(if op == 2 { -30 } else { 30 }));
                arg.offset = matches!(op, 1 | 2);
                arg.compound = op;
                state.apply_cg_parts(b"A", None, &[arg], 1, None, None);
                assert_eq!(i64::from(state.nodes[&a].layer.pending_alpha), expected);
                assert_eq!(state.nodes[&a].layer.alpha, 200, "operator {op}");
            }
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 200, 0);
            let mut arg = ArgValue::new(slot("CG", "A"), Value::Int(0));
            arg.compound = 4;
            state.apply_cg_parts(b"A", None, &[arg], 1, None, None);
            assert_eq!(i64::from(state.nodes[&a].layer.pending_alpha), 200);

            // copy_keeps_target_pending_e
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            add(&mut state, "A", 200, 0);
            let b = add(&mut state, "B", 256, 1);
            cg(&mut state, b"B", &[("E", intv(0), false)]);
            cgact(
                &mut state,
                &[
                    ("ID", Value::Str(b"A".to_vec())),
                    ("ID2", Value::Str(b"B".to_vec())),
                    ("COPY", Value::Int(1)),
                ],
            );
            let base = "copy_keeps_target_pending_e";
            let layer = &state.nodes[&b].layer;
            assert_eq!(
                i64::from(layer.pending_visible),
                int(get(&evidence, &format!("{base}.B.pending_e")))
            );
            assert_eq!(
                i64::from(layer.pending_visible_dirty),
                int(get(&evidence, &format!("{base}.B.pending_e_flag")))
            );
            assert_eq!(
                info(&state, b"B", "E"),
                nested_u8(get(&evidence, &format!("{base}.info_B")))[0] as i64
            );
            assert_eq!(
                info(&state, b"B", "A"),
                nested_u8(get(&evidence, &format!("{base}.info_B")))[1] as i64
            );
            assert_eq!(
                nested_u8(get(&evidence, &format!("{base}.B_pixels"))),
                nested_u8(get(&evidence, &format!("{base}.A_pixels"))),
                "the pixels come from the source"
            );
            assert_eq!(
                nested_u8(get(&evidence, &format!("{base}.A_pixels"))),
                [[1u8, 2, 3, 4]; 4].concat()
            );

            // cg_missing_layer_no_creation
            for i in 0.. {
                let base = format!("cg_missing_layer_no_creation.cases.{i}");
                if !evidence.iter().any(|(p, _)| p == &format!("{base}.return")) {
                    break;
                }
                assert_eq!(int(get(&evidence, &format!("{base}.return"))), 0);
                assert_eq!(
                    int(get(&evidence, &format!("{base}.loads"))),
                    0,
                    "no loader call"
                );
                let args = nested_u8(get(&evidence, &format!("{base}.args")));
                let mut params: Vec<(&str, EngineValue, bool)> = Vec::new();
                for &kw in &args[1..] {
                    // kw 2 = A, kw 5 = Z
                    params.push((if kw == 2 { "A" } else { "Z" }, intv(0), false));
                }
                let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
                let before = state.nodes.len();
                cg(&mut state, b"X", &params);
                assert_eq!(
                    state.nodes.len(),
                    before,
                    "{base}: A and Z do not create a node"
                );
                assert!(
                    state.preload_pending.is_empty(),
                    "{base}: nothing is loaded"
                );
            }
            assert_eq!(int(get(&evidence, "cgend_id_release_path.return")), 0);
            assert_eq!(
                int(get(&evidence, "cgend_id_release_path.refcount_after")),
                0
            );
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/ea_sequence_vectors_game_diff.flat.tsv"
        ));
        for case in [
            "cg_cginfo_cgact_flush",
            "relative_alpha_uses_live",
            "group_cgact_flushes_before_operation",
            "copy_keeps_target_pending_e",
            "file_rebind_keeps_pending",
            "resize_keeps_pending",
            "cg_alpha_operator_matrix",
            "cgend_id_release_path",
            "cg_missing_layer_no_creation",
        ] {
            assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
        }
        assert_eq!(get(&diff, "identical_cases"), "9");
        // The handler twins the suite ran on are the generator-derived ones of the address check.
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        for (twins, derived) in [
            ("twins.cginfo", "derived.cginfo_handler.game"),
            ("twins.cgend", "derived.cgend_handler.game"),
            ("twins.info_read", "derived.cginfo_value_read.game"),
        ] {
            assert_eq!(get(&diff, twins), get(&check, derived), "{twins}");
        }
    }

    /// `cgact_command_vectors.json` (real CGACT handler): coordinates without an operation
    /// only look the layer up; with an operation they stay raw (a reversed region then writes
    /// nothing and leaves the transparency flag alone); only the highest-priority operation
    /// runs — `SIZE` beats `MEIDO` and `RECTPAINT3`, `MEIDO` beats `RECTPAINT3` — and a reversed
    /// `RECTPAINT3` writes nothing but sets the flag.
    #[test]
    fn cgact_command_vectors_match_0474_handler() {
        use crate::test_evidence::{get, int, ints, nested_u8, rows};
        use yu_rt::event::{ArgValue, Domain, VmEvent};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/cgact_command_vectors.flat.tsv"
        ));
        let params = [
            "ID",
            "ID2",
            "SET",
            "X",
            "Y",
            "X2",
            "Y2",
            "SX",
            "SY",
            "SIZE",
            "MEIDO",
            "RECTPAINT3",
            "MERGE2",
            "COPY2",
        ];
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![yu_format::yscm::Command {
                    name: "CGACT".into(),
                    argc: params.len() as u8,
                    args: params
                        .iter()
                        .map(|n| yu_format::yscm::Arg {
                            name: (*n).into(),
                            flag: u8::from(matches!(*n, "ID" | "ID2")),
                            kind: 0,
                        })
                        .collect(),
                }],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let slot = |n: &str| {
            table
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        let act = |state: &mut GfxState, args: &[(&str, Value)]| {
            let args: Vec<ArgValue> = args
                .iter()
                .map(|(k, v)| ArgValue::new(slot(k), v.clone()))
                .collect();
            state.consume_events(&[VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args,
                script: None,
                pc: None,
            }]);
        };
        let fill = nested_u8(get(&evidence, "rectpaint3_reversed_region.pixels"))[..4]
            .try_into()
            .unwrap();
        let fresh = || {
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 256, 0);
            let b = add(&mut state, "B", 256, 1);
            for id in [&a, &b] {
                let l = Arc::make_mut(&mut state.nodes.get_mut(id).expect("layer").layer);
                l.fill = Some(fill);
                l.kind = LayerKind::Image {
                    size: Some(SizeU32 {
                        width: 2,
                        height: 2,
                    }),
                };
            }
            (state, a, b)
        };
        let lookups = |path: &str| -> Vec<String> {
            get(&evidence, path)
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|s| s.trim().trim_matches('"').to_string())
                .collect()
        };
        let raw = [-5i64, 99, -7, 88];

        // clamp_without_operation: ID(A) X Y X2 Y2 — only a lookup, nothing else.
        let (mut state, _, _) = fresh();
        act(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("X", Value::Int(raw[0])),
                ("Y", Value::Int(raw[1])),
                ("X2", Value::Int(raw[2])),
                ("Y2", Value::Int(raw[3])),
            ],
        );
        assert_eq!(lookups("clamp_without_operation.lookups"), vec!["A"]);
        assert!(state.image_log.is_empty());
        assert!(
            state
                .diagnostics()
                .iter()
                .all(|d| d.severity != "Unimplemented"),
            "a no-op, not an unsupported command: {:?}",
            state.diagnostics()
        );

        // raw_reversed_region_with_operation: the coordinates stay raw and MERGE2 writes nothing.
        let (mut state, a, b) = fresh();
        act(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("ID2", Value::Str(b"B".to_vec())),
                ("X", Value::Int(raw[0])),
                ("Y", Value::Int(raw[1])),
                ("X2", Value::Int(raw[2])),
                ("Y2", Value::Int(raw[3])),
                ("MERGE2", Value::Int(1)),
            ],
        );
        let snapshots: Vec<Vec<i64>> = get(
            &evidence,
            "raw_reversed_region_with_operation.coordinate_snapshots",
        )
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split("],[")
        .map(|group| {
            group
                .split(',')
                .map(|v| v.parse().expect("coordinate"))
                .collect()
        })
        .collect();
        assert_eq!(
            snapshots.last().unwrap(),
            &raw.to_vec(),
            "the coordinates stay raw"
        );
        assert_eq!(
            int(get(&evidence, "raw_reversed_region_with_operation.flag7e")),
            0
        );
        assert!(!state.nodes[&a].layer.alpha_aware, "the flag stays clear");
        let _ = b;

        // size_is_terminal: SET + SIZE SX=4 SY=4 + MEIDO + RECTPAINT3 run SIZE only.
        let (mut state, a, _) = fresh();
        act(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("SET", Value::Int(0x00808080)),
                ("SIZE", Value::Int(1)),
                ("SX", Value::Int(4)),
                ("SY", Value::Int(4)),
                ("MEIDO", Value::Int(1)),
                ("RECTPAINT3", Value::Int(1)),
            ],
        );
        assert_eq!(lookups("size_is_terminal.lookups"), vec!["A"]);
        // The SIZE runs on the layer surface in place; nothing else leaves a trace.
        assert!(
            state.image_log.is_empty(),
            "no deferred operation: {:?}",
            state
                .image_log
                .iter()
                .map(|op| op.action.name())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            state.nodes[&a].layer.image_size(),
            Some(SizeU32 {
                width: 4,
                height: 4
            }),
            "SIZE SX=4 SY=4"
        );
        assert!(
            !state.nodes[&a].layer.alpha_aware,
            "RECTPAINT3 never ran, so no flag"
        );

        // meido_is_terminal_over_rectpaint: SET + MEIDO + RECTPAINT3 run MEIDO only.
        let (mut state, a, _) = fresh();
        act(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("SET", Value::Int(0x00808080)),
                ("MEIDO", Value::Int(1)),
                ("RECTPAINT3", Value::Int(1)),
            ],
        );
        let ops: Vec<&str> = state.image_log.iter().map(|op| op.action.name()).collect();
        assert_eq!(ops, vec!["meido"], "only the MEIDO dispatcher");
        assert_eq!(
            state.nodes[&a].layer.image_size(),
            Some(SizeU32 {
                width: 2,
                height: 2
            })
        );
        assert!(
            !state.nodes[&a].layer.alpha_aware,
            "RECTPAINT3 never ran, so no flag"
        );

        // rectpaint3_reversed_region: pixels unchanged, flag set.
        let (mut state, a, _) = fresh();
        act(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("SET", Value::Int(0x00010203)),
                ("X", Value::Int(1)),
                ("Y", Value::Int(1)),
                ("X2", Value::Int(0)),
                ("Y2", Value::Int(0)),
                ("RECTPAINT3", Value::Int(1)),
            ],
        );
        assert_eq!(int(get(&evidence, "rectpaint3_reversed_region.flag7e")), 1);
        assert!(
            state.nodes[&a].layer.alpha_aware,
            "the flag follows the command"
        );
        assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());

        for case in ["size_flag_copy_set", "size_flag_copy_clear"] {
            let source_flag = int(get(&evidence, &format!("{case}.source_flag7e"))) != 0;
            let target_flag = int(get(&evidence, &format!("{case}.target_flag7e"))) != 0;
            assert_eq!(target_flag, source_flag, "{case}");
            assert_eq!(
                ints(get(&evidence, &format!("{case}.size"))),
                vec![4, 4],
                "{case}"
            );
            let (mut state, a, b) = fresh();
            Arc::make_mut(&mut state.nodes.get_mut(&a).expect("source").layer).alpha_aware =
                source_flag;
            Arc::make_mut(&mut state.nodes.get_mut(&b).expect("target").layer).alpha_aware =
                !source_flag;
            act(
                &mut state,
                &[
                    ("ID", Value::Str(b"A".to_vec())),
                    ("ID2", Value::Str(b"B".to_vec())),
                    ("SX", Value::Int(4)),
                    ("SY", Value::Int(4)),
                    ("SIZE", Value::Int(1)),
                ],
            );
            assert_eq!(
                state.nodes[&b].layer.alpha_aware, target_flag,
                "{case}: SIZE copies the source transparency flag to the target"
            );
            assert_eq!(
                state.nodes[&b].layer.image_size(),
                Some(SizeU32 {
                    width: 4,
                    height: 4
                }),
                "{case}"
            );
        }
    }

    /// `cgact_command_vectors_game.json` against the SDK run: coordinate clamping with and
    /// without an operation, COPY2 ID→ID2, SIZE / MEIDO as terminal operations, RECTPAINT3's
    /// reversed region and SIZE's transparency-flag transfer are identical on the game build
    /// (CGACT entry `0x426fd4 -> 0x426a20`, the coordinate probes and operation entry points
    /// paired through the maps; both harnesses run with the worker gate off, so SIZE keeps its
    /// allocation prefill).
    #[test]
    fn cgact_command_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/cgact_command_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/cgact_command_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/cgact_command_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "8");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        for (twin, name) in [("cgact", "cgact"), ("lookup", "lookup")] {
            let game = get(&check, &format!("code.{name}.generated"));
            let harness = get(&check, &format!("code.{name}.harness"));
            assert_eq!(get(&diff, &format!("twins.{twin}")), game, "{twin}");
            assert_eq!(
                game, harness,
                "{name}: the game harness constant is the mapped twin"
            );
        }
    }

    /// `render_frame_timing_vectors.json` `group_sxsy_early_commit_and_compose` (real `CG` on a
    /// group ID): `CG[ID='G/' SX=3]` flushes the pending E/A of the whole tree before the group
    /// is recomposed — the child's pending A=128 is live right after the command — and resizes
    /// the group to 3×2. The port's group `SX/SY` path calls the same flush
    /// (`flush_pending_ea`); the composed group pixel `(50,50,50,128)` is covered by the
    /// compositor vectors. The same file's `frame_skip_0x5b3600` is covered by the engine's
    /// `frame_skip_tests`: compose and present are skipped while the VM and flush continue.
    #[test]
    fn group_sxsy_commits_pending_ea_before_compose() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/render_frame_timing_vectors.flat.tsv"
        ));
        let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|n| yu_format::yscm::Arg {
                    name: (*n).into(),
                    flag: u8::from(*n == "ID"),
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![command("CG", &["ID", "E", "A", "X", "Y", "Z", "SX", "SY"])],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let cg = |state: &mut GfxState, id: &[u8], params: &[(&str, i64)]| {
            state.apply_cg_resolved(
                id,
                None,
                &params
                    .iter()
                    .map(|(k, v)| (std::rc::Rc::from(*k), EngineValue::Int(*v), false))
                    .collect::<Vec<_>>(),
            );
        };
        cg(&mut state, b"G/", &[("SX", 2), ("SY", 2), ("Z", 20)]);
        state.apply_cg_resolved(
            b"G/C",
            None,
            &[
                (
                    std::rc::Rc::from("FILE"),
                    EngineValue::Str(b"img".to_vec()),
                    false,
                ),
                (std::rc::Rc::from("SX"), EngineValue::Int(2), false),
                (std::rc::Rc::from("SY"), EngineValue::Int(2), false),
                (std::rc::Rc::from("Z"), EngineValue::Int(5), false),
            ],
        );
        let child = path::normalize(b"G/C", None, false).path;
        {
            let l = Arc::make_mut(&mut state.nodes.get_mut(&child).expect("child").layer);
            l.fill = Some([100, 100, 100, 255]);
            l.kind = LayerKind::Image {
                size: Some(SizeU32 {
                    width: 2,
                    height: 2,
                }),
            };
            l.alpha_aware = false;
            l.set_pending_alpha(128, false);
        }
        cg(&mut state, b"G/", &[("SX", 3)]);
        assert_eq!(
            i64::from(state.nodes[&child].layer.alpha),
            int(get(
                &evidence,
                "group_sxsy_early_commit_and_compose.child_live_alpha_after_cg"
            )),
            "the child's pending alpha is live right after the command"
        );
        assert!(!state.nodes[&child].layer.pending_alpha_dirty);
        let events = get(
            &evidence,
            "group_sxsy_early_commit_and_compose.events_during_cg_group_sx",
        );
        let flush = events.find("ea_flush_0x426c74").expect("flush event");
        let compose = events.find("compose_0x421911").expect("compose event");
        assert!(flush < compose, "the flush precedes the compose");
        let size = nested_u8(get(
            &evidence,
            "group_sxsy_early_commit_and_compose.group_size",
        ));
        assert_eq!(size, [3, 2]);
        assert_eq!(
            nested_u8(get(
                &evidence,
                "group_sxsy_early_commit_and_compose.group_pixel0"
            )),
            [50, 50, 50, 128],
            "the child at alpha 128 over the cleared group canvas"
        );
        assert_eq!(int(get(&evidence, "normal_frame.a_live_alpha")), 128);
        assert_eq!(int(get(&evidence, "frame_skip_0x5b3600.a_live_alpha")), 64);
        assert_eq!(int(get(&evidence, "frame_skip_0x5b3600.next_skip_flag")), 0);
    }

    /// `render_frame_timing_vectors_game.json` against the SDK run: every leaf identical (the
    /// frame loop on the game build — stage order, the rerun flag, E/A flush before compose, the
    /// blit pixel, the dirty-clear walk, the frame-skip case and the group `SX` early compose).
    #[test]
    fn frame_timing_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/render_frame_timing_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/render_frame_timing_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/render_frame_timing_vectors_game_diff.flat.tsv"
        ));
        for case in [
            "normal_frame",
            "rerun_flag_0x7e06c0",
            "frame_skip_0x5b3600",
            "group_sxsy_early_commit_and_compose",
        ] {
            assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
        }
        assert_eq!(get(&diff, "identical_cases"), "4");
    }

    /// `render_residual_vectors_game.json` against the SDK run: the CGINFO COLOR cases are
    /// identical; the SAVE thumbnail differs only in the zlib-compressed size of the 112x84
    /// thumbnail (the 2014 image header copied into the slot carries the +8 field layout, so the
    /// compressed stream is one byte longer; the uncompressed layout `0x608 + w*h*4` and the
    /// pixels are the same). The diff report lists exactly those leaves.
    #[test]
    fn residual_vectors_on_the_game_build_differ_only_in_thumbnail_compression() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/render_residual_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/render_residual_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        let mut differing = Vec::new();
        for (path, value) in &sdk {
            let got = get(&game, path);
            if got != value {
                assert!(
                    path.starts_with("r6_save_thumbnail.euphoria_112x84.")
                        && (path.ends_with("compressed_len") || path.ends_with("total_slot_bytes")),
                    "{path}: {value} -> {got}"
                );
                differing.push(path.clone());
            }
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/render_residual_vectors_game_diff.flat.tsv"
        ));
        let mut listed = Vec::new();
        for (path, value) in &diff {
            if path.starts_with("leaves.") && path.ends_with(".path") {
                listed.push(value.trim_matches('"').to_string());
            }
        }
        listed.sort();
        differing.sort();
        assert_eq!(listed, differing);
        assert_eq!(differing.len(), 2);
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&diff, "twins.save_serializer"),
            get(&check, "paired.save_serializer.game")
        );
        assert_eq!(
            get(&diff, "twins.cginfo"),
            get(&check, "derived.cginfo_handler.game")
        );
    }

    /// `render_residual_vectors.json` `r6_cginfo_color` (real `CGINFO[COLOR]`): the packed
    /// `B | G<<8 | R<<16` of the layer pixel at (SET, SET2), transparent pixels included, and
    /// −1 outside the layer (negative, `x == w`, `y == h`) or when the layer sits elsewhere.
    #[test]
    fn cginfo_color_reads_packed_pixels_and_rejects_outside() {
        use crate::test_evidence::{get, int, rows};
        struct R6Sampler;
        impl TextureSampler for R6Sampler {
            fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
                Some(SizeU32 {
                    width: 2,
                    height: 2,
                })
            }
            fn sample(&mut self, _: &TextureRef, x: i64, y: i64) -> Option<[u8; 4]> {
                // BGRA (0x11,0x22,0x33,0), (0x44,0x55,0x66,0x80), (0x80,0x80,0x80,0),
                // (0xaa,0xbb,0xcc,0) as the port's RGBA.
                Some(match (x, y) {
                    (0, 0) => [0x33, 0x22, 0x11, 0x00],
                    (1, 0) => [0x66, 0x55, 0x44, 0x80],
                    (0, 1) => [0x80, 0x80, 0x80, 0x00],
                    (1, 1) => [0xcc, 0xbb, 0xaa, 0x00],
                    _ => [0, 0, 0, 0],
                })
            }
        }
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/render_residual_vectors.flat.tsv"
        ));
        let params = ["ID", "COLOR", "SET", "SET2"];
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![yu_format::yscm::Command {
                    name: "CGINFO".into(),
                    argc: params.len() as u8,
                    args: params
                        .iter()
                        .map(|n| yu_format::yscm::Arg {
                            name: (*n).into(),
                            flag: u8::from(*n == "ID"),
                            kind: 0,
                        })
                        .collect(),
                }],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let id = add(&mut state, "L", 256, 0);
        let l = Arc::make_mut(&mut state.nodes.get_mut(&id).expect("layer").layer);
        l.kind = LayerKind::Image {
            size: Some(SizeU32 {
                width: 2,
                height: 2,
            }),
        };
        l.transform.x = 0.0;
        l.transform.y = 0.0;
        let slot = |n: &str| {
            state
                .params
                .params("CGINFO")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        let q = |state: &GfxState, x: i64, y: i64| {
            state
                .query_info_with(
                    "CGINFO",
                    &[
                        yu_rt::event::ArgValue {
                            slot: slot("ID"),
                            value: Value::Str(b"L".to_vec()),
                            offset: false,
                            compound: 0,
                            reference: None,
                        },
                        yu_rt::event::ArgValue {
                            slot: slot("COLOR"),
                            value: Value::Int(1),
                            offset: false,
                            compound: 0,
                            reference: None,
                        },
                        yu_rt::event::ArgValue {
                            slot: slot("SET"),
                            value: Value::Int(x),
                            offset: false,
                            compound: 0,
                            reference: None,
                        },
                        yu_rt::event::ArgValue {
                            slot: slot("SET2"),
                            value: Value::Int(y),
                            offset: false,
                            compound: 0,
                            reference: None,
                        },
                    ],
                    Some(&mut R6Sampler),
                )
                .unwrap()
        };
        let base = "r6_cginfo_color";
        let query = |name: &str| -> (i64, i64) {
            let (x, y) = get(&evidence, &format!("{base}.{name}.query"))
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split_once(',')
                .expect("pair");
            (x.trim().parse().unwrap(), y.trim().parse().unwrap())
        };
        let _ = int(get(&evidence, &format!("{base}.in_0_0.value")));
        for name in [
            "in_0_0",
            "in_1_0",
            "in_0_1_transparent_grey",
            "in_1_1",
            "oob_neg_x",
            "oob_neg_y",
            "oob_x_eq_w",
            "oob_y_eq_h",
        ] {
            let (x, y) = query(name);
            let expected = int(get(&evidence, &format!("{base}.{name}.value")));
            match q(&state, x, y) {
                Value::Int(v) => assert_eq!(v, expected, "{name} at ({x},{y})"),
                other => panic!("{name}: {other:?}"),
            }
        }
        assert_eq!(
            int(get(&evidence, &format!("{base}.world_offset_10_20.value"))),
            -1
        );
        assert_eq!(
            get(
                &evidence,
                "r6_save_thumbnail.tiny_2x2.pixels_byte_identical"
            ),
            "true"
        );
        assert_eq!(
            get(
                &evidence,
                "r6_save_thumbnail.euphoria_112x84.pixels_byte_identical"
            ),
            "true"
        );
    }

    /// `render_dirty_vectors.json` (real dirty propagation `0x408320` / `0x426b68`) and its
    /// game-build twin `render_dirty_vectors_game.json` (`0x408670` / `0x426628`, every
    /// displacement from the generated maps; `render_dirty_vectors_game_diff.json`: all eight
    /// cases identical): a touched layer marks its parent with the child's inclusive rect
    /// `[x, y, x+w-1, y+h-1]` (not clipped, a negative origin kept) unless the child starts
    /// outside the parent, in which case the parent is skipped; the union of two children is
    /// their bounding box; an ancestor above the parent takes the parent's whole bounds when
    /// the parent starts inside it, and is skipped otherwise; `touch` marks the node's subtree
    /// flag, not the node's own. The port recomposes every frame instead of tracking dirty
    /// rects, so this pins the rule as a reference only.
    #[test]
    fn dirty_rect_propagation_reference_matches_0474_and_the_game_build() {
        use crate::test_evidence::{get, ints, rows};
        for evidence in [
            rows(include_str!(
                "../../../../reverse/evidence/render_dirty_vectors.flat.tsv"
            )),
            rows(include_str!(
                "../../../../reverse/evidence/render_dirty_vectors_game.flat.tsv"
            )),
        ] {
            #[derive(Clone, Copy, Debug, PartialEq)]
            struct Rect {
                x: i32,
                y: i32,
                x2: i32,
                y2: i32,
            }
            impl Rect {
                fn union(self, o: Self) -> Self {
                    Self {
                        x: self.x.min(o.x),
                        y: self.y.min(o.y),
                        x2: self.x2.max(o.x2),
                        y2: self.y2.max(o.y2),
                    }
                }
            }
            /// `0x408320`: the parent's dirty rect from a child at `(cx, cy)` sized `(cw, ch)`.
            fn propagate(
                parent: Rect,
                existing: Option<Rect>,
                cx: i32,
                cy: i32,
                cw: i32,
                ch: i32,
            ) -> Option<Rect> {
                let inside_x = parent.x2 - parent.x + 1;
                let inside_y = parent.y2 - parent.y + 1;
                if cx >= inside_x || cy >= inside_y {
                    return existing;
                }
                let child = Rect {
                    x: cx,
                    y: cy,
                    x2: cx + cw - 1,
                    y2: cy + ch - 1,
                };
                Some(existing.map_or(child, |e| e.union(child)))
            }
            let recorded = |path: &str| -> Rect {
                let v = ints(get(&evidence, path));
                Rect {
                    x: v[0] as i32,
                    y: v[1] as i32,
                    x2: v[2] as i32,
                    y2: v[3] as i32,
                }
            };
            let valid = |path: &str| ints(get(&evidence, path))[0] == 1;
            let bounds = Rect {
                x: 0,
                y: 0,
                x2: 7,
                y2: 7,
            };
            for (case, cx, cy) in [
                ("child_inside", 2, 3),
                ("overhang_not_clipped", 6, 6),
                ("outside_start_skipped", 8, 0),
                ("negative_origin_kept", -2, 1),
            ] {
                let got = propagate(bounds, None, cx, cy, 4, 4);
                assert_eq!(got.is_some(), valid(&format!("{case}.valid")), "{case}");
                if let Some(got) = got {
                    assert_eq!(got, recorded(&format!("{case}.rect")), "{case}");
                    assert_eq!(
                        ints(get(&evidence, &format!("{case}.count"))),
                        [1],
                        "{case}"
                    );
                } else {
                    assert_eq!(
                        ints(get(&evidence, &format!("{case}.count"))),
                        [0],
                        "{case}: skipped"
                    );
                }
            }
            let union = propagate(bounds, propagate(bounds, None, 2, 3, 4, 4), 1, 5, 2, 2).unwrap();
            assert_eq!(union, recorded("two_children_union.rect"));
            // Ancestors above the parent take the parent's own bounds.
            let parent_at = |px: i32, py: i32| Rect {
                x: px,
                y: py,
                x2: px + 15,
                y2: py + 15,
            };
            let grandparent = Rect {
                x: 0,
                y: 0,
                x2: 31,
                y2: 31,
            };
            for (case, px, py, cx, cy) in [
                ("ancestor_uses_own_bounds", 2, 3, 1, 1),
                ("ancestor_outside_skipped", 100, 50, 2, 3),
            ] {
                let parent = parent_at(px, py);
                let child = propagate(parent, None, cx, cy, 4, 4).unwrap();
                assert_eq!(
                    child,
                    recorded(&format!("{case}.parent.rect")),
                    "{case} parent"
                );
                let grand = propagate(grandparent, None, px, py, 16, 16);
                assert_eq!(
                    grand.is_some(),
                    valid(&format!("{case}.grandparent.valid")),
                    "{case}"
                );
                if let Some(grand) = grand {
                    assert_eq!(
                        grand,
                        recorded(&format!("{case}.grandparent.rect")),
                        "{case} grandparent"
                    );
                }
            }
            assert_eq!(
                ints(get(
                    &evidence,
                    "touch_marks_node_and_ancestors.parent.subtree"
                )),
                [1]
            );
            assert_eq!(
                ints(get(
                    &evidence,
                    "touch_marks_node_and_ancestors.child.subtree"
                )),
                [0]
            );
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/render_dirty_vectors_game_diff.flat.tsv"
        ));
        for case in [
            "child_inside",
            "overhang_not_clipped",
            "outside_start_skipped",
            "negative_origin_kept",
            "two_children_union",
            "ancestor_uses_own_bounds",
            "ancestor_outside_skipped",
            "touch_marks_node_and_ancestors",
        ] {
            assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
        }
        assert_eq!(get(&diff, "identical_cases"), "8");
    }

    /// `reverse/evidence/p1_word_font_math_win_vectors.json` (real `FONTINFO` `0x43d104` and
    /// `WINDOWINFO` `0x450130`): the current text style reads back SX 24 / SY 26 / COLOR
    /// 0xABCDEF / COLOR2 0x123456 / ANTIALIASING 1; the main window exists, is visible and
    /// active at the 1024x768 viewport, not fullscreen with the global FULLSCREEN2 flag on (the
    /// harness writes it), and a window that was never created does not exist.
    #[test]
    fn fontinfo_and_windowinfo_match_0474_vectors() {
        use crate::test_evidence::{get, int, rows};
        use yu_rt::event::ArgValue;
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p1_word_font_math_win_vectors.flat.tsv"
        ));
        let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|n| yu_format::yscm::Arg {
                    name: (*n).into(),
                    flag: 0,
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![
                    command(
                        "FONTINFO",
                        &["NO", "ANTIALIASING", "COLOR", "COLOR2", "SX", "SY", "LET"],
                    ),
                    command(
                        "WINDOWINFO",
                        &[
                            "NO",
                            "EXIST",
                            "E",
                            "ACTIVE",
                            "SX",
                            "SY",
                            "FULLSCREEN",
                            "FULLSCREEN2",
                            "LET",
                        ],
                    ),
                ],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(1024, 768)));
        let slot = |cmd: &str, n: &str| {
            table
                .params(cmd)
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        state.style.size_x = 24;
        state.style.size_y = 26;
        state.style.color = 0xab_cdef;
        state.style.color2 = Some(0x12_3456);
        state.style.antialias = true;
        // The harness writes the global FULLSCREEN = 0 / FULLSCREEN2 = 1 flags; the port keeps
        // them per window.
        state
            .windows
            .entry(0)
            .or_insert_with(|| WindowState::new(0, None))
            .fullscreen_button = 1;
        for (field, flag) in [
            ("ANTIALIASING", "ANTIALIASING"),
            ("COLOR", "COLOR"),
            ("COLOR2", "COLOR2"),
            ("SX", "SX"),
            ("SY", "SY"),
        ] {
            let base = format!("p1_3_fontinfo.{field}");
            let value = match state
                .query_info(
                    "FONTINFO",
                    &[ArgValue::new(slot("FONTINFO", flag), Value::Int(1))],
                )
                .unwrap()
            {
                Value::Int(v) => v,
                other => panic!("{field}: {other:?}"),
            };
            assert_eq!(
                value,
                int(get(&evidence, &format!("{base}.val"))),
                "FONTINFO {field}"
            );
            assert_eq!(int(get(&evidence, &format!("{base}.ret"))), 0);
        }
        for (key, no, flag) in [
            ("exist_win0", 0, "EXIST"),
            ("exist_win1_missing", 1, "EXIST"),
            ("e_win0", 0, "E"),
            ("active_win0", 0, "ACTIVE"),
            ("sx_win0", 0, "SX"),
            ("sy_win0", 0, "SY"),
            ("fullscreen_win0", 0, "FULLSCREEN"),
            ("fullscreen2_win0", 0, "FULLSCREEN2"),
        ] {
            let base = format!("p1_4_windowinfo.{key}");
            let value = match state
                .query_info(
                    "WINDOWINFO",
                    &[
                        ArgValue::new(slot("WINDOWINFO", "NO"), Value::Int(no)),
                        ArgValue::new(slot("WINDOWINFO", flag), Value::Int(1)),
                    ],
                )
                .unwrap()
            {
                Value::Int(v) => v,
                other => panic!("{key}: {other:?}"),
            };
            assert_eq!(
                value,
                int(get(&evidence, &format!("{base}.val"))),
                "WINDOWINFO {flag} on window {no}"
            );
        }
    }

    /// `reverse/evidence/load_command_vectors.json` `image_load` (real `LOAD[ID]` on a layer):
    /// the saved image replaces the layer's pixels and size (2x2 here), the pending E/A flags
    /// are clear afterwards, the saved header's E/A bytes are not applied, and other layers are
    /// untouched. `variable_load` restores a variable from the payload while the task's runtime
    /// state (pc, IF/LOOP/GOSUB depths, waits, text pointer, KEYLAST/MOUSELAST, MENU code) stays
    /// as it was — in the port `LOAD` is a save-domain event that writes variables only.
    #[test]
    fn load_image_layer_matches_0474_vectors() {
        use crate::test_evidence::{get, int, ints, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/load_command_vectors.flat.tsv"
        ));
        assert_eq!(int(get(&evidence, "image_load.return")), 0);
        let size = nested_u8(get(&evidence, "image_load.size"));
        let pixels = nested_u8(get(&evidence, "image_load.pixels"));
        assert_eq!(pixels.len(), 16, "a 2x2 BGRA image");
        let mut state = state();
        let a = add(&mut state, "A", 256, 0);
        let b = add(&mut state, "B", 256, 1);
        {
            let la = Arc::make_mut(&mut state.nodes.get_mut(&a).expect("A").layer);
            la.set_pending_alpha(128, false);
            la.set_pending_visible(false);
            let lb = Arc::make_mut(&mut state.nodes.get_mut(&b).expect("B").layer);
            lb.fill = Some([5, 6, 7, 8]);
        }
        let before_b = (*state.nodes[&b].layer).clone();
        assert!(state.set_layer_asset(
            &a,
            b"load:x.sd:0:A".to_vec(),
            SizeU32 {
                width: u32::try_from(size[0]).unwrap(),
                height: u32::try_from(size[1]).unwrap(),
            },
        ));
        let la = &state.nodes[&a].layer;
        assert_eq!(
            la.image_size(),
            Some(SizeU32 {
                width: u32::try_from(size[0]).unwrap(),
                height: u32::try_from(size[1]).unwrap(),
            })
        );
        assert_eq!(ints(get(&evidence, "image_load.size")), vec![2, 2]);
        assert_eq!(
            i64::from(la.visible),
            int(get(&evidence, "image_load.live_e"))
        );
        assert_eq!(
            i64::from(la.alpha),
            int(get(&evidence, "image_load.live_a"))
        );
        assert_eq!(
            i64::from(la.pending_visible_dirty),
            int(get(&evidence, "image_load.pending_e_flag"))
        );
        assert_eq!(
            i64::from(la.pending_alpha_dirty),
            int(get(&evidence, "image_load.pending_a_flag"))
        );
        assert_eq!(
            get(&evidence, "image_load.saved_header_e_a_ignored"),
            "true"
        );
        assert_eq!(get(&evidence, "image_load.other_layer_unchanged"), "true");
        assert_eq!(before_b, *state.nodes[&b].layer, "layer B untouched");
        let base = "image_load.unchanged_runtime_state";
        for (key, value) in [
            ("pc", 256),
            ("if_depth", 3),
            ("loop_depth", 4),
            ("gosub_depth", 2),
            ("wait_frames", 9),
            ("wait_deadline", 1234),
            ("text_68", 7),
            ("keylast", 65),
            ("mouselast", 1),
            ("menu_code", 99),
        ] {
            assert_eq!(int(get(&evidence, &format!("{base}.{key}"))), value);
            assert_eq!(
                int(get(
                    &evidence,
                    &format!("variable_load.unchanged_runtime_state.{key}")
                )),
                value
            );
        }
        assert_eq!(int(get(&evidence, "variable_load.restored_int")), 0x123456);
    }

    /// `load_command_vectors_game.json` against the SDK run: LOAD[ID] rebuilding a layer from
    /// the slot's 0x600-byte image header (size, pixels, live E/A, cleared pending flags, the
    /// other layer untouched, the saved E/A ignored) and the variable restore with the runtime
    /// state untouched are identical on the game build (LOAD handler `0x43f52c -> 0x440208`,
    /// every file-I/O stub paired by the handler's own call order; the 2014 image layout reads
    /// w/h/alpha/E at +8).
    #[test]
    fn load_command_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/load_command_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/load_command_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/load_command_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "2");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(get(&diff, "twins.load"), get(&check, "handlers.40.game"));
    }

    #[test]
    fn group_canvas_history_vectors_match_the_game_build() {
        use crate::test_evidence::{get, nested_u8, rows};

        let sdk = rows(include_str!(
            "../../../../reverse/evidence/group_canvas_history_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/group_canvas_history_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/group_canvas_history_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "identical_cases"), "10");
        assert_eq!(get(&diff, "differing_leaves"), "0");

        let initial = nested_u8(get(&sdk, "hide_child.frames.0.canvas_pixels"));
        assert_eq!(initial.len(), 4 * 4 * 4);
        assert!(initial.chunks_exact(4).all(|px| px == [0, 0, 255, 255]));
        let cleared = nested_u8(get(&sdk, "hide_child.frames.1.canvas_pixels"));
        assert_eq!(cleared.len(), 4 * 4 * 4);
        assert!(cleared.iter().all(|byte| *byte == 0));
        assert_eq!(get(&sdk, "hide_child.frames.1.dirty.count"), "1");
    }
}

#[cfg(test)]
mod p3_static_dynamic_tests {
    use super::*;
    use crate::test_evidence::{get, int, ints, nested_u8, rows};
    use yu_rt::tables::YscmTable;

    const CGACT_KEYWORDS: &str = "ID ID2 ID3 ID4 Z2 SET SET2 SETSTR X Y X2 Y2 SX SY FX FY FX2 FY2 FSX FSY SIZE SIZE2 SIZE3 SIZE4 SIZE5 ROTATION ROTATION2 SAIDO MEIDO SEPIA MERGE MERGE2 TRANSITION TRANSITION2 XOR AND TRIM RESIZE AKARUSA MONO VERTICAL HORIZONTAL MOSAIC BLUR BLUR2 BLUR3 BLUR4 DIFFUSION RASTER RASTER2 RASTER3 REVERSE RECTPAINT RECTPAINT2 RECTPAINT3 WHIRLPOOL BNO TEXT COPY COPY2 SWAP SWAP2 TEXCOPY";
    const CG_KEYWORDS: &str = "ID E A X Y Z SX SY TSX TSY MIPMAP TEX DXBUF DXDRAW FX FY FBX FBY FRX FRY FRZ FCX FCY FSD FMD FQU FID F REMALLOC FILE RID MID MFILE T TID TA MODE CASH LINT LINT2";

    fn table() -> ParamTable {
        let command = |name: &str, words: &str| {
            let params: Vec<&str> = words.split(' ').collect();
            yu_format::yscm::Command {
                name: name.into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "FILE" | "RID" | "MID" | "TID")),
                        kind: 0,
                    })
                    .collect(),
            }
        };
        ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![command("CG", CG_KEYWORDS), command("CGACT", CGACT_KEYWORDS)],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        )
    }

    fn state() -> GfxState {
        let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(16, 16)));
        state.set_asset_size(
            b"img",
            SizeU32 {
                width: 2,
                height: 2,
            },
        );
        state.set_asset_size(
            b"other",
            SizeU32 {
                width: 2,
                height: 2,
            },
        );
        state
    }

    /// A command that reads a layer whose FILE image is not resident yet loads it at the
    /// command through the host loader and publishes it; a missing file is never loaded.
    #[test]
    fn command_time_reads_load_an_asset_that_is_not_resident_yet() {
        let mut state = state();
        let id = LayerId::new(b":/W0/late".to_vec());
        state.create_image(
            &id,
            TextureRef::Asset(b"late.png".to_vec()),
            Some(SizeU32 {
                width: 2,
                height: 1,
            }),
        );
        assert!(state.layer_surface(&id).is_none());
        let loads = std::rc::Rc::new(std::cell::Cell::new(0));
        let counter = std::rc::Rc::clone(&loads);
        state.set_asset_loader(move |key| {
            assert_eq!(key, b"late.png");
            counter.set(counter.get() + 1);
            Some(std::rc::Rc::new(crate::surface::Texture {
                width: 2,
                height: 1,
                rgba: vec![1, 2, 3, 255, 4, 5, 6, 255],
            }))
        });
        let surface = state.layer_surface(&id).expect("loaded at the command");
        let crate::FrozenSurface::Asset(asset) = surface else {
            panic!("the loaded asset backs the surface");
        };
        assert_eq!(asset.pixels().rgba, [1, 2, 3, 255, 4, 5, 6, 255]);
        assert!(state.layer_surface(&id).is_some());
        assert_eq!(loads.get(), 1, "the second read finds it resident");
        let gone = LayerId::new(b":/W0/gone".to_vec());
        state.resident_assets.mark_missing(b"gone.png");
        state.create_image(&gone, TextureRef::Asset(b"gone.png".to_vec()), None);
        assert_eq!(
            state.layer_surface(&gone).expect("default surface").size(),
            SizeU32 {
                width: 1,
                height: 1
            }
        );
        assert_eq!(loads.get(), 1, "a missing file is not loaded");
    }

    #[test]
    fn missing_asset_uses_engine_1x1_default_surface() {
        let mut state = state();
        let id = LayerId::new(b":/W0/missing".to_vec());
        state.resident_assets.mark_missing(b"missing");
        state.create_image(&id, TextureRef::Asset(b"missing".to_vec()), None);
        let surface = state
            .layer_surface(&id)
            .expect("missing asset fallback surface");
        assert_eq!(
            surface.size(),
            SizeU32 {
                width: 1,
                height: 1,
            }
        );
        assert_eq!(
            state.trace_layer_size(&id, &state.nodes[&id].layer),
            SizeU32 {
                width: 1,
                height: 1,
            }
        );
    }

    fn cginfo_table() -> ParamTable {
        let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|n| yu_format::yscm::Arg {
                    name: (*n).into(),
                    flag: u8::from(matches!(*n, "ID" | "FILE")),
                    kind: 0,
                })
                .collect(),
        };
        ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![
                    command("CG", &["ID", "FILE", "X", "Y"]),
                    command(
                        "CGINFO",
                        &[
                            "ID", "IDNO", "LET", "SET", "SET2", "EXIST", "E", "A", "T", "TID",
                            "TA", "X", "Y", "Z", "MODE", "SX", "SY", "FX", "FY", "FBX", "FBY",
                            "FEX", "FEY", "FEZ", "TEX", "ONMOUSE", "ONMOUSE2", "ONMOUSE3", "COLOR",
                            "TRIM", "LINT", "LINT2",
                        ],
                    ),
                ],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        )
    }

    #[test]
    fn cginfo_on_a_missing_layer_answers_zero_for_every_field() {
        let table = cginfo_table();
        let state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let slot = |n: &str| {
            table
                .params("CGINFO")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        for field in [
            "EXIST", "E", "A", "T", "TID", "TA", "X", "Y", "Z", "MODE", "SX", "SY", "FX", "FY",
            "FBX", "FBY", "FEX", "FEY", "FEZ", "TEX", "ONMOUSE", "ONMOUSE2", "ONMOUSE3", "COLOR",
            "TRIM", "LINT", "LINT2",
        ] {
            let args = vec![
                ArgValue::new(slot("ID"), Value::Str(b":/W0/absent".to_vec())),
                ArgValue::new(slot(field), Value::Int(1)),
            ];
            let value = state.query_info_with("CGINFO", &args, None).unwrap();
            assert_eq!(value, Value::Int(0), "{field}");
        }
    }

    #[test]
    fn cginfo_onmouse_of_a_hidden_transparent_layer_answers_its_own_pixel() {
        struct TopSampler;
        impl TextureSampler for TopSampler {
            fn size(&mut self, texture: &TextureRef) -> Option<SizeU32> {
                match texture {
                    TextureRef::Asset(key) if key.as_slice() == b"top" => Some(SizeU32 {
                        width: 10,
                        height: 10,
                    }),
                    _ => Some(SizeU32 {
                        width: 10,
                        height: 10,
                    }),
                }
            }
            fn sample(&mut self, texture: &TextureRef, _: i64, _: i64) -> Option<[u8; 4]> {
                match texture {
                    TextureRef::Asset(key) if key.as_slice() == b"top" => Some([0, 0, 0, 0]),
                    _ => Some([9, 9, 9, 255]),
                }
            }
        }
        let table = cginfo_table();
        let slot = |n: &str| {
            table
                .params("CGINFO")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(100, 100)));
        let below = LayerId::new(b":/W0/below".to_vec());
        state.create_image(&below, TextureRef::SolidBlack1x1, None);
        {
            let layer = std::sync::Arc::make_mut(&mut state.nodes.get_mut(&below).unwrap().layer);
            layer.fill = Some([1, 2, 3, 255]);
            layer.z = 1;
            layer.kind = LayerKind::Image {
                size: Some(SizeU32 {
                    width: 10,
                    height: 10,
                }),
            };
        }
        let top = LayerId::new(b":/W0/top".to_vec());
        state.set_asset_size(
            b"top",
            SizeU32 {
                width: 10,
                height: 10,
            },
        );
        state.create_image(
            &top,
            TextureRef::Asset(b"top".to_vec()),
            Some(SizeU32 {
                width: 10,
                height: 10,
            }),
        );
        {
            let layer = std::sync::Arc::make_mut(&mut state.nodes.get_mut(&top).unwrap().layer);
            layer.visible = false;
            layer.z = 2;
        }
        state.set_pointer(0, 0);
        let args = vec![
            ArgValue::new(slot("ID"), Value::Str(b":/W0/top".to_vec())),
            ArgValue::new(slot("ONMOUSE"), Value::Int(1)),
        ];
        let value = state
            .query_info_with("CGINFO", &args, Some(&mut TopSampler))
            .unwrap();
        assert_eq!(value, Value::Int(0));
    }

    #[test]
    fn cginfo_color_of_a_missing_asset_answers_the_default_gray() {
        struct SizeOnlySampler;
        impl TextureSampler for SizeOnlySampler {
            fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
                Some(SizeU32 {
                    width: 1,
                    height: 1,
                })
            }
            fn sample(&mut self, _: &TextureRef, _: i64, _: i64) -> Option<[u8; 4]> {
                None
            }
        }
        let table = cginfo_table();
        let slot = |n: &str| {
            table
                .params("CGINFO")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        let color = |state: &GfxState, sampler: Option<&mut dyn TextureSampler>| {
            let args = vec![
                ArgValue::new(slot("ID"), Value::Str(b":/W0/miss".to_vec())),
                ArgValue::new(slot("COLOR"), Value::Int(1)),
                ArgValue::new(slot("SET"), Value::Int(0)),
                ArgValue::new(slot("SET2"), Value::Int(0)),
            ];
            state.query_info_with("CGINFO", &args, sampler).unwrap()
        };
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let id = LayerId::new(b":/W0/miss".to_vec());
        state.resident_assets.mark_missing(b"missing.png");
        state.create_image(&id, TextureRef::Asset(b"missing.png".to_vec()), None);
        assert_eq!(
            color(&state, Some(&mut SizeOnlySampler)),
            Value::Int(0x808080)
        );
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let id = LayerId::new(b":/W0/miss".to_vec());
        state.create_image(&id, TextureRef::Asset(b"unfrozen.png".to_vec()), None);
        assert_eq!(
            color(&state, Some(&mut SizeOnlySampler)),
            Value::Int(0x808080)
        );
    }

    fn name(text: &str) -> std::rc::Rc<str> {
        std::rc::Rc::from(text)
    }

    fn cg(state: &mut GfxState, id: &[u8], params: &[(&str, EngineValue)]) {
        state.apply_cg_resolved(
            id,
            None,
            &params
                .iter()
                .map(|(k, v)| (name(k), v.clone(), false))
                .collect::<Vec<_>>(),
        );
    }

    fn layer_path(name: &str) -> LayerId {
        path::normalize(name.as_bytes(), None, false).path
    }

    fn has_diag(state: &GfxState, code: &str) -> bool {
        state.diagnostics().iter().any(|d| d.code == code)
    }

    #[test]
    fn p3_cg_vectors_match_0474_handler() {
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p3_cg_vectors.flat.tsv"
        ));
        assert_eq!(
            int(get(&evidence, "creation.file_missing_z.ret")),
            4294967295
        );
        assert_eq!(
            ints(get(&evidence, "creation.file_missing_z.errors")),
            vec![100240]
        );
        assert_eq!(
            get(&evidence, "creation.file_missing_z.layer.exists"),
            "false"
        );
        assert_eq!(
            nested_u8(get(&evidence, "creation.empty_file.layer.pixels")),
            vec![128, 128, 128, 0]
        );
        assert_eq!(get(&evidence, "creation.empty_file.loader_calls"), "[]");
        assert_eq!(int(get(&evidence, "creation.empty_file.layer.w")), 1);
        assert_eq!(int(get(&evidence, "creation.empty_file.layer.h")), 1);
        assert_eq!(get(&evidence, "file_rebind.pending_preserved"), "true");
        for field in ["pending_e", "pending_e_flag", "pending_a", "pending_a_flag"] {
            assert_eq!(
                int(get(&evidence, &format!("file_rebind.before.{field}"))),
                int(get(&evidence, &format!("file_rebind.after.{field}"))),
                "{field}: FILE rebind preserves pending state"
            );
        }
        assert_eq!(get(&evidence, "rid.ret"), "0");
        assert_eq!(get(&evidence, "rid.same_image_object"), "true");
        assert_eq!(get(&evidence, "rid.same_buffer"), "true");
        assert_eq!(int(get(&evidence, "rid.a.refcount")), 2);
        assert_eq!(int(get(&evidence, "rid.b.refcount")), 2);
        for (op, pending) in [(0, 30), (1, 230), (2, 170), (3, 256), (4, 6)] {
            let base = format!("alpha_operators.operators.op_{op}");
            assert_eq!(int(get(&evidence, &format!("{base}.live_a"))), 200);
            assert_eq!(
                int(get(&evidence, &format!("{base}.pending_a"))),
                pending,
                "A operator {op}"
            );
        }
        assert_eq!(
            int(get(&evidence, "alpha_operators.divide_by_zero.pending_a")),
            200
        );
        assert_eq!(
            int(get(
                &evidence,
                "alpha_record_bytes.int_type0_assign.type_word"
            )),
            0
        );
        for (key, word, pending) in [
            ("int_type0_assign", "0", 30),
            ("int_type0_add", "256", 230),
            ("float_type2_assign", "2", 30),
        ] {
            let base = format!("alpha_record_bytes.{key}");
            assert_eq!(get(&evidence, &format!("{base}.type_word")), word, "{key}");
            assert_eq!(
                int(get(&evidence, &format!("{base}.pending_a"))),
                pending,
                "{key}"
            );
        }
        assert_eq!(
            int(get(&evidence, "mask_properties.mask_properties.t")),
            128
        );
        assert_eq!(
            int(get(&evidence, "mask_properties.mask_properties.ta")),
            64
        );
        assert_eq!(
            get(&evidence, "mask_properties.mask_properties.tid").trim_matches('"'),
            "M"
        );

        let mut st = state();
        cg(
            &mut st,
            b"A",
            &[
                ("FILE", EngineValue::Str(b"img".to_vec())),
                ("Z", EngineValue::Int(7)),
                ("E", EngineValue::Int(1)),
                ("A", EngineValue::Int(128)),
            ],
        );
        let a = layer_path("A");
        let layer = st.layer(&a).expect("FILE + Z creates the layer");
        assert_eq!(layer.texture, TextureRef::Asset(b"img".to_vec()));
        assert_eq!(layer.z, 7);
        assert_eq!(layer.alpha, 256);
        assert!(layer.pending_visible && layer.pending_visible_dirty);
        assert_eq!(layer.pending_alpha, 128);
        assert!(layer.pending_alpha_dirty);
        assert_eq!(
            st.asset_size(b"img"),
            Some(SizeU32 {
                width: 2,
                height: 2
            })
        );

        for extra in [
            vec![("A", EngineValue::Int(0))],
            vec![("A", EngineValue::Int(0)), ("Z", EngineValue::Int(1))],
            vec![("Z", EngineValue::Int(1))],
        ] {
            let mut st = state();
            cg(&mut st, b"missing", &extra);
            assert!(!st.nodes.contains_key(&layer_path("missing")));
        }

        let mut st = state();
        cg(
            &mut st,
            b"A",
            &[("FILE", EngineValue::Str(b"img".to_vec()))],
        );
        assert!(!st.nodes.contains_key(&layer_path("A")));
        assert!(has_diag(&st, error::code::IMAGE_Z_MISSING));

        let mut st = state();
        cg(
            &mut st,
            b"A",
            &[
                ("FILE", EngineValue::Str(b"img".to_vec())),
                ("Z", EngineValue::Int(1)),
                ("E", EngineValue::Int(1)),
                ("A", EngineValue::Int(128)),
            ],
        );
        cg(
            &mut st,
            b"A",
            &[
                ("FILE", EngineValue::Str(Vec::new())),
                ("Z", EngineValue::Int(1)),
                ("E", EngineValue::Int(1)),
            ],
        );
        let layer = st.layer(&layer_path("A")).expect("empty file layer");
        assert_eq!(layer.fill, Some([128, 128, 128, 0]));
        assert_eq!(
            layer.image_size(),
            Some(SizeU32 {
                width: 1,
                height: 1
            })
        );

        let mut st = state();
        cg(
            &mut st,
            b"A",
            &[
                ("FILE", EngineValue::Str(b"img".to_vec())),
                ("Z", EngineValue::Int(1)),
                ("E", EngineValue::Int(1)),
            ],
        );
        cg(
            &mut st,
            b"A",
            &[("E", EngineValue::Int(0)), ("A", EngineValue::Int(128))],
        );
        let before = st.layer(&layer_path("A")).unwrap().clone();
        cg(
            &mut st,
            b"A",
            &[("FILE", EngineValue::Str(b"other".to_vec()))],
        );
        let after = st.layer(&layer_path("A")).unwrap();
        assert_eq!(after.texture, TextureRef::Asset(b"other".to_vec()));
        assert_eq!(after.pending_visible, before.pending_visible);
        assert_eq!(after.pending_visible_dirty, before.pending_visible_dirty);
        assert_eq!(after.pending_alpha, before.pending_alpha);
        assert_eq!(after.pending_alpha_dirty, before.pending_alpha_dirty);
        assert_eq!(after.pending_visible, false);
        assert_eq!(after.pending_alpha, 128);

        let mut st = state();
        cg(
            &mut st,
            b"A",
            &[
                ("FILE", EngineValue::Str(b"img".to_vec())),
                ("Z", EngineValue::Int(1)),
                ("E", EngineValue::Int(1)),
            ],
        );
        cg(
            &mut st,
            b"B",
            &[
                ("RID", EngineValue::Str(b"A".to_vec())),
                ("Z", EngineValue::Int(2)),
                ("E", EngineValue::Int(1)),
            ],
        );
        assert!(!st.nodes.contains_key(&layer_path("B")));
        assert!(has_diag(&st, error::code::IMAGE_RID_UNSUPPORTED));

        let a_slot = table()
            .params("CG")
            .unwrap()
            .iter()
            .position(|p| p.name == "A")
            .unwrap() as u8;
        for (op, pending) in [(0, 30), (1, 230), (2, 170), (3, 256), (4, 6)] {
            let mut st = state();
            let a = layer_path("A");
            st.create_image(
                &a,
                TextureRef::SolidBlack1x1,
                Some(SizeU32 {
                    width: 4,
                    height: 4,
                }),
            );
            let layer = Arc::make_mut(&mut st.nodes.get_mut(&a).unwrap().layer);
            layer.alpha = 200;
            let mut arg = ArgValue::new(a_slot, Value::Int(if op == 2 { -30 } else { 30 }));
            arg.offset = matches!(op, 1 | 2);
            arg.compound = op;
            st.apply_cg_parts(b"A", None, &[arg], 1, None, None);
            assert_eq!(
                i64::from(st.nodes[&a].layer.pending_alpha),
                pending,
                "operator {op}"
            );
            assert_eq!(st.nodes[&a].layer.alpha, 200);
        }
        let mut st = state();
        let a = layer_path("A");
        st.create_image(
            &a,
            TextureRef::SolidBlack1x1,
            Some(SizeU32 {
                width: 4,
                height: 4,
            }),
        );
        Arc::make_mut(&mut st.nodes.get_mut(&a).unwrap().layer).alpha = 200;
        let mut arg = ArgValue::new(a_slot, Value::Int(0));
        arg.compound = 4;
        st.apply_cg_parts(b"A", None, &[arg], 1, None, None);
        assert_eq!(st.nodes[&a].layer.pending_alpha, 200);

        let mut st = state();
        let a = layer_path("A");
        st.create_image(
            &a,
            TextureRef::SolidBlack1x1,
            Some(SizeU32 {
                width: 4,
                height: 4,
            }),
        );
        Arc::make_mut(&mut st.nodes.get_mut(&a).unwrap().layer).alpha = 200;
        let arg = ArgValue::new(a_slot, Value::Float(30.7));
        st.apply_cg_parts(b"A", None, &[arg], 1, None, None);
        assert_eq!(st.nodes[&a].layer.pending_alpha, 30);

        let mut st = state();
        cg(
            &mut st,
            b"A",
            &[
                ("FILE", EngineValue::Str(b"img".to_vec())),
                ("Z", EngineValue::Int(1)),
                ("T", EngineValue::Int(128)),
                ("TID", EngineValue::Str(b"M".to_vec())),
                ("TA", EngineValue::Int(64)),
            ],
        );
        let t = st
            .nodes
            .get(&layer_path("A"))
            .unwrap()
            .layer
            .transition
            .as_ref()
            .expect("T/TID/TA create a transition");
        assert_eq!((t.t, t.ta), (128, 64));
        assert_eq!(t.tid_raw.as_deref(), Some(b"M".as_slice()));
    }

    fn parse_command(command: &str) -> Vec<(String, Value)> {
        command
            .split_whitespace()
            .map(|token| {
                let (key, value) = token.split_once('=').expect("KEY=value");
                let parsed = if matches!(key, "ID" | "ID2") {
                    Value::Str(value.as_bytes().to_vec())
                } else {
                    let n: i64 = value.parse().expect("integer command value");
                    Value::Int(n)
                };
                (key.to_string(), parsed)
            })
            .collect()
    }

    fn setup_dispatch_state() -> (GfxState, LayerId, LayerId) {
        let mut st = state();
        let a = layer_path("A");
        let b = layer_path("B");
        let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"A".as_slice());
        let mut rgba = Vec::with_capacity(4 * 4 * 4);
        for i in 0..16u8 {
            rgba.extend_from_slice(&[30 + i, 20 + i, 10 + i, 40 + i]);
        }
        let pixels = std::rc::Rc::new(crate::surface::Texture {
            width: 4,
            height: 4,
            rgba,
        });
        let surface = crate::FrozenSurface::Asset(
            crate::FrozenAsset::from_pixels(key, std::rc::Rc::clone(&pixels))
                .expect("gradient asset"),
        );
        let initial = CopyId(st.next_copy());
        st.frozen_pixels.insert(
            initial,
            FrozenVersion {
                owner: a.clone(),
                surface,
                tinted_glyph: false,
            },
        );
        st.create_image(
            &a,
            TextureRef::Snapshot(initial),
            Some(SizeU32 {
                width: 4,
                height: 4,
            }),
        );
        st.create_image(
            &b,
            TextureRef::SolidBlack1x1,
            Some(SizeU32 {
                width: 4,
                height: 4,
            }),
        );
        Arc::make_mut(&mut st.nodes.get_mut(&b).unwrap().layer).fill = Some([50, 100, 200, 255]);
        (st, a, b)
    }

    fn bgra(mut rgba: Vec<u8>) -> Vec<u8> {
        for px in rgba.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        rgba
    }

    /// `empty_canvas_flag_vectors.json` (the real CG `FILE=''` path and the real compositor on
    /// both builds): the engine leaves the transparency flag clear for a `FILE=''` canvas, so the
    /// compositor draws it with job 0x65 — the per-channel layer-alpha blend of all four bytes
    /// that ignores the pixel alpha for the colour. Pixel (0,0) `(128,128,128,0)` lands as opaque
    /// grey over a green background (A=256: copied verbatim; A=128: `(64,192,64,128)`), while the
    /// same layer with the flag set takes job 0x67 and leaves the background there (the 0.474
    /// kernel leaves a ±1 residue, the 2014 one none — the two differing leaves). The port still
    /// marks `FILE=''` canvases alpha-aware (`re/file-empty-alpha` carries the aligned port).
    #[test]
    fn empty_canvas_vectors_are_engine_job_0x65_on_both_builds() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/empty_canvas_flag_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/empty_canvas_flag_vectors_game.flat.tsv"
        ));
        for (path, value) in &sdk {
            if !path.starts_with("aware_flag_") {
                assert_eq!(get(&game, path), value, "{path}");
            }
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/empty_canvas_flag_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "identical_cases"), "3");
        assert_eq!(get(&diff, "differing_leaves"), "2");
        assert_eq!(get(&diff, "leaves.0.path"), "\"aware_flag_a256.pixels\"");
        assert_eq!(get(&diff, "leaves.1.path"), "\"aware_flag_a128.pixels\"");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(get(&diff, "twins.cg"), get(&check, "handlers.1.game"));
        for (case, alpha, rest) in [
            ("engine_flag_a256", 256, [0, 0, 0, 255]),
            ("engine_flag_a128", 128, [0, 128, 0, 255]),
        ] {
            let base = format!("{case}.");
            assert_eq!(
                int(get(&sdk, &format!("{base}flag7e"))),
                0,
                "{case}: flag clear"
            );
            assert_eq!(nested_u8(get(&sdk, &format!("{base}canvas_wh"))), [2, 2]);
            assert_eq!(
                nested_u8(get(&sdk, &format!("{base}canvas_0_0"))),
                [128, 128, 128, 0]
            );
            assert_eq!(
                nested_u8(get(&sdk, &format!("{base}canvas_other"))),
                [0, 0, 0, 255]
            );
            let jobs = get(&sdk, &format!("{base}jobs"));
            assert!(
                jobs.contains(&format!("[\"0x65\",0,{alpha},\"L\"]")),
                "{case}: {jobs}"
            );
            let pixels = nested_u8(get(&sdk, &format!("{base}pixels")));
            let want = if alpha == 256 {
                [128, 128, 128, 0]
            } else {
                [64, 192, 64, 128]
            };
            assert_eq!(pixels[0..4], want, "{case}: pixel (0,0)");
            assert_eq!(pixels[4..8], rest, "{case}: pixel (1,0)");
        }
        assert!(get(&sdk, "aware_flag_a256.jobs").contains("\"0x67\""));
        assert_eq!(
            nested_u8(get(&sdk, "aware_flag_a256.pixels"))[0..4],
            [0, 254, 0, 254]
        );
        assert_eq!(
            nested_u8(get(&game, "aware_flag_a256.pixels"))[0..4],
            [0, 255, 0, 255]
        );
    }

    fn expected_case_action(case: &str) -> &'static str {
        match case {
            "akarusa" => "AKARUSA",
            "blur" => "BLUR",
            "blur2" => "BLUR2",
            "blur3" => "BLUR3",
            "blur4" => "BLUR4",
            "diffusion" => "DIFFUSION",
            "horizontal" => "HORIZONTAL",
            "meido" => "MEIDO",
            "mono" => "MONO",
            "mosaic" => "MOSAIC",
            "raster" => "RASTER",
            "raster2" => "RASTER2",
            "raster3" => "RASTER3",
            "reverse" => "REVERSE",
            "saido" => "SAIDO",
            "vertical" => "VERTICAL",
            "sepia" => "SEPIA",
            "whirlpool" => "WHIRLPOOL",
            "rectpaint" => "RECTPAINT",
            "rectpaint2" => "RECTPAINT2",
            "rectpaint3" => "RECTPAINT3",
            "copy2" | "copy2_region" | "copy2_region_4x2" => "COPY2",
            "copy" => "COPY",
            "alloc_4x2" | "alloc_2x4" => "AKARUSA",
            other => panic!("unknown dispatcher case {other}"),
        }
    }

    fn expected_dispatch_op(case: &str) -> i64 {
        match case {
            "akarusa" => 1,
            "blur" => 2,
            "blur2" => 3,
            "blur3" => 4,
            "blur4" => 5,
            "diffusion" => 8,
            "horizontal" => 9,
            "meido" => 10,
            "mono" => 0x11,
            "mosaic" => 0x12,
            "raster" => 0x13,
            "raster2" => 0x14,
            "raster3" => 0x15,
            "reverse" => 0x19,
            "saido" => 0x1b,
            "vertical" => 0x23,
            "sepia" => 0x24,
            "whirlpool" => 0x25,
            "rectpaint" | "rectpaint2" | "rectpaint3" => 0x16,
            "copy2" | "copy2_region" | "copy2_region_4x2" => 7,
            "copy" => 6,
            "alloc_4x2" | "alloc_2x4" => 1,
            other => panic!("unknown dispatcher case {other}"),
        }
    }

    #[test]
    fn p3_dispatcher_vectors_match_0474_dispatcher() {
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/p3_dispatcher_vectors.flat.tsv"
        ));
        let cases: std::collections::BTreeSet<String> = evidence
            .iter()
            .filter_map(|(path, _)| path.split_once('.'))
            .map(|(name, _)| name.to_string())
            .collect();
        assert_eq!(cases.len(), 27);
        let slots: std::collections::BTreeMap<&str, u8> = CGACT_KEYWORDS
            .split(' ')
            .enumerate()
            .map(|(i, s)| (s, i as u8))
            .collect();
        let mut in_place = 0;
        let mut replaced = 0;
        for case in &cases {
            let base = case.as_str();
            assert_eq!(int(get(&evidence, &format!("{base}.ret"))), 0, "{case}");
            assert_eq!(get(&evidence, &format!("{base}.errors")), "[]", "{case}");
            assert_eq!(
                int(get(&evidence, &format!("{base}.dispatch.op"))),
                expected_dispatch_op(case),
                "{case}: dispatcher op"
            );
            let command = get(&evidence, &format!("{base}.command"))
                .trim_matches('"')
                .to_string();
            let args = parse_command(&command);
            let kw = expected_case_action(case);
            assert!(args.iter().any(|(k, _)| k == kw), "{case}: {command}");
            if kw.starts_with("RECTPAINT") {
                let mode = match kw {
                    "RECTPAINT" => 1,
                    "RECTPAINT2" => 2,
                    _ => 3,
                };
                assert_eq!(
                    int(get(&evidence, &format!("{base}.dispatch.mode"))),
                    mode,
                    "{case}: rectpaint mode"
                );
            }
            let flag = int(get(&evidence, &format!("{base}.dispatch.flag")));
            let target = get(&evidence, &format!("{base}.target")).trim_matches('"');
            let source = get(&evidence, &format!("{base}.source")).trim_matches('"');
            if matches!(kw, "COPY" | "COPY2") {
                assert_eq!(flag, 1, "{case}: ID2 present");
                assert_eq!(source, "A");
                assert_eq!(target, "B");
            } else {
                assert_eq!(flag, 0, "{case}: self path");
                assert_eq!(source, "null");
                assert_eq!(target, "A");
            }
            let is_in_place = matches!(kw, "MONO" | "RECTPAINT" | "RECTPAINT2" | "RECTPAINT3");
            if is_in_place {
                in_place += 1;
                assert_eq!(get(&evidence, &format!("{base}.in_place")), "true");
                assert_eq!(get(&evidence, &format!("{base}.allocation_sizes")), "[]");
                assert_eq!(get(&evidence, &format!("{base}.old_buffer_freed")), "false");
                assert_eq!(get(&evidence, &format!("{base}.buffer_replaced")), "false");
                assert_eq!(
                    get(&evidence, &format!("{base}.published_new_buffer")),
                    "false"
                );
                assert_ne!(
                    get(&evidence, &format!("{base}.before.pixels")),
                    get(&evidence, &format!("{base}.after.pixels")),
                    "{case}: in-place write changes pixels"
                );
            } else {
                replaced += 1;
                let sizes = ints(get(&evidence, &format!("{base}.allocation_sizes")));
                assert!(!sizes.is_empty(), "{case}: allocation");
                let w = int(get(&evidence, &format!("{base}.after.w")));
                let h = int(get(&evidence, &format!("{base}.after.h")));
                // (4*h + 4) * w + 4: the non-square cases (alloc_4x2 -> 52, alloc_2x4 -> 44)
                // tell w from h apart
                assert_eq!(sizes[0], 4 * w * h + 4 * w + 4, "{case}: allocation size");
                assert_eq!(get(&evidence, &format!("{base}.in_place")), "false");
                assert_eq!(get(&evidence, &format!("{base}.buffer_replaced")), "true");
                assert_eq!(get(&evidence, &format!("{base}.old_buffer_freed")), "true");
                assert_eq!(
                    get(&evidence, &format!("{base}.published_new_buffer")),
                    "true"
                );
                assert_eq!(
                    get(&evidence, &format!("{base}.after.mask")).trim_matches('"'),
                    if kw == "COPY2" { "B_mask" } else { "A_mask" },
                    "{case}: mask"
                );
                assert_eq!(
                    get(&evidence, &format!("{base}.after.fname")).trim_matches('"'),
                    if kw == "COPY2" { "B_fname" } else { "A_fname" },
                    "{case}: file name"
                );
                if source != "null" {
                    let source_pixels =
                        nested_u8(get(&evidence, &format!("{base}.source_after.pixels")));
                    let target_pixels = nested_u8(get(&evidence, &format!("{base}.after.pixels")));
                    if case.starts_with("copy2_region") {
                        // the region decides the target size: 2x2 and 4x2 here
                        let w = int(get(&evidence, &format!("{base}.after.w")));
                        let h = int(get(&evidence, &format!("{base}.after.h")));
                        assert_eq!(target_pixels.len(), (w * h * 4) as usize);
                        assert_eq!(source_pixels.len(), 64);
                        assert_eq!(int(get(&evidence, &format!("{base}.source_after.w"))), 4);
                    } else {
                        assert_eq!(target_pixels, source_pixels, "{case}: source retained");
                    }
                    assert_eq!(
                        int(get(&evidence, &format!("{base}.source_after.w"))),
                        4,
                        "{case}"
                    );
                    assert_eq!(
                        int(get(&evidence, &format!("{base}.after.h"))),
                        if case.starts_with("copy2_region") {
                            2
                        } else {
                            4
                        },
                        "{case}"
                    );
                }
            }

            let (mut st, a, b) = setup_dispatch_state();
            let call_args: Vec<ArgValue> = args
                .iter()
                .map(|(key, value)| {
                    let slot = *slots.get(key.as_str()).expect("CGACT keyword");
                    ArgValue::new(slot, value.clone())
                })
                .collect();
            st.consume_events(&[VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args: call_args,
                script: None,
                pc: None,
            }]);
            if matches!(kw, "COPY" | "COPY2") {
                let actual = st
                    .layer_surface(&b)
                    .unwrap_or_else(|| panic!("{case}: missing COPY target surface"))
                    .to_texture();
                assert_eq!(
                    (actual.width, actual.height),
                    (
                        int(get(&evidence, &format!("{case}.after.w"))) as u32,
                        int(get(&evidence, &format!("{case}.after.h"))) as u32
                    ),
                    "{case}: COPY target size"
                );
                assert_eq!(
                    bgra(actual.rgba),
                    nested_u8(get(&evidence, &format!("{case}.after.pixels"))),
                    "{case}: COPY target pixels"
                );
                let source = st
                    .layer_surface(&a)
                    .expect("COPY source surface")
                    .to_texture();
                assert_eq!(
                    bgra(source.rgba),
                    nested_u8(get(&evidence, &format!("{case}.source_after.pixels"))),
                    "{case}: COPY source preserved"
                );
                assert_eq!(
                    (source.width, source.height),
                    (
                        int(get(&evidence, &format!("{case}.source_after.w"))) as u32,
                        int(get(&evidence, &format!("{case}.source_after.h"))) as u32
                    ),
                    "{case}: COPY source size"
                );
            } else if let Some(op) = st.image_log.last().filter(|op| {
                op.action.name() == kw.to_ascii_lowercase()
                    && op.source == a
                    && op.target.as_ref() == Some(&a)
            }) {
                let _ = op;
            } else {
                let actual = st
                    .layer_surface(&a)
                    .unwrap_or_else(|| panic!("{case}: missing target surface"))
                    .to_texture();
                let expected_w = int(get(&evidence, &format!("{case}.after.w"))) as u32;
                let expected_h = int(get(&evidence, &format!("{case}.after.h"))) as u32;
                assert_eq!(
                    (actual.width, actual.height),
                    (expected_w, expected_h),
                    "{case}: target size"
                );
                let expected = nested_u8(get(&evidence, &format!("{case}.after.pixels")));
                assert_eq!(bgra(actual.rgba), expected, "{case}: target pixels ({kw})");
            }
        }
        assert_eq!(in_place, 4);
        assert_eq!(replaced, 23);
    }

    #[test]
    fn p3_dispatcher_vectors_are_identical_on_the_game_build() {
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p3_dispatcher_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p3_dispatcher_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p3_dispatcher_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "27");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&diff, "twins.dispatcher"),
            get(&check, "code.dispatcher.generated")
        );
        assert_eq!(
            get(&diff, "twins.rectpaint"),
            get(&check, "code.rectpaint.generated")
        );
    }

    #[test]
    fn p3_cg_vectors_are_identical_on_the_game_build() {
        let sdk = rows(include_str!(
            "../../../../reverse/evidence/p3_cg_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../reverse/evidence/p3_cg_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../reverse/evidence/p3_cg_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "6");
        let check = rows(include_str!(
            "../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        assert_eq!(
            get(&diff, "twins.cg"),
            get(&check, "compositor_code.CG_HANDLER.generated")
        );
        assert_eq!(
            get(&diff, "twins.lookup"),
            get(&check, "code.lookup.generated")
        );
    }
}
