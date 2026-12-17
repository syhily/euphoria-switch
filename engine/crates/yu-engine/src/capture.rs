use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use yu_gfx::{
    CompositorFrame, CopyId, CopySource, GfxState, Layer, LayerCapture, Op, SizeU32, TextureRef,
};
use yu_log::Diag;
use yu_render::soft::{png, scale_region_display, SoftRenderer, Surface, Texture, TextureStore};
use yu_rt::event::CapturedImage;
use yu_vfs::SharedMem;

#[derive(Clone)]
enum MirrorPixels {
    Surface(Arc<Surface>),
    Texture(Rc<Texture>),
}

impl MirrorPixels {
    fn width(&self) -> u32 {
        match self {
            Self::Surface(surface) => surface.width,
            Self::Texture(texture) => texture.width,
        }
    }

    fn height(&self) -> u32 {
        match self {
            Self::Surface(surface) => surface.height,
            Self::Texture(texture) => texture.height,
        }
    }

    fn rgba(&self) -> &[u8] {
        match self {
            Self::Surface(surface) => &surface.rgba,
            Self::Texture(texture) => &texture.rgba,
        }
    }

    fn to_surface(&self) -> Surface {
        Surface {
            width: self.width(),
            height: self.height(),
            rgba: self.rgba().to_vec(),
        }
    }

    #[cfg(test)]
    fn ptr_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Surface(a), Self::Surface(b)) => Arc::ptr_eq(a, b),
            (Self::Texture(a), Self::Texture(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

pub struct GfxCapture {
    soft: SoftRenderer,

    last_screen: Option<Arc<Surface>>,

    overlay: SharedMem,

    seen: BTreeSet<CopyId>,

    pixels: BTreeMap<CopyId, MirrorPixels>,

    wanted: BTreeSet<CopyId>,

    source: Option<Box<dyn yu_render::core::SnapshotSource>>,

    eager: bool,

    pub missing_pixels: u64,
}

impl GfxCapture {
    pub fn new(textures: TextureStore, overlay: SharedMem) -> Self {
        Self {
            soft: SoftRenderer::new(textures),
            last_screen: None,
            overlay,
            seen: BTreeSet::new(),
            pixels: BTreeMap::new(),
            wanted: BTreeSet::new(),
            source: None,

            eager: true,
            missing_pixels: 0,
        }
    }

    pub fn observe(&mut self, frame: &CompositorFrame) -> Vec<CopyId> {
        self.retain_live(frame);
        if !self.eager {
            self.wanted.retain(|id| !self.pixels.contains_key(id));
            return self.wanted.iter().copied().collect();
        }

        let mut fresh = Vec::new();
        for pass in &frame.passes {
            for op in &pass.ops {
                let Op::Copy(copy) = op else { continue };
                if copy.status != yu_gfx::OpStatus::Executable {
                    continue;
                }
                if self.seen.insert(copy.id) {
                    fresh.push(copy.id);
                }
            }
        }
        if fresh.is_empty() && self.wanted.is_empty() {
            return Vec::new();
        }
        self.pixels.retain(|id, _| self.seen.contains(id));
        self.wanted.retain(|id| !self.pixels.contains_key(id));
        for id in &self.wanted {
            if !fresh.contains(id) {
                fresh.push(*id);
            }
        }
        fresh
    }

    fn retain_live(&mut self, frame: &CompositorFrame) {
        let live: BTreeSet<CopyId> = frame
            .passes
            .iter()
            .flat_map(|pass| pass.ops.iter())
            .filter_map(|op| match op {
                Op::Copy(copy) => Some(copy.id),
                _ => None,
            })
            .chain(
                frame
                    .layers
                    .iter()
                    .filter_map(|layer| match &layer.texture {
                        TextureRef::Snapshot(id) => Some(*id),
                        _ => None,
                    }),
            )
            .collect();
        self.seen.retain(|id| live.contains(id));
        self.pixels.retain(|id, _| live.contains(id));
        self.wanted.retain(|id| live.contains(id));
    }

    pub fn insert_mirror(&mut self, id: CopyId, width: u32, height: u32, rgba: Vec<u8>) {
        self.wanted.remove(&id);
        self.pixels.insert(
            id,
            MirrorPixels::Texture(Rc::new(Texture {
                width,
                height,
                rgba,
            })),
        );
    }

    pub fn insert_mirror_surface(&mut self, id: CopyId, surface: Arc<Surface>) {
        self.wanted.remove(&id);
        self.pixels.insert(id, MirrorPixels::Surface(surface));
    }
}

impl GfxCapture {
    pub fn set_source(&mut self, source: Box<dyn yu_render::core::SnapshotSource>) {
        self.source = Some(source);
    }

    pub fn set_eager(&mut self, eager: bool) {
        self.eager = eager;
    }

    pub fn set_last_screen(&mut self, screen: Option<Arc<Surface>>) {
        self.last_screen = screen;
    }

    fn screen_pixels(&mut self) -> Option<MirrorPixels> {
        let screen = self
            .source
            .as_mut()
            .and_then(|source| source.read_screen())
            .map(Arc::new)
            .or_else(|| self.last_screen.clone())?;
        Some(MirrorPixels::Surface(screen))
    }

    fn snapshot_pixels(&mut self, id: CopyId) -> Option<MirrorPixels> {
        if let Some(mirror) = self.pixels.get(&id) {
            return Some(mirror.clone());
        }
        let surface = self.source.as_mut()?.read(id)?;
        let mirror = MirrorPixels::Surface(Arc::new(surface));
        self.pixels.insert(id, mirror.clone());
        Some(mirror)
    }

    fn chain_snapshot(&mut self, id: CopyId, state: &GfxState) -> Option<MirrorPixels> {
        const MAX_DEPTH: usize = 8;
        let mut chain: Vec<&yu_gfx::CopyOp> = Vec::new();
        let mut current = id;
        let mut base: Option<MirrorPixels> = None;
        for _ in 0..MAX_DEPTH {
            if let Some(frozen) = state.frozen_surface(current) {
                base = Some(MirrorPixels::Surface(Arc::new(Surface::from_frozen(
                    frozen,
                ))));
                break;
            }
            let copy =
                state.copies().iter().rev().find(|copy| {
                    copy.id == current && copy.status == yu_gfx::OpStatus::Executable
                })?;

            if !copy.texts.is_empty() {
                return None;
            }
            chain.push(copy);
            if copy.source.is_screen() {
                base = self.screen_pixels();
                break;
            }
            match copy.source_texture.as_ref()? {
                TextureRef::Snapshot(prev) => {
                    if let Some(pixels) = self.snapshot_pixels(*prev) {
                        base = Some(pixels);
                        break;
                    }

                    current = *prev;
                }
                TextureRef::Asset(key) => {
                    base = Some(MirrorPixels::Texture(
                        self.soft.textures_mut().resolve_shared(key).ok()?,
                    ));
                    break;
                }
                TextureRef::Movie { asset, frame } => {
                    base = Some(MirrorPixels::Texture(
                        self.soft
                            .textures_mut()
                            .resolve_movie_shared(asset, *frame)
                            .ok()?,
                    ));
                    break;
                }
                TextureRef::SolidBlack1x1 => {
                    base = Some(MirrorPixels::Texture(Rc::new(Texture::solid_black_1x1())));
                    break;
                }
                TextureRef::None | TextureRef::Offscreen(_) => return None,
            }
        }
        let mut base = base?;
        for copy in chain.into_iter().rev() {
            base = crop_mirror_region(base, copy)?;
        }
        self.pixels.insert(id, base.clone());
        Some(base)
    }
}

impl LayerCapture for GfxCapture {
    fn capture(&mut self, state: &GfxState, id: &[u8]) -> Result<Option<CapturedImage>, Diag> {
        self.soft.textures_mut().begin_frame();
        let parsed = yu_gfx::path::normalize(id, None, false);
        let Some(layer) = state.layer(&parsed.path) else {
            return Ok(None);
        };
        let texture = layer.texture.clone();

        if matches!(texture, TextureRef::None | TextureRef::Offscreen(_)) {
            return Ok(None);
        }

        let size = intended_size(state, layer);
        let frozen = state.layer_surface(&parsed.path);
        let surface = match &texture {
            _ if frozen.is_some() => frozen.as_ref().map(Surface::from_frozen),
            TextureRef::Snapshot(copy_id) => {
                let mirror = self
                    .snapshot_pixels(*copy_id)
                    .or_else(|| self.chain_snapshot(*copy_id, state));
                if mirror.is_none() {
                    self.wanted.insert(*copy_id);
                    self.missing_pixels += 1;
                    log::warn!(
                        target: "yu-engine",
                        "[caption] snapshot {} pixels not materialized (readback + copy chain failed); deferred",
                        copy_id.0
                    );
                }
                mirror.map(|mirror| mirror.to_surface())
            }
            TextureRef::Asset(key) => {
                self.soft
                    .textures_mut()
                    .resolve(key)
                    .ok()
                    .map(|texture| Surface {
                        width: texture.width,
                        height: texture.height,
                        rgba: texture.rgba.clone(),
                    })
            }
            TextureRef::Movie { asset, frame } => self
                .soft
                .textures_mut()
                .resolve_movie(asset, *frame)
                .ok()
                .map(|texture| Surface {
                    width: texture.width,
                    height: texture.height,
                    rgba: texture.rgba.clone(),
                }),
            TextureRef::SolidBlack1x1 => {
                if let (None, Some((width, height))) = (layer.fill, size) {
                    if !(1..=128 * 1024 * 1024 / 4)
                        .contains(&(u64::from(width) * u64::from(height)))
                    {
                        return Ok(None);
                    }
                    return Ok(Some(CapturedImage {
                        width,
                        height,
                        rgba: Surface::new(width, height, [0, 0, 0, 255]).rgba,
                    }));
                }
                let traces: Vec<String> = state
                    .copies()
                    .iter()
                    .filter(|copy| {
                        copy.dest == parsed.path
                            || copy
                                .source
                                .layer()
                                .is_some_and(|source| *source == parsed.path)
                    })
                    .map(|copy| {
                        format!(
                            "id={} kind={:?} status={:?} source={:?} src_tex={:?} region={:?}",
                            copy.id.0,
                            copy.kind,
                            copy.status,
                            copy.source,
                            copy.source_texture,
                            copy.region
                        )
                    })
                    .collect();
                log::warn!(
                    target: "yu-engine",
                    "[caption] SAVE[ID] target {} is the 1x1 black placeholder \
                     (COPY missing?) layer_texture={:?} copies[{}]={:?}",
                    parsed.path.display(),
                    texture,
                    traces.len(),
                    traces
                );
                Some(Surface::new(1, 1, [0, 0, 0, 255]))
            }
            TextureRef::None | TextureRef::Offscreen(_) => None,
        };
        let surface = surface.map(|surface| match size {
            Some((width, height))
                if width > 1
                    && height > 1
                    && (width != surface.width || height != surface.height) =>
            {
                let src = Texture {
                    width: surface.width,
                    height: surface.height,
                    rgba: surface.rgba,
                };
                let region = (0, 0, i64::from(src.width) - 1, i64::from(src.height) - 1);
                let scaled = scale_region_display(&src, width, height, Some(region), true);
                Surface {
                    width: scaled.width,
                    height: scaled.height,
                    rgba: scaled.rgba,
                }
            }
            _ => surface,
        });
        Ok(surface.map(|surface| CapturedImage {
            width: surface.width,
            height: surface.height,
            rgba: surface.rgba,
        }))
    }

    fn restore(
        &mut self,
        state: &mut GfxState,
        id: &[u8],
        image: &CapturedImage,
    ) -> Result<bool, Diag> {
        if image.rgba.len() != image.len_bytes() || image.len_bytes() == 0 {
            return Ok(false);
        }
        let surface = Surface {
            width: image.width,
            height: image.height,
            rgba: image.rgba.clone(),
        };
        let png = png::png_bytes(&surface).map_err(|e| {
            yu_gfx::error::recoverable(
                yu_gfx::error::code::INFO_UNSUPPORTED,
                format!("LOAD[ID] thumbnail PNG encode failed: {e}"),
            )
        })?;
        let key = synthetic_key(&png);
        self.overlay.insert(&key, png).map_err(|d| {
            yu_gfx::error::recoverable(
                yu_gfx::error::code::INFO_UNSUPPORTED,
                format!("LOAD[ID] thumbnail write to the composite asset overlay failed: {d}"),
            )
        })?;
        let parsed = yu_gfx::path::normalize(id, None, false);
        Ok(state.set_layer_asset(
            &parsed.path,
            key,
            SizeU32 {
                width: image.width,
                height: image.height,
            },
        ))
    }
}

#[derive(Clone)]
pub struct SharedCapture(pub Rc<std::cell::RefCell<GfxCapture>>);

impl SharedCapture {
    pub(crate) fn connect_glyph_loader(&self, state: &mut GfxState) {
        let capture = self.clone();
        state.set_glyph_loader(move |key| {
            let mut capture = capture.0.try_borrow_mut().ok()?;
            let store = capture.soft.textures_mut();
            if !store.cached(key) {
                store.begin_frame();
            }
            store.resolve_shared(key).ok()
        });
    }

    pub fn set_source(&mut self, source: Box<dyn yu_render::core::SnapshotSource>) {
        self.0.borrow_mut().set_source(source);
    }

    pub fn set_eager(&mut self, eager: bool) {
        self.0.borrow_mut().set_eager(eager);
    }

    pub fn set_last_screen(&self, screen: Option<Arc<Surface>>) {
        self.0.borrow_mut().set_last_screen(screen);
    }
}

impl LayerCapture for SharedCapture {
    fn capture(&mut self, state: &GfxState, id: &[u8]) -> Result<Option<CapturedImage>, Diag> {
        self.0.borrow_mut().capture(state, id)
    }

    fn restore(
        &mut self,
        state: &mut GfxState,
        id: &[u8],
        image: &CapturedImage,
    ) -> Result<bool, Diag> {
        self.0.borrow_mut().restore(state, id, image)
    }
}

fn crop_mirror_region(base: MirrorPixels, copy: &yu_gfx::CopyOp) -> Option<MirrorPixels> {
    let (sw, sh) = (base.width(), base.height());
    let (x0, y0, x1, y1) = copy.region.resolve(sw, sh);
    let (width, height) = copy.output_size(sw, sh)?;
    if (width, height) == (sw, sh)
        && x0 <= 0
        && y0 <= 0
        && x1 >= i64::from(sw) - 1
        && y1 >= i64::from(sh) - 1
    {
        return Some(base);
    }
    let mut surface = Surface::new(width, height, [0; 4]);
    yu_render::core::blit_rgba(sw, sh, base.rgba(), &mut surface, x0, y0, x1, y1);
    Some(MirrorPixels::Surface(Arc::new(surface)))
}

fn synthetic_key(png: &[u8]) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(png);
    let mut key = b"__synth/thumb-".to_vec();
    for byte in &digest[..8] {
        key.extend_from_slice(format!("{byte:02x}").as_bytes());
    }
    key.extend_from_slice(b".png");
    key
}

fn intended_size(state: &GfxState, layer: &Layer) -> Option<(u32, u32)> {
    fn usable(size: SizeU32) -> Option<(u32, u32)> {
        (size.width > 1 || size.height > 1).then_some((size.width, size.height))
    }
    if let Some(size) = layer.image_size().and_then(usable) {
        return Some(size);
    }
    let mut texture = layer.texture.clone();
    for _ in 0..8 {
        let TextureRef::Snapshot(copy_id) = texture else {
            break;
        };
        let Some(copy) = state.copies().iter().rev().find(|copy| copy.id == copy_id) else {
            break;
        };
        if copy.region != yu_gfx::CopyRegion::Full {
            return None;
        }
        let CopySource::Layer(source) = &copy.source else {
            break;
        };
        let Some(source_layer) = state.layer(source) else {
            break;
        };
        if let Some(size) = source_layer.image_size().and_then(usable) {
            return Some(size);
        }
        texture = source_layer.texture.clone();
    }
    None
}

#[cfg(test)]
mod tests {
    mod matrix;

    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use yu_format::yscm::{Arg as FmtArg, Command as FmtCommand, CommandTable};
    use yu_gfx::{GfxConfig, ParamTable, Viewport};
    use yu_rt::event::{ArgValue, Domain, VmEvent};
    use yu_rt::tables::YscmTable;
    use yu_rt::value::Value;
    use yu_vfs::{Codec, MemSource};

    struct FakeSource {
        calls: Rc<RefCell<u32>>,
    }

    impl yu_render::core::SnapshotSource for FakeSource {
        fn read(&mut self, id: CopyId) -> Option<Surface> {
            *self.calls.borrow_mut() += 1;
            (id.0 == 7).then(|| Surface::new(2, 2, [1, 2, 3, 255]))
        }
    }

    struct ScreenSource {
        surface: Option<Surface>,
        calls: Rc<RefCell<u32>>,
    }

    impl yu_render::core::SnapshotSource for ScreenSource {
        fn read(&mut self, _id: CopyId) -> Option<Surface> {
            None
        }

        fn read_screen(&mut self) -> Option<Surface> {
            *self.calls.borrow_mut() += 1;
            self.surface.clone()
        }
    }

    fn command(name: &str, params: &[&str]) -> FmtCommand {
        FmtCommand {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|p| FmtArg {
                    name: (*p).into(),
                    flag: u8::from(matches!(*p, "ID" | "ID2" | "FILE")),
                    kind: 0,
                })
                .collect(),
        }
    }

    fn screen_copy_table() -> ParamTable {
        let fmt = CommandTable {
            version: 495,
            commands: vec![
                command(
                    "CG",
                    &[
                        "ID", "IDNO", "FILE", "Z", "A", "SX", "SY", "MODE", "TID", "T", "TA", "E",
                        "MID", "X", "Y", "FBX", "FBY",
                    ],
                ),
                command(
                    "CGACT",
                    &[
                        "ID",
                        "ID2",
                        "ID3",
                        "COPY",
                        "COPY2",
                        "RECTPAINT3",
                        "RECTPAINT",
                        "RECTPAINT2",
                        "SET",
                        "X",
                        "Y",
                        "X2",
                        "Y2",
                        "HORIZONTAL",
                        "VERTICAL",
                        "REVERSE",
                        "MEIDO",
                        "SAIDO",
                        "AKARUSA",
                        "ROTATION",
                        "TRANSITION",
                        "MERGE",
                        "MERGE2",
                        "SWAP2",
                        "SIZE",
                        "SIZE2",
                        "SIZE4",
                        "SX",
                        "SY",
                        "FX",
                        "FY",
                        "FX2",
                        "FY2",
                        "FSX",
                        "FSY",
                        "RESIZE",
                        "TEXT",
                        "SETSTR",
                    ],
                ),
                command("CGEND", &["ID"]),
                command(
                    "CGINFO",
                    &["ID", "COLOR", "MFILE", "SX", "SY", "E", "A", "SET", "SET2"],
                ),
            ],
            messages: Vec::new(),
            key_table: Box::new([0u8; yu_format::yscm::KEY_TABLE_BYTES]),
        };
        ParamTable::new(YscmTable::from_format(fmt).expect("synthetic yscm"))
    }

    fn slot(table: &ParamTable, cmd: &str, name: &str) -> u8 {
        table
            .params(cmd)
            .expect("command")
            .iter()
            .position(|p| p.name == name)
            .map(|i| u8::try_from(i).expect("slot"))
            .expect("param")
    }

    fn arg(table: &ParamTable, cmd: &str, name: &str, value: Value) -> ArgValue {
        ArgValue::new(slot(table, cmd, name), value)
    }

    fn call(frame: u64, name: &str, args: Vec<ArgValue>) -> VmEvent {
        VmEvent::DomainCall {
            frame,
            domain: Domain::Graphics,
            name: name.into(),
            args,
            script: None,
            pc: None,
        }
    }

    #[test]
    fn capture_blank_canvas_matches_transparent_origin_and_black_padding() {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(7, 5)));
        let mut capture = GfxCapture::new(
            patch_store(&Surface::new(1, 1, [0; 4])),
            SharedMem::new(Codec::Cp932),
        );
        for (w, h) in [(3, 3), (7, 5), (1, 4), (4, 1)] {
            gfx.consume_events(&[call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"blank".to_vec())),
                    arg(&table, "CG", "FILE", Value::Str(Vec::new())),
                    arg(&table, "CG", "Z", Value::Int(1)),
                    arg(&table, "CG", "SX", Value::Int(w)),
                    arg(&table, "CG", "SY", Value::Int(h)),
                    arg(&table, "CG", "X", Value::Int(10)),
                    arg(&table, "CG", "Y", Value::Int(20)),
                ],
            )]);
            let blank = yu_gfx::path::normalize(b"blank", None, false).path;
            let Some(yu_gfx::FrozenSurface::Fill(fill)) = gfx.layer_surface(&blank) else {
                panic!("empty files must stay compact until an edit materializes them");
            };
            assert_eq!(
                fill.canvas,
                yu_gfx::SizeU32 {
                    width: w as u32,
                    height: h as u32,
                }
            );
            assert_eq!(
                fill.covered,
                yu_gfx::SizeU32 {
                    width: 1,
                    height: 1,
                }
            );
            assert_eq!(fill.rgba, [128, 128, 128, 0]);
            assert_eq!(fill.padding, [0, 0, 0, 255]);
            let expected = |alpha: u8| {
                let mut pixels = [0, 0, 0, alpha].repeat((w * h) as usize);
                pixels[..4].copy_from_slice(&[128, 128, 128, 0]);
                pixels
            };
            let image = capture.capture(&gfx, b"blank").unwrap().unwrap();
            assert_eq!((image.width, image.height), (w as u32, h as u32));
            assert_eq!(image.rgba, expected(255));

            gfx.consume_events(&[call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"blank".to_vec())),
                    arg(&table, "CGACT", "RECTPAINT2", Value::Int(1)),
                    arg(&table, "CGACT", "SET", Value::Int(200)),
                ],
            )]);
            let image = capture.capture(&gfx, b"blank").unwrap().unwrap();
            let mut painted = expected(200);
            painted[3] = 200;
            assert_eq!(image.rgba, painted);
            let query = |x, y| {
                gfx.query_info_with(
                    "CGINFO",
                    &[
                        arg(&table, "CGINFO", "ID", Value::Str(b"blank".to_vec())),
                        arg(&table, "CGINFO", "COLOR", Value::Int(1)),
                        arg(&table, "CGINFO", "SET", Value::Int(x)),
                        arg(&table, "CGINFO", "SET2", Value::Int(y)),
                    ],
                    Some(&mut NoLookup),
                )
                .unwrap()
            };
            assert_eq!(query(0, 0), Value::Int(0x808080));
            assert_eq!(query(w - 1, h - 1), Value::Int(0));
            assert_eq!(query(10, 20), Value::Int(-1));
        }
    }

    fn page_text_frame(
        page_clear_seq: u64,
        steps: Vec<yu_rt::text::TextStep>,
    ) -> yu_rt::text::TextFrame {
        yu_rt::text::TextFrame {
            layer_id: b"page".to_vec(),
            output_mode: 1,
            page_clear_seq,
            cursor_x: 0,
            cursor_y: 0,
            click: false,
            bytes: Vec::new(),
            flags: Vec::new(),
            font: Default::default(),
            first_step: 0,
            total_steps: steps.len(),
            steps,
        }
    }

    fn page_clear_scenario() -> (GfxState, CopyId) {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
        let cg = |key, value| arg(&table, "CG", key, value);
        let act = |key, value| arg(&table, "CGACT", key, value);
        gfx.consume_events(&[
            call(
                1,
                "CG",
                vec![
                    cg("ID", Value::Str(b"page".to_vec())),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(Vec::new())),
                    cg("SX", Value::Int(3)),
                    cg("SY", Value::Int(2)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    act("ID", Value::Str(b"page".to_vec())),
                    act("RECTPAINT3", Value::Int(1)),
                    act("SET", Value::Int(0xff0c2436)),
                ],
            ),
        ]);

        gfx.apply_text_frame(&page_text_frame(0, Vec::new()));
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        assert_eq!(
            capture.capture(&gfx, b"page").unwrap().unwrap().rgba,
            PAPER.repeat(6),
            "selecting TEXT must not clear the existing image"
        );

        gfx.consume_events(&[call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(b"page".to_vec())),
                act("TEXT", Value::Int(1)),
                act("SETSTR", Value::Str(b"A".to_vec())),
            ],
        )]);
        let mut text = yu_rt::text::TextState::default();
        text.set_window(Some((100, 100)));
        text.append_text(b"B");
        text.advance_reveal(0, false, false);
        assert!(matches!(text.steps(), [yu_rt::text::TextStep::Glyph(_)]));
        gfx.apply_text_frame(&page_text_frame(0, text.steps().to_vec()));
        let before = gfx.frame();
        assert_eq!(before.text_draws.len(), 1);
        assert!(before.text_layout.is_some());

        gfx.apply_text_frame(&page_text_frame(1, vec![yu_rt::text::TextStep::PageClear]));
        gfx.consume_events(&[call(
            1,
            "CGACT",
            vec![
                act("ID", Value::Str(b"page".to_vec())),
                act("ID2", Value::Str(b"saved".to_vec())),
                act("COPY2", Value::Int(1)),
            ],
        )]);
        let saved = yu_gfx::path::normalize(b"saved", None, false).path;
        let TextureRef::Snapshot(id) = gfx.layer(&saved).unwrap().texture else {
            panic!("PageClear COPY2 must freeze the zero surface")
        };
        (gfx, id)
    }

    #[test]
    fn page_clear_zeroes_image_text_and_same_tick_save() {
        let (gfx, id) = page_clear_scenario();
        let expected = [0; 4].repeat(6);
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        assert_eq!(
            capture.capture(&gfx, b"page").unwrap().unwrap().rgba,
            expected
        );
        assert_eq!(
            capture.capture(&gfx, b"saved").unwrap().unwrap().rgba,
            expected
        );
        let frame = gfx.frame();
        assert!(frame.text_draws.is_empty() && frame.text_layout.is_none());
        assert!(gfx.images().is_empty() && gfx.copies().is_empty());
        let mut renderer = SoftRenderer::new(glyph_store());
        renderer.render_frame(&frame);
        assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn page_clear_zeroes_image_text_and_same_tick_save_gpu() {
        let (gfx, id) = page_clear_scenario();
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(glyph_store()).unwrap();
        renderer.render_frame_streaming(&gfx.frame()).unwrap();
        assert_eq!(renderer.read_snapshot(id).unwrap().rgba, [0; 4].repeat(6));
    }

    fn ea_canvas(table: &ParamTable, id: &[u8]) -> VmEvent {
        call(
            1,
            "CG",
            vec![
                arg(table, "CG", "ID", Value::Str(id.to_vec())),
                arg(table, "CG", "Z", Value::Int(0)),
                arg(table, "CG", "FILE", Value::Str(Vec::new())),
                arg(table, "CG", "SX", Value::Int(3)),
                arg(table, "CG", "SY", Value::Int(2)),
            ],
        )
    }

    fn ea_group(table: &ParamTable, id: &[u8]) -> VmEvent {
        call(
            1,
            "CG",
            vec![
                arg(table, "CG", "ID", Value::Str(id.to_vec())),
                arg(table, "CG", "Z", Value::Int(0)),
                arg(table, "CG", "SX", Value::Int(3)),
                arg(table, "CG", "SY", Value::Int(2)),
            ],
        )
    }

    fn ea_query(gfx: &GfxState, table: &ParamTable, id: &[u8], key: &str) -> i64 {
        match gfx
            .query_info(
                "CGINFO",
                &[
                    arg(table, "CGINFO", "ID", Value::Str(id.to_vec())),
                    arg(table, "CGINFO", key, Value::Int(1)),
                ],
            )
            .unwrap()
        {
            Value::Int(value) => value,
            other => panic!("CGINFO[{key}] returned {other:?}"),
        }
    }

    #[test]
    fn ea_defers_normal_operations_until_frame_end() {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
        gfx.consume_events(&[ea_canvas(&table, b"page")]);
        gfx.consume_events(&[call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"page".to_vec())),
                arg(&table, "CG", "E", Value::Int(0)),
                arg(&table, "CG", "A", Value::Int(128)),
            ],
        )]);
        gfx.consume_events(&[call(
            1,
            "CGACT",
            vec![
                arg(&table, "CGACT", "ID", Value::Str(b"page".to_vec())),
                arg(&table, "CGACT", "RECTPAINT2", Value::Int(1)),
                arg(&table, "CGACT", "SET", Value::Int(64)),
            ],
        )]);
        assert_eq!(ea_query(&gfx, &table, b"page", "E"), 1);
        assert_eq!(ea_query(&gfx, &table, b"page", "A"), 256);
        let page = yu_gfx::path::normalize(b"page", None, false).path;
        let layer = gfx.layer(&page).unwrap();
        assert!(layer.pending_visible_dirty && layer.pending_alpha_dirty);
        assert_eq!((layer.pending_visible, layer.pending_alpha), (false, 128));

        gfx.consume_events(&[VmEvent::FrameEnd { frame: 1 }]);
        assert_eq!(ea_query(&gfx, &table, b"page", "E"), 0);
        assert_eq!(ea_query(&gfx, &table, b"page", "A"), 128);
        let layer = gfx.layer(&page).unwrap();
        assert!(!layer.pending_visible_dirty && !layer.pending_alpha_dirty);
        assert_eq!((layer.pending_visible, layer.pending_alpha), (false, 128));
    }

    #[test]
    fn group_operations_flush_all_pending_ea() {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
        gfx.consume_events(&[
            ea_canvas(&table, b"page"),
            ea_group(&table, b"panel/"),
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"page".to_vec())),
                    arg(&table, "CG", "E", Value::Int(0)),
                    arg(&table, "CG", "A", Value::Int(64)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![arg(&table, "CGACT", "ID", Value::Str(b"panel/".to_vec()))],
            ),
        ]);
        assert_eq!(ea_query(&gfx, &table, b"page", "E"), 0);
        assert_eq!(ea_query(&gfx, &table, b"page", "A"), 64);

        gfx.consume_events(&[
            call(
                2,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"page".to_vec())),
                    arg(&table, "CG", "E", Value::Int(1)),
                    arg(&table, "CG", "A", Value::Int(32)),
                ],
            ),
            call(
                2,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"panel/".to_vec())),
                    arg(&table, "CG", "SX", Value::Int(4)),
                ],
            ),
        ]);
        assert_eq!(ea_query(&gfx, &table, b"page", "E"), 1);
        assert_eq!(ea_query(&gfx, &table, b"page", "A"), 32);
    }

    #[test]
    fn copy_preserves_target_pending_visibility_and_copies_pending_alpha() {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
        gfx.consume_events(&[
            ea_canvas(&table, b"source"),
            ea_canvas(&table, b"target"),
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"source".to_vec())),
                    arg(&table, "CG", "E", Value::Int(1)),
                    arg(&table, "CG", "A", Value::Int(100)),
                ],
            ),
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"target".to_vec())),
                    arg(&table, "CG", "E", Value::Int(0)),
                    arg(&table, "CG", "A", Value::Int(20)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"source".to_vec())),
                    arg(&table, "CGACT", "ID2", Value::Str(b"target".to_vec())),
                    arg(&table, "CGACT", "COPY", Value::Int(1)),
                ],
            ),
        ]);
        let target = yu_gfx::path::normalize(b"target", None, false).path;
        let layer = gfx.layer(&target).unwrap();
        assert_eq!((layer.visible, layer.alpha), (true, 256));
        assert_eq!(
            (layer.pending_visible, layer.pending_visible_dirty),
            (false, true)
        );
        assert_eq!(
            (layer.pending_alpha, layer.pending_alpha_dirty),
            (100, true)
        );
    }

    #[test]
    fn fast_cg_relative_alpha_uses_live_value_for_every_write() {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
        gfx.consume_events(&[ea_canvas(&table, b"page")]);
        gfx.apply_cg_parts(
            b"page",
            None,
            &[arg(&table, "CG", "A", Value::Int(200))],
            1,
            None,
            None,
        );
        gfx.consume_events(&[VmEvent::FrameEnd { frame: 1 }]);
        let mut relative = arg(&table, "CG", "A", Value::Int(30));
        relative.offset = true;
        for _ in 0..2 {
            gfx.apply_cg_parts(b"page", None, &[relative.clone()], 2, None, None);
        }
        let page = yu_gfx::path::normalize(b"page", None, false).path;
        let layer = gfx.layer(&page).unwrap();
        assert_eq!(layer.alpha, 200);
        assert_eq!(
            (layer.pending_alpha, layer.pending_alpha_dirty),
            (230, true)
        );
    }

    #[test]
    fn cgact_size_wins_regardless_of_parameter_order() {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 4)));
        gfx.consume_events(&[
            ea_canvas(&table, b"page"),
            call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"page".to_vec())),
                    arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                    arg(&table, "CGACT", "SET", Value::Int(0xff0c2436)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"page".to_vec())),
                    arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                    arg(&table, "CGACT", "MEIDO", Value::Int(1)),
                    arg(&table, "CGACT", "SIZE", Value::Int(1)),
                    arg(&table, "CGACT", "SX", Value::Int(4)),
                    arg(&table, "CGACT", "SY", Value::Int(4)),
                    arg(&table, "CGACT", "SET", Value::Int(0xff000000)),
                ],
            ),
        ]);
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        let image = capture.capture(&gfx, b"page").unwrap().unwrap();
        assert_eq!((image.width, image.height), (4, 4));
        assert_eq!(image.rgba, PAPER.repeat(16));
        assert!(!gfx
            .diagnostics()
            .iter()
            .any(|diag| diag.severity == "Unimplemented"));
    }

    #[test]
    fn cgact_meido_wins_over_rectpaint() {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
        gfx.consume_events(&[
            ea_canvas(&table, b"page"),
            call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"page".to_vec())),
                    arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                    arg(&table, "CGACT", "MEIDO", Value::Int(1)),
                    arg(&table, "CGACT", "SET", Value::Int(0)),
                ],
            ),
        ]);
        assert!(gfx.images().len() <= 1);
        assert!(gfx
            .images()
            .iter()
            .all(|op| op.action == yu_gfx::ImageAction::Other("meido")));
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        let image = capture.capture(&gfx, b"page").unwrap().unwrap();
        let mut expected = [0, 0, 0, 255].repeat(6);
        expected[..4].copy_from_slice(&[0, 0, 0, 0]);
        assert_eq!(image.rgba, expected);
    }

    /// A pixel operation whose source asset is not resident yet waits in the image log; once the
    /// asset is published, the next frame start runs it through the same command path
    /// (RENDER-2.0.md §3: the Surface Runtime is the only authority over pixel operations),
    /// pixel-identical to the command-time result, and the log no longer holds it. An operation
    /// whose source never arrives keeps its place and keeps blocking the later operations on
    /// its target.
    #[test]
    fn deferred_image_ops_execute_when_their_asset_arrives() {
        let table = screen_copy_table();
        let pixels: Vec<u8> = (0..4u8).flat_map(|n| [n * 3, n * 5, n * 7, 255]).collect();
        let cg = |key, value| arg(&table, "CG", key, value);
        let act = |key, value| arg(&table, "CGACT", key, value);
        let id = |name: &[u8]| Value::Str(name.to_vec());
        let setup = |gfx: &mut GfxState, frame: u64| {
            gfx.consume_events(&[
                VmEvent::FrameStart { frame },
                call(
                    1,
                    "CG",
                    vec![
                        cg("ID", id(b"late")),
                        cg("Z", Value::Int(0)),
                        cg("FILE", id(b"late.png")),
                    ],
                ),
                call(
                    1,
                    "CG",
                    vec![
                        cg("ID", id(b"never")),
                        cg("Z", Value::Int(0)),
                        cg("FILE", id(b"never.png")),
                    ],
                ),
                call(
                    1,
                    "CG",
                    vec![
                        cg("ID", id(b"scaled")),
                        cg("Z", Value::Int(0)),
                        cg("FILE", Value::Str(Vec::new())),
                        cg("SX", Value::Int(1)),
                        cg("SY", Value::Int(1)),
                    ],
                ),
                call(
                    1,
                    "CG",
                    vec![
                        cg("ID", id(b"blocked")),
                        cg("Z", Value::Int(0)),
                        cg("FILE", Value::Str(Vec::new())),
                        cg("SX", Value::Int(1)),
                        cg("SY", Value::Int(1)),
                    ],
                ),
                call(
                    1,
                    "CGACT",
                    vec![
                        act("ID", id(b"late")),
                        act("ID2", id(b"scaled")),
                        act("SIZE", Value::Int(1)),
                        act("SX", Value::Int(4)),
                        act("SY", Value::Int(4)),
                    ],
                ),
                call(
                    1,
                    "CGACT",
                    vec![
                        act("ID", id(b"never")),
                        act("ID2", id(b"blocked")),
                        act("SIZE", Value::Int(1)),
                        act("SX", Value::Int(4)),
                        act("SY", Value::Int(4)),
                    ],
                ),
                call(
                    1,
                    "CGACT",
                    vec![
                        act("ID", id(b"blocked")),
                        act("RECTPAINT3", Value::Int(1)),
                        act("SET", Value::Int(0xff102030)),
                    ],
                ),
            ]);
        };
        // The reference: the same commands with every asset resident execute at command time.
        let mut reference = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        reference.insert_rgba(b"late.png", 2, 2, pixels.clone());
        reference.insert_rgba(b"never.png", 2, 2, pixels.clone());
        let mut ready = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(8, 8)));
        ready.set_resident_assets(reference.resident_assets());
        ready.set_asset_size(
            b"late.png",
            SizeU32 {
                width: 2,
                height: 2,
            },
        );
        ready.set_asset_size(
            b"never.png",
            SizeU32 {
                width: 2,
                height: 2,
            },
        );
        setup(&mut ready, 1);
        assert!(
            ready.images().is_empty(),
            "every operation baked at command time"
        );
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        let expected = capture.capture(&ready, b"scaled").unwrap().unwrap();

        let mut store = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(8, 8)));
        gfx.set_resident_assets(store.resident_assets());
        setup(&mut gfx, 1);
        assert_eq!(
            gfx.images().len(),
            3,
            "all three operations wait for pixels"
        );
        assert!(matches!(
            gfx.layer(&yu_gfx::path::normalize(b"scaled", None, false).path)
                .unwrap()
                .texture,
            yu_gfx::TextureRef::SolidBlack1x1
        ));

        // Only `late.png` arrives: its operation runs, the other two keep their order and place.
        store.insert_rgba(b"late.png", 2, 2, pixels.clone());
        gfx.set_asset_size(
            b"late.png",
            SizeU32 {
                width: 2,
                height: 2,
            },
        );
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 2 },
            VmEvent::FrameEnd { frame: 2 },
        ]);
        let waiting = gfx.images();
        assert_eq!(waiting.len(), 2);
        assert_eq!(
            waiting[0].source,
            yu_gfx::path::normalize(b"never", None, false).path
        );
        assert!(waiting[0].action.is_scale());
        assert_eq!(waiting[1].action, yu_gfx::ImageAction::RectPaint3);
        assert_eq!(
            waiting[1].source,
            yu_gfx::path::normalize(b"blocked", None, false).path
        );
        let got = capture.capture(&gfx, b"scaled").unwrap().unwrap();
        assert_eq!((got.width, got.height), (expected.width, expected.height));
        assert_eq!(
            got.rgba, expected.rgba,
            "the retried operation is the command-time result"
        );
        assert!(matches!(
            gfx.layer(&yu_gfx::path::normalize(b"blocked", None, false).path)
                .unwrap()
                .texture,
            yu_gfx::TextureRef::SolidBlack1x1
        ));

        // The last asset arrives: the remaining chain runs in order.
        store.insert_rgba(b"never.png", 2, 2, pixels.clone());
        gfx.set_asset_size(
            b"never.png",
            SizeU32 {
                width: 2,
                height: 2,
            },
        );
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 3 },
            VmEvent::FrameEnd { frame: 3 },
        ]);
        assert!(gfx.images().is_empty());
        let got = capture.capture(&gfx, b"blocked").unwrap().unwrap();
        let want = capture.capture(&ready, b"blocked").unwrap().unwrap();
        assert_eq!(got.rgba, want.rgba);
    }

    #[test]
    fn normal_runtime_prefetch_retries_deferred_image_op_without_preload() {
        let source = SharedMem::new(Codec::Cp932);
        let mut tuning = yu_render::core::RenderTuning::default();
        tuning.prefetch = true;
        let mut store = TextureStore::new_with_tuning(
            Box::new(source.clone()),
            Codec::Cp932,
            vec![yu_gfx::ImageFormat::Png],
            tuning,
        );
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 4)));
        gfx.set_resident_assets(store.resident_assets());
        let cg = |key, value| arg(&table, "CG", key, value);
        let act = |key, value| arg(&table, "CGACT", key, value);
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 1 },
            call(
                1,
                "CG",
                vec![
                    cg("ID", Value::Str(b"late".to_vec())),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(b"late.png".to_vec())),
                ],
            ),
            call(
                1,
                "CG",
                vec![
                    cg("ID", Value::Str(b"scaled".to_vec())),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(Vec::new())),
                    cg("SX", Value::Int(1)),
                    cg("SY", Value::Int(1)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    act("ID", Value::Str(b"late".to_vec())),
                    act("ID2", Value::Str(b"scaled".to_vec())),
                    act("SIZE", Value::Int(1)),
                    act("SX", Value::Int(2)),
                    act("SY", Value::Int(2)),
                ],
            ),
        ]);
        assert_eq!(gfx.images().len(), 1);
        source
            .insert(
                b"late.png",
                png::png_bytes(&Surface::new(2, 2, [0, 255, 0, 255])).unwrap(),
            )
            .unwrap();
        store.begin_frame();
        assert_eq!(store.prefetch_request(&[b"late.png".to_vec()]), 1);
        loop {
            store.begin_frame();
            if store.prefetch_stats().4 == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        store.resolve(b"late.png").expect("promoted asset");
        gfx.set_asset_size(
            b"late.png",
            SizeU32 {
                width: 2,
                height: 2,
            },
        );
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 2 },
            VmEvent::FrameEnd { frame: 2 },
        ]);
        assert!(
            gfx.images().is_empty(),
            "deferred op ran after asset arrived"
        );
        let scaled = gfx
            .layer_surface(&yu_gfx::path::normalize(b"scaled", None, false).path)
            .expect("scaled surface");
        assert_eq!(
            scaled.size(),
            SizeU32 {
                width: 2,
                height: 2
            }
        );
        assert_eq!(scaled.pixel(0, 0), Some([0, 255, 0, 255]));
    }

    #[test]
    fn normal_runtime_prefetch_missing_asset_recovery_without_preload() {
        let source = SharedMem::new(Codec::Cp932);
        let mut tuning = yu_render::core::RenderTuning::default();
        tuning.prefetch = true;
        let mut store = TextureStore::new_with_tuning(
            Box::new(source.clone()),
            Codec::Cp932,
            vec![yu_gfx::ImageFormat::Png],
            tuning,
        );
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 4)));
        gfx.set_resident_assets(store.resident_assets());
        let cg = |key, value| arg(&table, "CG", key, value);
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 1 },
            call(
                1,
                "CG",
                vec![
                    cg("ID", Value::Str(b"late".to_vec())),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(b"late.png".to_vec())),
                ],
            ),
        ]);
        let id = yu_gfx::path::normalize(b"late", None, false).path;
        assert!(store.resolve(b"late.png").is_err());
        let fallback = gfx.layer_surface(&id).expect("missing asset fallback");
        assert_eq!(
            fallback.size(),
            SizeU32 {
                width: 1,
                height: 1
            }
        );
        assert_eq!(fallback.pixel(0, 0), Some([128, 128, 128, 0]));
        source
            .insert(
                b"late.png",
                png::png_bytes(&Surface::new(2, 2, [255, 0, 0, 255])).unwrap(),
            )
            .unwrap();
        store.begin_frame();
        assert_eq!(store.prefetch_request(&[b"late.png".to_vec()]), 1);
        loop {
            store.begin_frame();
            if store.prefetch_stats().4 == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        store.resolve(b"late.png").expect("promoted asset");
        gfx.set_asset_size(
            b"late.png",
            SizeU32 {
                width: 2,
                height: 2,
            },
        );
        let recovered = gfx.layer_surface(&id).expect("recovered asset");
        assert_eq!(
            recovered.size(),
            SizeU32 {
                width: 2,
                height: 2
            }
        );
        assert_eq!(recovered.pixel(0, 0), Some([255, 0, 0, 255]));
    }

    #[test]
    fn rectpaint_coordinates_clamp_to_last_source_pixel() {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(2, 2)));
        gfx.consume_events(&[
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"page".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(Vec::new())),
                    arg(&table, "CG", "SX", Value::Int(2)),
                    arg(&table, "CG", "SY", Value::Int(2)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"page".to_vec())),
                    arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                    arg(&table, "CGACT", "SET", Value::Int(0xff0c2436)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"page".to_vec())),
                    arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                    arg(&table, "CGACT", "X", Value::Int(-5)),
                    arg(&table, "CGACT", "Y", Value::Int(99)),
                    arg(&table, "CGACT", "X2", Value::Int(-7)),
                    arg(&table, "CGACT", "Y2", Value::Int(88)),
                    arg(&table, "CGACT", "SET", Value::Int(0xff462878)),
                ],
            ),
        ]);
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        assert_eq!(
            capture.capture(&gfx, b"page").unwrap().unwrap().rgba,
            [PAPER, PAPER, OTHER, PAPER].concat()
        );
    }

    fn frozen_group_versions(
        kind: &str,
        visible: bool,
    ) -> (CompositorFrame, [(CopyId, Vec<u8>); 3]) {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(5, 4)));
        let cg = |key, value| arg(&table, "CG", key, value);
        let act = |key, value| arg(&table, "CGACT", key, value);
        let layer = |id: &[u8], x, y, z, enabled: bool| {
            let group = id.ends_with(b"/");
            let mut args = vec![
                cg("ID", Value::Str(id.to_vec())),
                cg("E", Value::Int(i64::from(enabled))),
                cg("X", Value::Int(x)),
                cg("Y", Value::Int(y)),
                cg("Z", Value::Int(z)),
                cg("SX", Value::Int(if group { 3 } else { 2 })),
                cg("SY", Value::Int(2)),
            ];
            if !group {
                args.push(cg("FILE", Value::Str(vec![])));
            }
            call(1, "CG", args)
        };
        let paint = |id: &[u8], color| {
            call(
                1,
                "CGACT",
                vec![
                    act("ID", Value::Str(id.to_vec())),
                    act("RECTPAINT3", Value::Int(1)),
                    act("SET", Value::Int(color)),
                ],
            )
        };
        let copy = |dst: &[u8]| {
            call(
                1,
                "CGACT",
                vec![
                    act("ID", Value::Str(b"panel/".to_vec())),
                    act("ID2", Value::Str(dst.to_vec())),
                    act(kind, Value::Int(1)),
                ],
            )
        };
        let remove = |id: &[u8]| {
            call(
                1,
                "CGEND",
                vec![arg(&table, "CGEND", "ID", Value::Str(id.to_vec()))],
            )
        };
        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];
        let green = [0, 255, 0, 255];
        let clear = [0; 4];
        let first = [red, blue, blue, red, red, clear].concat();
        let second = [green, green, clear, green, green, clear].concat();
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 1 },
            layer(b"panel/", 1, 1, 0, visible),
            layer(b"panel/top", 1, -1, 2, true),
            paint(b"panel/top", 0xff0000ff),
            layer(b"panel/base", 0, 0, 1, true),
            paint(b"panel/base", 0xffff0000),
            layer(b"panel/hidden", 0, 0, 3, false),
            paint(b"panel/hidden", 0xffffffff),
            copy(b"first"),
            call(
                1,
                "CGACT",
                vec![
                    act("ID", Value::Str(b"panel/".to_vec())),
                    act("ID2", Value::Str(b"crop".to_vec())),
                    act(kind, Value::Int(1)),
                    act("X", Value::Int(1)),
                    act("X2", Value::Int(2)),
                ],
            ),
            paint(b"panel/base", 0xff00ff00),
            remove(b"panel/top"),
            copy(b"second"),
            remove(b"panel/"),
            layer(b"panel/", 0, 0, 0, true),
            layer(b"panel/base", 0, 0, 1, true),
            paint(b"panel/base", 0xffffffff),
        ]);
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        let mut check = |name: &[u8], expected: Vec<u8>| {
            let layer = gfx
                .layer(&yu_gfx::path::normalize(name, None, false).path)
                .unwrap();
            let TextureRef::Snapshot(id) = layer.texture else {
                panic!("missing group snapshot")
            };
            assert_eq!(layer.transform.x, if kind == "COPY" { 1.0 } else { 0.0 });
            let image = capture
                .capture(&gfx, name)
                .unwrap()
                .expect("group pixels before render");
            assert_eq!(
                (image.width, image.height),
                (if name == b"crop" { 2 } else { 3 }, 2)
            );
            assert_eq!(image.rgba, expected);
            (id, expected)
        };
        let versions = [
            check(b"first", first),
            check(b"second", second),
            // The 2x2 crop composes on its own: the base's clipped single column runs scalar
            // (alpha stays 0), the top's full 2x2 row is an MMX pair.
            check(b"crop", [blue, blue, red, clear].concat()),
        ];
        assert!(gfx.copies().is_empty() && gfx.images().is_empty());
        gfx.consume_events(&[
            VmEvent::FrameEnd { frame: 1 },
            VmEvent::FrameStart { frame: 2 },
            VmEvent::FrameEnd { frame: 2 },
        ]);
        (gfx.frame(), versions)
    }

    #[test]
    fn filled_group_copy_soft_and_save() {
        for kind in ["COPY", "COPY2"] {
            for visible in [true, false] {
                let (frame, versions) = frozen_group_versions(kind, visible);
                let mut renderer = SoftRenderer::new(glyph_store());
                renderer.render_frame(&frame);
                for (id, expected) in versions {
                    assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
                }
            }
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn filled_group_copy_gpu() {
        for kind in ["COPY", "COPY2"] {
            for visible in [true, false] {
                let (frame, versions) = frozen_group_versions(kind, visible);
                let mut renderer = yu_render::wgpu::WgpuRenderer::new(glyph_store()).unwrap();
                renderer.set_defer_snapshots(false);
                renderer.render_frame_streaming(&frame).unwrap();
                for (id, expected) in versions {
                    assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
                }
            }
        }
    }

    fn painted_canvas() -> (GfxState, [CopyId; 3]) {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
        let act = |key, value| arg(&table, "CGACT", key, value);
        let paint = |kind, color| {
            call(
                1,
                "CGACT",
                vec![
                    act("ID", Value::Str(b"canvas".to_vec())),
                    act(kind, Value::Int(1)),
                    act("SET", Value::Int(color)),
                ],
            )
        };
        let copy = |source: &[u8], dest: &[u8], kind, x| {
            call(
                1,
                "CGACT",
                vec![
                    act("ID", Value::Str(source.to_vec())),
                    act("ID2", Value::Str(dest.to_vec())),
                    act(kind, Value::Int(1)),
                    act("X", Value::Int(x)),
                ],
            )
        };
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 1 },
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"canvas".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(Vec::new())),
                    arg(&table, "CG", "SX", Value::Int(3)),
                    arg(&table, "CG", "SY", Value::Int(2)),
                ],
            ),
            paint("RECTPAINT", 0xaa1020),
            paint("RECTPAINT2", 128),
            copy(b"canvas", b"all", "COPY", 0),
            copy(b"all", b"part", "COPY2", 1),
            copy(b"part", b"last", "COPY2", 1),
            paint("RECTPAINT3", 0xff0080ff),
            VmEvent::FrameEnd { frame: 1 },
        ]);
        assert!(
            gfx.images().is_empty() && gfx.copies().is_empty(),
            "solid canvas replay"
        );
        let ids = [b"all".as_slice(), b"part", b"last"].map(|key| {
            let layer = gfx
                .layer(&yu_gfx::path::normalize(key, None, false).path)
                .unwrap();
            let TextureRef::Snapshot(id) = layer.texture else {
                panic!("missing snapshot")
            };
            id
        });
        (gfx, ids)
    }

    fn canvas_expected() -> [Vec<u8>; 3] {
        let px = [170, 16, 32, 128];
        [px.repeat(6), px.repeat(4), px.repeat(2)]
    }

    #[test]
    fn solid_canvas_capture_and_soft_pixels() {
        let (gfx, ids) = painted_canvas();
        let mut capture = GfxCapture::new(
            patch_store(&Surface::new(1, 1, [0; 4])),
            SharedMem::new(Codec::Cp932),
        );
        let source = capture.capture(&gfx, b"canvas").unwrap().unwrap();
        assert_eq!(source.rgba, [0, 128, 255, 255].repeat(6));
        let mut renderer = SoftRenderer::new(TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            vec![],
        ));
        renderer.render_frame(&gfx.frame());
        for (((name, id), size), expected) in [b"all".as_slice(), b"part", b"last"]
            .into_iter()
            .zip(ids)
            .zip([(3, 2), (2, 2), (1, 2)])
            .zip(canvas_expected())
        {
            let image = capture.capture(&gfx, name).unwrap().unwrap();
            assert_eq!((image.width, image.height), size);
            assert_eq!(image.rgba, expected);
            assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn solid_canvas_gpu_pixels() {
        let (gfx, ids) = painted_canvas();
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            vec![],
        ))
        .unwrap();
        let frame = gfx.frame();
        for _ in 0..2 {
            renderer.render_frame_streaming(&frame).unwrap();
            for (id, expected) in ids.into_iter().zip(canvas_expected()) {
                assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
            }
        }
        assert_eq!(renderer.surface_stats().created, 0);
    }

    fn same_frame_copies(recreate: bool) -> (GfxState, [CopyId; 2]) {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 2)));
        let source = |cmd| arg(&table, cmd, "ID", Value::Str(b"source".to_vec()));
        let create = || {
            call(
                1,
                "CG",
                vec![
                    source("CG"),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(Vec::new())),
                ],
            )
        };
        let paint = |color| {
            call(
                1,
                "CGACT",
                vec![
                    source("CGACT"),
                    arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                    arg(&table, "CGACT", "SET", Value::Int(color)),
                ],
            )
        };
        let copy = |kind, dest: &[u8]| {
            call(
                1,
                "CGACT",
                vec![
                    source("CGACT"),
                    arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                    arg(&table, "CGACT", kind, Value::Int(1)),
                ],
            )
        };
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 1 },
            create(),
            paint(0xffff0000),
            copy("COPY", b"red"),
            paint(0xff0000ff),
            copy("COPY2", b"blue"),
        ]);
        if recreate {
            gfx.consume_events(&[
                call(1, "CGEND", vec![source("CGEND")]),
                create(),
                paint(0xff00ff00),
            ]);
        }
        gfx.consume_events(&[VmEvent::FrameEnd { frame: 1 }]);
        let ids = [b"red".as_slice(), b"blue"].map(|id| {
            let layer = gfx
                .layer(&yu_gfx::path::normalize(id, None, false).path)
                .unwrap();
            let TextureRef::Snapshot(id) = layer.texture else {
                panic!("expected COPY snapshot")
            };
            id
        });
        (gfx, ids)
    }

    #[test]
    fn same_frame_copy_freezes_each_paint_for_save_before_render() {
        let (gfx, _) = same_frame_copies(true);
        let store = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        let mut capture = GfxCapture::new(store, SharedMem::new(Codec::Cp932));
        for (id, expected) in [
            (b"red".as_slice(), [255, 0, 0, 255]),
            (b"blue", [0, 0, 255, 255]),
            (b"source", [0, 255, 0, 255]),
        ] {
            let image = capture.capture(&gfx, id).unwrap().unwrap();
            assert_eq!(image.rgba, expected, "SAVE ID={id:?}");
        }
        assert!(gfx.images().is_empty(), "solid fills must not be replayed");
        assert!(
            gfx.copies().is_empty(),
            "frozen surfaces must bypass the COPY log"
        );
        assert!(gfx
            .frame()
            .passes
            .iter()
            .flat_map(|pass| &pass.ops)
            .all(|op| !matches!(op, Op::Copy(_))));
    }

    #[test]
    fn frozen_copy_chain_survives_self_copy_and_releases_dead_versions() {
        let (mut gfx, [red, blue]) = same_frame_copies(false);
        let first = gfx.frame();
        let table = screen_copy_table();
        let copy = |src: &[u8], dest: &[u8], x| {
            call(
                2,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(src.to_vec())),
                    arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                    arg(&table, "CGACT", "COPY2", Value::Int(1)),
                    arg(&table, "CGACT", "X", Value::Int(x)),
                ],
            )
        };
        let end = |frame, name: &[u8]| {
            call(
                frame,
                "CGEND",
                vec![arg(&table, "CGEND", "ID", Value::Str(name.to_vec()))],
            )
        };
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 2 },
            copy(b"red", b"red", 0),
            copy(b"red", b"child", 0),
            copy(b"blue", b"blank", 1),
            end(2, b"red"),
            end(2, b"blue"),
            end(2, b"source"),
            VmEvent::FrameEnd { frame: 2 },
        ]);
        let second = gfx.frame();
        assert!(gfx.copies().is_empty());
        assert_eq!(second.frozen_pixels.len(), 2);
        assert_eq!(gfx.frozen_surface(red), None);
        assert_eq!(gfx.frozen_surface(blue), None);
        assert_eq!(
            Surface::from_frozen(&first.frozen_pixels[&red]).rgba,
            [255, 0, 0, 255]
        );
        assert_eq!(
            Surface::from_frozen(&first.frozen_pixels[&blue]).rgba,
            [0, 0, 255, 255]
        );
        let pixel = |name| {
            gfx.layer_fill(&yu_gfx::path::normalize(name, None, false).path)
                .map(|fill| fill.rgba)
        };
        assert_eq!(pixel(b"child"), Some([255, 0, 0, 255]));
        assert_eq!(pixel(b"blank"), Some([0, 0, 255, 255]));
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 3 },
            call(
                3,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"child".to_vec())),
                    arg(&table, "CGACT", "ID2", Value::Str(b"blank".to_vec())),
                    arg(&table, "CGACT", "SWAP2", Value::Int(1)),
                ],
            ),
            VmEvent::FrameEnd { frame: 3 },
        ]);
        assert_eq!(
            gfx.layer_fill(&yu_gfx::path::normalize(b"blank", None, false).path)
                .map(|fill| fill.rgba),
            Some([255, 0, 0, 255])
        );
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 4 },
            end(4, b"child"),
            end(4, b"blank"),
            VmEvent::FrameEnd { frame: 4 },
        ]);
        assert!(gfx.frame().frozen_pixels.is_empty());
        assert_eq!(gfx.snapshot_meta_len(), (0, 0));
    }

    #[test]
    fn same_frame_copy_freezes_each_paint_soft() {
        for recreate in [false, true] {
            let (gfx, [red, blue]) = same_frame_copies(recreate);
            let frame = gfx.frame();
            let mut renderer = SoftRenderer::new(TextureStore::new(
                Box::new(MemSource::new(Codec::Cp932)),
                Codec::Cp932,
                vec![],
            ));
            renderer.render_frame(&frame);
            assert_eq!(
                renderer.snapshot_surface(red).unwrap().rgba,
                [255, 0, 0, 255],
                "red, recreate={recreate}"
            );
            assert_eq!(
                renderer.snapshot_surface(blue).unwrap().rgba,
                [0, 0, 255, 255],
                "blue, recreate={recreate}"
            );
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn same_frame_copy_freezes_each_paint_gpu() {
        for recreate in [false, true] {
            let (gfx, [red, blue]) = same_frame_copies(recreate);
            let frame = gfx.frame();
            let mut renderer = yu_render::wgpu::WgpuRenderer::new(TextureStore::new(
                Box::new(MemSource::new(Codec::Cp932)),
                Codec::Cp932,
                vec![],
            ))
            .unwrap();
            renderer.render_frame_streaming(&frame).unwrap();
            assert_eq!(
                renderer.read_snapshot(red).unwrap().rgba,
                [255, 0, 0, 255],
                "red, recreate={recreate}"
            );
            assert_eq!(
                renderer.read_snapshot(blue).unwrap().rgba,
                [0, 0, 255, 255],
                "blue, recreate={recreate}"
            );
        }
    }

    fn replace_before_render(store: &mut TextureStore) -> (GfxState, [CopyId; 2]) {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(2, 1)));
        let layer = |key: &[u8]| yu_gfx::path::normalize(key, None, false).path;
        gfx.set_resident_assets(store.resident_assets());
        gfx.set_layer_asset(
            &layer(b"src"),
            b"patch".to_vec(),
            SizeU32 {
                width: 2,
                height: 1,
            },
        );
        let copy = |dest: &[u8], kind| {
            call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"src".to_vec())),
                    arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                    arg(&table, "CGACT", kind, Value::Int(1)),
                ],
            )
        };
        store.insert_rgba(b"patch", 2, 1, INK.repeat(2));
        gfx.consume_events(&[VmEvent::FrameStart { frame: 1 }, copy(b"old", "COPY")]);
        assert!(store.insert_rgba(b"patch", 2, 1, PAPER.repeat(2)).is_none());
        gfx.consume_events(&[
            copy(b"new", "COPY2"),
            call(
                1,
                "CGEND",
                vec![arg(&table, "CGEND", "ID", Value::Str(b"src".to_vec()))],
            ),
            VmEvent::FrameEnd { frame: 1 },
        ]);
        let ids = [b"old", b"new"].map(|key| {
            let TextureRef::Snapshot(id) = gfx.layer(&layer(key)).unwrap().texture else {
                panic!("snapshot")
            };
            id
        });
        (gfx, ids)
    }

    struct NoLookup;
    impl yu_gfx::TextureSampler for NoLookup {
        fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
            panic!("live size lookup")
        }
        fn sample(&mut self, _: &TextureRef, _: i64, _: i64) -> Option<[u8; 4]> {
            panic!("live pixel lookup")
        }
    }

    #[test]
    fn resident_copy_before_render_info() {
        let table = screen_copy_table();
        let (gfx, _) = replace_before_render(&mut glyph_store());
        let query = |name| {
            gfx.query_info_with(
                "CGINFO",
                &[
                    arg(&table, "CGINFO", "ID", Value::Str(b"old".to_vec())),
                    arg(&table, "CGINFO", name, Value::Int(1)),
                ],
                Some(&mut NoLookup),
            )
            .unwrap()
        };
        assert_eq!(query("MFILE"), Value::Str(b"patch".to_vec()));
        assert_eq!(query("COLOR"), Value::Int(0xdcb428));
    }

    #[test]
    fn resident_copy_before_render_soft_and_save() {
        let mut store = glyph_store();
        let (gfx, ids) = replace_before_render(&mut store);
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        let mut renderer = SoftRenderer::new(store);
        renderer.render_frame(&gfx.frame());
        for ((id, key), color) in ids.into_iter().zip([b"old", b"new"]).zip([INK, PAPER]) {
            assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, color.repeat(2));
            assert_eq!(
                capture.capture(&gfx, key).unwrap().unwrap().rgba,
                color.repeat(2)
            );
        }
        assert!(gfx.copies().is_empty());
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn resident_copy_before_render_gpu() {
        let mut store = glyph_store();
        let (gfx, ids) = replace_before_render(&mut store);
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(store).unwrap();
        renderer.render_frame_streaming(&gfx.frame()).unwrap();
        for (id, color) in ids.into_iter().zip([INK, PAPER]) {
            assert_eq!(renderer.read_snapshot(id).unwrap().rgba, color.repeat(2));
        }
    }

    fn resident_crop_chain(store: &mut TextureStore) -> (GfxState, [CopyId; 3]) {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
        gfx.set_resident_assets(store.resident_assets());
        let layer = |key: &[u8]| yu_gfx::path::normalize(key, None, false).path;
        store.insert_rgba(
            b"patch",
            3,
            2,
            [PAPER, INK, OTHER, OTHER, PAPER, INK].concat(),
        );
        gfx.set_layer_asset(
            &layer(b"src"),
            b"patch".to_vec(),
            SizeU32 {
                width: 3,
                height: 2,
            },
        );
        let crop = |src: &[u8], dst: &[u8], kind, rect| {
            let mut args = vec![
                arg(&table, "CGACT", "ID", Value::Str(src.to_vec())),
                arg(&table, "CGACT", "ID2", Value::Str(dst.to_vec())),
                arg(&table, "CGACT", kind, Value::Int(1)),
            ];
            for (field, value) in ["X", "Y", "X2", "Y2"].into_iter().zip(rect) {
                args.push(arg(&table, "CGACT", field, Value::Int(value)));
            }
            call(1, "CGACT", args)
        };
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 1 },
            crop(b"src", b"left", "COPY", [1, -1, 4, 1]),
            crop(b"left", b"right", "COPY2", [1, 1, 2, 3]),
            crop(b"left", b"empty", "COPY2", [2, 0, 3, 1]),
        ]);
        store.insert_rgba(b"patch", 3, 2, [255; 4].repeat(6));
        gfx.consume_events(&[
            call(
                1,
                "CGEND",
                vec![arg(&table, "CGEND", "ID", Value::Str(b"src".to_vec()))],
            ),
            VmEvent::FrameEnd { frame: 1 },
        ]);
        let ids = [b"left".as_slice(), b"right", b"empty"].map(|key| {
            let TextureRef::Snapshot(id) = gfx.layer(&layer(key)).unwrap().texture else {
                panic!("snapshot")
            };
            id
        });
        (gfx, ids)
    }

    fn resident_crop_expected() -> [Vec<u8>; 3] {
        [
            [INK, OTHER, PAPER, INK].concat(),
            INK.to_vec(),
            [OTHER, INK].concat(),
        ]
    }

    fn transformed_crop(store: &mut TextureStore) -> (GfxState, [CopyId; 4]) {
        let (mut gfx, _) = resident_crop_chain(store);
        let table = screen_copy_table();
        let act = |key, value| arg(&table, "CGACT", key, value);
        let change = |kind| {
            call(
                2,
                "CGACT",
                vec![
                    act("ID", Value::Str(b"left".to_vec())),
                    act(kind, Value::Int(1)),
                ],
            )
        };
        let copy = |key: &[u8]| {
            call(
                2,
                "CGACT",
                vec![
                    act("ID", Value::Str(b"left".to_vec())),
                    act("ID2", Value::Str(key.to_vec())),
                    act("COPY2", Value::Int(1)),
                ],
            )
        };
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 2 },
            copy(b"before"),
            change("HORIZONTAL"),
            copy(b"across"),
            change("VERTICAL"),
            copy(b"both"),
            change("REVERSE"),
            VmEvent::FrameEnd { frame: 2 },
        ]);
        let ids = [b"before".as_slice(), b"across", b"both", b"left"].map(|key| {
            let layer = gfx
                .layer(&yu_gfx::path::normalize(key, None, false).path)
                .unwrap();
            let TextureRef::Snapshot(id) = layer.texture else {
                panic!("snapshot")
            };
            id
        });
        (gfx, ids)
    }

    fn transform_expected() -> [Vec<u8>; 4] {
        [
            resident_crop_expected()[0].clone(),
            [OTHER, INK, INK, PAPER].concat(),
            [INK, PAPER, OTHER, INK].concat(),
            [
                [35, 75, 215, 255],
                [243, 219, 201, 255],
                [185, 215, 135, 255],
                [35, 75, 215, 255],
            ]
            .concat(),
        ]
    }

    #[test]
    fn transform_crop_save_and_soft() {
        let mut store = glyph_store();
        let (gfx, ids) = transformed_crop(&mut store);
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        for (key, expected) in [b"before".as_slice(), b"across", b"both", b"left"]
            .into_iter()
            .zip(transform_expected())
        {
            assert_eq!(
                capture.capture(&gfx, key).unwrap().unwrap().rgba,
                expected,
                "{key:?}"
            );
        }
        assert!(gfx.images().is_empty() && gfx.copies().is_empty());
        let mut renderer = SoftRenderer::new(store);
        renderer.render_frame(&gfx.frame());
        for (id, expected) in ids.into_iter().zip(transform_expected()) {
            assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn transform_crop_gpu() {
        let mut store = glyph_store();
        let (gfx, ids) = transformed_crop(&mut store);
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(store).unwrap();
        renderer.render_frame_streaming(&gfx.frame()).unwrap();
        for (id, expected) in ids.into_iter().zip(transform_expected()) {
            assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
        }
    }

    fn repaint_crop(store: &mut TextureStore) -> (CompositorFrame, GfxState, [CopyId; 3]) {
        let (mut gfx, [old, _, _]) = resident_crop_chain(store);
        let before = gfx.frame();
        let table = screen_copy_table();
        let act = |key, value| arg(&table, "CGACT", key, value);
        let write = |action, color| {
            call(
                2,
                "CGACT",
                vec![
                    act("ID", Value::Str(b"left".to_vec())),
                    act(action, Value::Int(1)),
                    act("SET", Value::Int(color)),
                ],
            )
        };
        let copy = |dest: &[u8]| {
            call(
                2,
                "CGACT",
                vec![
                    act("ID", Value::Str(b"left".to_vec())),
                    act("ID2", Value::Str(dest.to_vec())),
                    act("COPY2", Value::Int(1)),
                ],
            )
        };
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 2 },
            copy(b"original"),
            write("RECTPAINT", 0x102030),
            copy(b"opaque"),
            write("RECTPAINT2", 64),
            copy(b"faded"),
            write("RECTPAINT3", 0x80402010),
            VmEvent::FrameEnd { frame: 2 },
        ]);
        let ids = [b"original".as_slice(), b"opaque", b"faded"].map(|name| {
            let layer = gfx
                .layer(&yu_gfx::path::normalize(name, None, false).path)
                .unwrap();
            let TextureRef::Snapshot(id) = layer.texture else {
                panic!("snapshot")
            };
            id
        });
        assert_eq!(
            Surface::from_frozen(&before.frozen_pixels[&old]).rgba,
            resident_crop_expected()[0]
        );
        (before, gfx, ids)
    }

    fn repaint_expected() -> [Vec<u8>; 3] {
        [
            resident_crop_expected()[0].clone(),
            [16, 32, 48, 255].repeat(4),
            [16, 32, 48, 64].repeat(4),
        ]
    }

    fn partial_repaint(store: &mut TextureStore) -> (GfxState, [CopyId; 3]) {
        let (mut gfx, _) = resident_crop_chain(store);
        let table = screen_copy_table();
        let act = |key, value| arg(&table, "CGACT", key, value);
        let write = |kind, color, rect: Option<[i64; 4]>| {
            let mut args = vec![
                act("ID", Value::Str(b"left".to_vec())),
                act(kind, Value::Int(1)),
                act("SET", Value::Int(color)),
            ];
            if let Some(rect) = rect {
                for (name, value) in ["X", "Y", "X2", "Y2"].into_iter().zip(rect) {
                    args.push(act(name, Value::Int(value)));
                }
            }
            call(2, "CGACT", args)
        };
        let copy = |key: &[u8]| {
            call(
                2,
                "CGACT",
                vec![
                    act("ID", Value::Str(b"left".to_vec())),
                    act("ID2", Value::Str(key.to_vec())),
                    act("COPY2", Value::Int(1)),
                ],
            )
        };
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 2 },
            copy(b"before"),
            write("RECTPAINT2", 96, None),
            copy(b"alpha"),
            write("RECTPAINT", 0x112233, Some([-1, 0, 0, 0])),
            write("RECTPAINT3", 0x80402010, Some([1, 1, 5, 2])),
            write("RECTPAINT2", 0, Some([1, 0, 1, 0])),
            VmEvent::FrameEnd { frame: 2 },
        ]);
        let ids = [b"before".as_slice(), b"alpha", b"left"].map(|key| {
            let layer = gfx
                .layer(&yu_gfx::path::normalize(key, None, false).path)
                .unwrap();
            let TextureRef::Snapshot(id) = layer.texture else {
                panic!("snapshot")
            };
            id
        });
        (gfx, ids)
    }

    fn partial_expected() -> [Vec<u8>; 3] {
        [
            resident_crop_expected()[0].clone(),
            [
                [220, 180, 40, 96],
                [70, 40, 120, 96],
                [12, 36, 54, 96],
                [220, 180, 40, 96],
            ]
            .concat(),
            [
                [17, 34, 51, 255],
                [70, 40, 120, 0],
                [12, 36, 54, 96],
                [64, 32, 16, 128],
            ]
            .concat(),
        ]
    }

    #[test]
    fn partial_repaint_save_and_soft() {
        let mut store = glyph_store();
        let (gfx, ids) = partial_repaint(&mut store);
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        let mut renderer = SoftRenderer::new(store);
        for (key, expected) in [b"before".as_slice(), b"alpha", b"left"]
            .into_iter()
            .zip(partial_expected())
        {
            assert_eq!(capture.capture(&gfx, key).unwrap().unwrap().rgba, expected);
        }
        assert!(gfx.images().is_empty() && gfx.copies().is_empty());
        renderer.render_frame(&gfx.frame());
        for (id, expected) in ids.into_iter().zip(partial_expected()) {
            assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn partial_repaint_gpu() {
        let mut store = glyph_store();
        let (gfx, ids) = partial_repaint(&mut store);
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(store).unwrap();
        renderer.render_frame_streaming(&gfx.frame()).unwrap();
        for (id, expected) in ids.into_iter().zip(partial_expected()) {
            assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
        }
    }

    #[test]
    fn repaint_crop_soft_and_save() {
        let mut store = glyph_store();
        let (before, gfx, ids) = repaint_crop(&mut store);
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        let image = capture.capture(&gfx, b"left").unwrap().unwrap();
        assert_eq!(image.rgba, [64, 32, 16, 128].repeat(4));
        let mut renderer = SoftRenderer::new(store);
        renderer.render_frame(&before);
        renderer.render_frame(&gfx.frame());
        for (id, expected) in ids.into_iter().zip(repaint_expected()) {
            assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
        }
        assert!(gfx.images().is_empty() && gfx.copies().is_empty());
        let table = screen_copy_table();
        let info = |key| {
            gfx.query_info(
                "CGINFO",
                &[
                    arg(&table, "CGINFO", "ID", Value::Str(b"left".to_vec())),
                    arg(&table, "CGINFO", key, Value::Int(1)),
                ],
            )
            .unwrap()
        };
        assert_eq!(info("MFILE"), Value::Str(b"patch".to_vec()));
        assert_eq!(info("SX"), Value::Int(2));
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn repaint_crop_gpu() {
        let mut store = glyph_store();
        let (before, gfx, ids) = repaint_crop(&mut store);
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(store).unwrap();
        renderer.render_frame_streaming(&before).unwrap();
        renderer.render_frame_streaming(&gfx.frame()).unwrap();
        for (id, expected) in ids.into_iter().zip(repaint_expected()) {
            assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
        }
    }

    #[test]
    fn resident_crop_chain_soft_and_save() {
        let mut store = glyph_store();
        let (gfx, ids) = resident_crop_chain(&mut store);
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        let mut renderer = SoftRenderer::new(store);
        renderer.render_frame(&gfx.frame());
        for ((id, name), expected) in ids
            .into_iter()
            .zip([b"left".as_slice(), b"right", b"empty"])
            .zip(resident_crop_expected())
        {
            assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
            assert_eq!(capture.capture(&gfx, name).unwrap().unwrap().rgba, expected);
        }
        assert!(gfx.copies().is_empty());
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn resident_crop_chain_gpu() {
        let mut store = glyph_store();
        let (gfx, ids) = resident_crop_chain(&mut store);
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(store).unwrap();
        renderer.set_defer_snapshots(false);
        let frame = gfx.frame();
        renderer.render_frame_streaming(&frame).unwrap();
        for (id, expected) in ids.into_iter().zip(resident_crop_expected()) {
            assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
        }
        renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(renderer.render_phases().copy_count, 0);
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn hidden_resident_crop_releases_gpu_storage_and_can_reappear() {
        let mut store = glyph_store();
        let (gfx, ids) = resident_crop_chain(&mut store);
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(store).unwrap();
        renderer.set_defer_snapshots(true);
        let mut frame = gfx.frame();
        renderer.render_frame_streaming(&frame).unwrap();
        assert!(renderer.has_snapshot(ids[0]));
        let passes = std::mem::take(&mut frame.passes);
        frame.frame += 1;
        renderer.render_frame_streaming(&frame).unwrap();
        assert!(
            !renderer.has_snapshot(ids[0]),
            "unused crop retained by GPU"
        );
        frame.frame += 1;
        frame.passes = passes;
        renderer.render_frame_streaming(&frame).unwrap();
        assert_eq!(
            renderer.read_snapshot(ids[0]).unwrap().rgba,
            resident_crop_expected()[0]
        );
    }

    fn cropped_copy(rect: [i64; 4], source: &[u8]) -> (GfxState, CopyId) {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
        if source == b"src" {
            gfx.set_asset_size(
                b"patch",
                SizeU32 {
                    width: 3,
                    height: 2,
                },
            );
            gfx.consume_events(&[call(
                0,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(source.to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(b"patch".to_vec())),
                ],
            )]);
        }
        let mut args = vec![
            arg(&table, "CGACT", "ID", Value::Str(source.to_vec())),
            arg(&table, "CGACT", "ID2", Value::Str(b"THUMB".to_vec())),
            arg(&table, "CGACT", "COPY2", Value::Int(1)),
        ];
        for (field, value) in ["X", "Y", "X2", "Y2"].into_iter().zip(rect) {
            args.push(arg(&table, "CGACT", field, Value::Int(value)));
        }
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 1 },
            call(1, "CGACT", args),
            VmEvent::FrameEnd { frame: 1 },
        ]);
        let id = gfx.copies()[0].id;
        (gfx, id)
    }

    fn cropped_screen(rect: [i64; 4]) -> (GfxState, CopyId) {
        cropped_copy(rect, b":/W0/")
    }

    fn check_crops(mut check: impl FnMut([i64; 4], &Surface, &[u8])) {
        let a = [9, 10, 11, 0];
        let b = [12, 13, 14, 128];
        let c = [15, 16, 17, 255];
        let d = [18, 19, 20, 255];
        let e = [21, 22, 23, 128];
        let f = [24, 25, 26, 0];
        let screen = Arc::new(Surface {
            width: 3,
            height: 2,
            rgba: [a, b, c, d, e, f].concat(),
        });
        for (rect, expected) in [
            ([1, 0, 3, 1], vec![b, c, e, f]),
            ([-1, -1, 1, 0], vec![a, b]),
            ([1, 1, 3, 2], vec![e, f]),
            ([3, 2, 5, 3], vec![f]),
        ] {
            check(rect, &screen, &expected.concat());
        }
    }

    fn clamped_copy_dimensions([x, y, x2, y2]: [i64; 4]) -> (u32, u32) {
        let x = x.clamp(0, 2);
        let y = y.clamp(0, 1);
        let x2 = x2.clamp(0, 2);
        let y2 = y2.clamp(0, 1);
        ((x2 - x + 1).max(0) as u32, (y2 - y + 1).max(0) as u32)
    }

    fn patch_store(pixels: &Surface) -> TextureStore {
        let mut store = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        store.insert_rgba(b"patch", pixels.width, pixels.height, pixels.rgba.clone());
        store
    }

    fn patch_frame(
        width: u32,
        height: u32,
        file: &[u8],
        mode: i64,
        alpha: i64,
        filter: yu_gfx::FilterMode,
    ) -> CompositorFrame {
        let table = screen_copy_table();
        let mut config = GfxConfig::new(Viewport::new(width, height));
        config.clear = yu_gfx::Clear::explicit([60, 120, 180, 255]);
        config.filter =
            yu_gfx::TextureFilter::engine_settings(filter, filter, yu_gfx::MipFilter::None);
        let mut gfx = GfxState::new(table.clone(), config);
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 1 },
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"src".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(file.to_vec())),
                    arg(&table, "CG", "MODE", Value::Int(mode)),
                    arg(&table, "CG", "A", Value::Int(alpha)),
                    arg(&table, "CG", "SX", Value::Int(width.into())),
                    arg(&table, "CG", "SY", Value::Int(height.into())),
                ],
            ),
            VmEvent::FrameEnd { frame: 1 },
        ]);
        gfx.frame()
    }

    const INK: [u8; 4] = [220, 180, 40, 255];
    const PAPER: [u8; 4] = [12, 36, 54, 255];
    const OTHER: [u8; 4] = [70, 40, 120, 255];

    fn glyph_store() -> TextureStore {
        let mut store = patch_store(&Surface::new(3, 2, PAPER));
        store.insert_rgba(b"other", 3, 2, OTHER.repeat(6));
        store.insert_rgba(b"glyph", 2, 2, [INK, [0; 4], INK, INK].concat());
        store
    }

    fn check_glyph_copy(
        base: &str,
        mut render: impl FnMut(&CompositorFrame, CopyId) -> (Arc<Surface>, Surface),
    ) {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
        for key in [b"patch", b"other", b"glyph"] {
            gfx.set_asset_size(
                key,
                SizeU32 {
                    width: if key == b"glyph" { 2 } else { 3 },
                    height: 2,
                },
            );
        }
        let create = |frame, id: &[u8], file: &[u8], visible| {
            call(
                frame,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(file.to_vec())),
                    arg(&table, "CG", "E", Value::Int(visible)),
                ],
            )
        };
        let act = |key, value| arg(&table, "CGACT", key, value);
        let draw = |frame, x| {
            call(
                frame,
                "CGACT",
                vec![
                    act("ID", Value::Str(b"font".to_vec())),
                    act("ID2", Value::Str(b"src".to_vec())),
                    act("MERGE", Value::Int(1)),
                    act("X", Value::Int(x)),
                ],
            )
        };
        let remove = |frame| {
            call(
                frame,
                "CGEND",
                vec![arg(&table, "CGEND", "ID", Value::Str(b"src".to_vec()))],
            )
        };
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 1 },
            create(1, b"font", b"glyph", 0),
            create(1, b"saved", b"other", 0),
        ]);
        if base == "asset" {
            gfx.consume_events(&[create(1, b"src", b"patch", 1)]);
        } else {
            let id = if base == "snapshot" {
                b"bg".as_slice()
            } else {
                b"src"
            };
            gfx.consume_events(&[
                call(
                    1,
                    "CG",
                    vec![
                        arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                        arg(&table, "CG", "Z", Value::Int(0)),
                        arg(&table, "CG", "FILE", Value::Str(Vec::new())),
                        arg(&table, "CG", "SX", Value::Int(3)),
                        arg(&table, "CG", "SY", Value::Int(2)),
                        arg(&table, "CG", "E", Value::Int(i64::from(base == "fill"))),
                    ],
                ),
                call(
                    1,
                    "CGACT",
                    vec![
                        act("ID", Value::Str(id.to_vec())),
                        act("RECTPAINT3", Value::Int(1)),
                        act("SET", Value::Int(0xff0c2436)),
                    ],
                ),
            ]);
            if base == "snapshot" {
                gfx.consume_events(&[
                    create(1, b"src", b"other", 1),
                    call(
                        1,
                        "CGACT",
                        vec![
                            act("ID", Value::Str(id.to_vec())),
                            act("ID2", Value::Str(b"src".to_vec())),
                            act("COPY2", Value::Int(1)),
                        ],
                    ),
                ]);
            }
        }
        gfx.consume_events(&[
            call(
                1,
                "CGACT",
                vec![
                    act("ID", Value::Str(b"font".to_vec())),
                    act("MEIDO", Value::Int(1)),
                    act("SET", Value::Int(0x808080)),
                ],
            ),
            draw(1, 0),
            call(
                1,
                "CGACT",
                vec![
                    act("ID", Value::Str(b"src".to_vec())),
                    act("ID2", Value::Str(b"saved".to_vec())),
                    act("COPY2", Value::Int(1)),
                ],
            ),
            VmEvent::FrameEnd { frame: 1 },
        ]);
        let copy = &gfx.copies()[0];
        assert_eq!(copy.texts.len(), 1);
        assert!(copy.texts[0].image.is_some());
        let id = copy.id;
        let original = [INK, PAPER, PAPER, INK, INK, PAPER];
        // RECTPAINT3 sets the text layer's transparency flag, so the window composites it through
        // the per-pixel Normal kernel one row call per screen row (3 px wide: two MMX pixels, a
        // scalar tail; the next row starts on an odd pixel and takes a scalar head), the row
        // calls threading the kernel's mm3 state (RE-EUPHORIA.md §8.2.3). The asset base never
        // runs RECTPAINT3 and its opaque fixture is copied exactly; in frames 2 and 3 the
        // recreated `src` layer is opaque again, so the merged glyph cells are exact too.
        let mut composite = Vec::new();
        if base == "asset" {
            composite.extend(original);
        } else {
            let mut mm3 = [0; 4];
            for (row, cells) in [[INK, PAPER, PAPER], [INK, INK, PAPER]].iter().enumerate() {
                let mut kernel = yu_gfx::surface::kernels::RowKernel::new(
                    yu_gfx::BlendMode::Normal,
                    256,
                    true,
                    row * 3 * 4,
                    3,
                )
                .with_mm3(mm3);
                for colour in cells {
                    composite.push(kernel.blend(OTHER, *colour));
                }
                mm3 = kernel.mm3();
            }
        }
        for (frame, expected) in [
            (1, composite),
            (2, vec![OTHER, INK, OTHER, OTHER, INK, INK]),
            (3, vec![OTHER; 6]),
        ] {
            if frame > 1 {
                gfx.consume_events(&[
                    VmEvent::FrameStart { frame },
                    remove(frame),
                    create(frame, b"src", b"other", 1),
                ]);
                if frame == 2 {
                    gfx.consume_events(&[draw(frame, 1)]);
                }
                gfx.consume_events(&[VmEvent::FrameEnd { frame }]);
            }
            let (screen, saved) = render(&gfx.frame(), id);
            // The window is presented opaque (`px[3] = 255`), so only the colours are compared.
            let colours: Vec<u8> = expected
                .iter()
                .flat_map(|px| [px[0], px[1], px[2], 255])
                .collect();
            assert_eq!(screen.rgba, colours, "text base {base} frame {frame}");
            assert_eq!(
                saved.rgba,
                original.concat(),
                "frozen text {base} frame {frame}"
            );
        }
    }

    fn cold_glyph_source(path: &[u8], pixels: Vec<u8>) -> SharedCapture {
        cold_sheet_source(
            path,
            Surface {
                width: 2,
                height: 2,
                rgba: pixels,
            },
        )
    }

    fn cold_sheet_source(path: &[u8], image: Surface) -> SharedCapture {
        let mut source = MemSource::new(Codec::Cp932);
        source
            .insert(path, png::png_bytes(&image).unwrap())
            .unwrap();
        let store = TextureStore::new(
            Box::new(source),
            Codec::Cp932,
            vec![yu_gfx::ImageFormat::Png],
        );
        SharedCapture(Rc::new(RefCell::new(GfxCapture::new(
            store,
            SharedMem::new(Codec::Cp932),
        ))))
    }

    fn frozen_image_glyph(
        store: &mut TextureStore,
        base: &str,
        copy: &str,
    ) -> (CompositorFrame, CopyId, Vec<u8>) {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
        let pixels = [INK, [0; 4], [220, 180, 40, 128], INK].concat();
        let cold = if store.resident(b"glyph") {
            store.insert_rgba(b"glyph", 2, 2, pixels);
            None
        } else {
            let source = cold_glyph_source(b"glyph.png", pixels);
            assert_eq!(source.0.borrow().soft.textures().decoded_count(), 0);
            source.connect_glyph_loader(&mut gfx);
            Some(source)
        };
        gfx.set_resident_assets(store.resident_assets());
        let create = |id: &[u8], file: &[u8]| {
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(file.to_vec())),
                    arg(&table, "CG", "E", Value::Int(0)),
                ],
            )
        };
        let act = |key, value| arg(&table, "CGACT", key, value);
        let id = |name: &[u8]| act("ID", Value::Str(name.to_vec()));
        let dest = |name: &[u8]| act("ID2", Value::Str(name.to_vec()));
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 1 },
            create(b"font", b"glyph"),
            create(b"src", b"patch"),
        ]);
        match base {
            "fill" => gfx.consume_events(&[
                call(
                    1,
                    "CG",
                    vec![
                        arg(&table, "CG", "ID", Value::Str(b"src".to_vec())),
                        arg(&table, "CG", "Z", Value::Int(0)),
                        arg(&table, "CG", "FILE", Value::Str(Vec::new())),
                        arg(&table, "CG", "SX", Value::Int(3)),
                        arg(&table, "CG", "SY", Value::Int(2)),
                    ],
                ),
                call(
                    1,
                    "CGACT",
                    vec![
                        id(b"src"),
                        act("RECTPAINT3", Value::Int(1)),
                        act("SET", Value::Int(0xff0c2436)),
                    ],
                ),
            ]),
            "snapshot" => gfx.consume_events(&[
                create(b"bg", b"patch"),
                call(
                    1,
                    "CGACT",
                    vec![id(b"bg"), dest(b"src"), act("COPY2", Value::Int(1))],
                ),
            ]),
            "asset" => {}
            _ => unreachable!(),
        }
        gfx.consume_events(&[call(
            1,
            "CGACT",
            vec![
                id(b"font"),
                act("MEIDO", Value::Int(1)),
                act("SET", Value::Int(0x4080ff)),
            ],
        )]);
        if let Some(source) = &cold {
            assert_eq!(source.0.borrow().soft.textures().decoded_count(), 1);
        }
        assert!(gfx.copies().is_empty() && gfx.images().is_empty());
        store.insert_rgba(b"glyph", 2, 2, OTHER.repeat(4));
        gfx.consume_events(&[
            call(
                1,
                "CGACT",
                vec![
                    id(b"font"),
                    dest(b"src"),
                    act("MERGE", Value::Int(1)),
                    act("X", Value::Int(1)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![id(b"src"), dest(b"saved"), act(copy, Value::Int(1))],
            ),
        ]);
        let ink = [110, 180, 253, 255];
        let half = [61, 108, 154, 255];
        let expected = [PAPER, ink, PAPER, PAPER, half, ink].concat();
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        assert_eq!(
            capture.capture(&gfx, b"src").unwrap().unwrap().rgba,
            expected
        );
        gfx.consume_events(&[call(
            1,
            "CGACT",
            vec![id(b"font"), dest(b"src"), act("MERGE", Value::Int(1))],
        )]);
        assert_eq!(
            capture.capture(&gfx, b"src").unwrap().unwrap().rgba,
            [ink, ink, PAPER, half, ink, ink].concat()
        );
        let transparent = if cold.is_some() {
            [64, 128, 254, 0]
        } else {
            [0, 0, 253, 0]
        };
        assert_eq!(
            capture.capture(&gfx, b"font").unwrap().unwrap().rgba,
            [ink, transparent, [110, 180, 253, 128], ink].concat()
        );
        gfx.consume_events(&[
            create(b"font", b"glyph"),
            call(
                1,
                "CGACT",
                vec![
                    id(b"font"),
                    act("MEIDO", Value::Int(1)),
                    act("SET", Value::Int(0x808080)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    id(b"font"),
                    dest(b"src"),
                    act("MERGE2", Value::Int(1)),
                    act("X", Value::Int(1)),
                ],
            ),
        ]);
        assert_eq!(
            capture.capture(&gfx, b"src").unwrap().unwrap().rgba,
            [ink, OTHER, OTHER, half, OTHER, OTHER].concat()
        );
        gfx.consume_events(&[
            call(
                1,
                "CGACT",
                vec![
                    id(b"src"),
                    act("RECTPAINT3", Value::Int(1)),
                    act("SET", Value::Int(0)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![id(b"font"), dest(b"src"), act("MERGE", Value::Int(1))],
            ),
        ]);
        assert_eq!(
            capture.capture(&gfx, b"src").unwrap().unwrap().rgba,
            [OTHER, OTHER, [0; 4], OTHER, OTHER, [0; 4]].concat()
        );
        assert!(gfx.copies().is_empty() && gfx.images().is_empty());
        for name in [b"src".as_slice(), b"font"] {
            gfx.consume_events(&[call(
                1,
                "CGEND",
                vec![arg(&table, "CGEND", "ID", Value::Str(name.to_vec()))],
            )]);
        }
        store.insert_rgba(b"glyph", 2, 2, OTHER.repeat(4));
        store.insert_rgba(b"patch", 3, 2, OTHER.repeat(6));
        gfx.consume_events(&[create(b"src", b"other"), VmEvent::FrameEnd { frame: 1 }]);
        assert_eq!(
            capture.capture(&gfx, b"saved").unwrap().unwrap().rgba,
            expected
        );
        assert!(gfx.copies().is_empty() && gfx.images().is_empty());
        let saved = gfx
            .layer(&yu_gfx::path::normalize(b"saved", None, false).path)
            .unwrap();
        let TextureRef::Snapshot(copy_id) = saved.texture else {
            panic!("expected glyph snapshot")
        };
        let frame = gfx.frame();
        assert_eq!(
            frame.frozen_pixels.len(),
            1,
            "only the saved glyph copy should survive"
        );
        (frame, copy_id, expected)
    }

    fn frozen_plain_text(copy: &str) -> (CompositorFrame, CopyId, Vec<u8>) {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 2)));
        gfx.set_text_rasterizer(|draw| {
            assert!(draw.image.is_none());
            let pixel = match draw.bytes.as_slice() {
                b"A" => [230, 50, 90, 128],
                b"B" => OTHER,
                _ => return None,
            };
            let placement = yu_render::core::GlyphPlacement {
                x: draw.x as i32,
                y: draw.y as i32,
                blend: false,
                image: Arc::new(yu_font::GlyphImage {
                    width: 2,
                    height: 2,
                    left: 0,
                    top: 0,
                    advance: 512,
                    rgba: [pixel, [0; 4], INK, pixel].concat(),
                }),
            };
            Some(crate::engine::text_paint(vec![placement]))
        });
        let cg = |name, value| arg(&table, "CG", name, value);
        let act = |name, value| arg(&table, "CGACT", name, value);
        let src = || act("ID", Value::Str(b"src".to_vec()));
        let base = || {
            call(
                1,
                "CG",
                vec![
                    cg("ID", Value::Str(b"src".to_vec())),
                    cg("E", Value::Int(0)),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(vec![])),
                    cg("SX", Value::Int(3)),
                    cg("SY", Value::Int(2)),
                ],
            )
        };
        let fill = || {
            call(
                1,
                "CGACT",
                vec![
                    src(),
                    act("RECTPAINT3", Value::Int(1)),
                    act("SET", Value::Int(0xff0c2436)),
                ],
            )
        };
        let text = |byte| {
            call(
                1,
                "CGACT",
                vec![
                    src(),
                    act("TEXT", Value::Int(1)),
                    act("SETSTR", Value::Str(vec![byte])),
                    act("X", Value::Int(1)),
                ],
            )
        };
        gfx.consume_events(&[VmEvent::FrameStart { frame: 1 }, base(), fill(), text(b'A')]);
        let half = [230, 50, 90, 128];
        let expected = [PAPER, half, [0; 4], PAPER, INK, half].concat();
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        assert_eq!(
            capture.capture(&gfx, b"src").unwrap().unwrap().rgba,
            expected
        );
        gfx.consume_events(&[
            call(
                1,
                "CGACT",
                vec![
                    src(),
                    act("ID2", Value::Str(b"saved".to_vec())),
                    act(copy, Value::Int(1)),
                ],
            ),
            text(b'B'),
        ]);
        let middle = [PAPER, OTHER, [0; 4], PAPER, INK, OTHER].concat();
        assert_eq!(capture.capture(&gfx, b"src").unwrap().unwrap().rgba, middle);
        gfx.consume_events(&[
            call(
                1,
                "CGACT",
                vec![
                    src(),
                    act("ID2", Value::Str(b"middle".to_vec())),
                    act(copy, Value::Int(1)),
                ],
            ),
            text(b'A'),
        ]);
        assert_eq!(
            capture.capture(&gfx, b"src").unwrap().unwrap().rgba,
            expected
        );
        assert_eq!(
            capture.capture(&gfx, b"middle").unwrap().unwrap().rgba,
            middle
        );
        assert!(gfx.frame().text_draws.is_empty());
        assert_eq!(
            capture.capture(&gfx, b"saved").unwrap().unwrap().rgba,
            expected
        );
        gfx.consume_events(&[
            call(
                1,
                "CGEND",
                vec![arg(&table, "CGEND", "ID", Value::Str(b"src".to_vec()))],
            ),
            base(),
            fill(),
            text(b'B'),
            VmEvent::FrameEnd { frame: 1 },
        ]);
        assert_eq!(
            capture.capture(&gfx, b"saved").unwrap().unwrap().rgba,
            expected
        );
        assert!(gfx.copies().is_empty() && gfx.images().is_empty());
        let saved = gfx
            .layer(&yu_gfx::path::normalize(b"saved", None, false).path)
            .unwrap();
        let TextureRef::Snapshot(id) = saved.texture else {
            panic!("missing frozen text")
        };
        (gfx.frame(), id, expected)
    }

    #[test]
    fn plain_text_embedded_font_freezes_clamped_pixels_before_render() {
        let font = yu_font::FontSource::from_bytes(
            include_bytes!("../../../../switch/assets/fonts/MiSans.ttf").to_vec(),
            yu_font::FaceOrigin::Embedded,
        )
        .unwrap();
        let family = font.catalog()[0].name.clone();
        let mut composer = yu_render::core::TextComposer::with_source(font);
        composer.set_default_font(Some(family));
        let composer = Rc::new(RefCell::new(composer));
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(24, 24)));
        crate::engine::connect_command_text(&mut gfx, composer.clone());
        let cg = |key, value| arg(&table, "CG", key, value);
        let act = |key, value| arg(&table, "CGACT", key, value);
        let src = || act("ID", Value::Str(b"src".to_vec()));
        let fill = || {
            call(
                1,
                "CGACT",
                vec![
                    src(),
                    act("RECTPAINT3", Value::Int(1)),
                    act("SET", Value::Int(0xff0c2436)),
                ],
            )
        };
        let text = |frame| {
            call(
                frame,
                "CGACT",
                vec![
                    src(),
                    act("TEXT", Value::Int(1)),
                    act("SETSTR", Value::Str(b"AB".to_vec())),
                    act("X", Value::Int(-3)),
                ],
            )
        };
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 1 },
            call(
                1,
                "CG",
                vec![
                    cg("ID", Value::Str(b"src".to_vec())),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(Vec::new())),
                    cg("SX", Value::Int(24)),
                    cg("SY", Value::Int(24)),
                ],
            ),
            fill(),
            text(1),
            call(
                1,
                "CGACT",
                vec![
                    src(),
                    act("ID2", Value::Str(b"saved".to_vec())),
                    act("COPY2", Value::Int(1)),
                ],
            ),
        ]);
        let draw = yu_gfx::TextDraw {
            target: yu_gfx::path::normalize(b"src", None, false).path,
            bytes: b"AB".to_vec(),
            codec: yu_format::Codec::Cp932,
            x: 0,
            y: 0,
            set: 0,
            bno: None,
            style: Default::default(),
            image: None,
        };
        let base = Texture {
            width: 24,
            height: 24,
            rgba: PAPER.repeat(24 * 24),
        };
        let (expected, stats) = composer.borrow_mut().compose_layer(&base, &[draw], None);
        assert_eq!((stats.glyphs, stats.missing), (2, 0));
        let expected = expected.unwrap().rgba;
        assert_ne!(expected, base.rgba);
        let mut capture = GfxCapture::new(glyph_store(), SharedMem::new(Codec::Cp932));
        assert!(gfx.copies().is_empty() && gfx.frame().text_draws.is_empty());
        assert_eq!(
            capture.capture(&gfx, b"saved").unwrap().unwrap().rgba,
            expected
        );
        gfx.consume_events(&[
            fill(),
            VmEvent::FrameEnd { frame: 1 },
            VmEvent::FrameStart { frame: 2 },
        ]);
        assert_eq!(
            capture.capture(&gfx, b"src").unwrap().unwrap().rgba,
            base.rgba
        );
        gfx.consume_events(&[text(2)]);
        assert_eq!(
            capture.capture(&gfx, b"src").unwrap().unwrap().rgba,
            expected
        );
        let replacement = CapturedImage {
            width: 24,
            height: 24,
            rgba: base.rgba,
        };
        assert!(capture.restore(&mut gfx, b"src", &replacement).unwrap());
        gfx.consume_events(&[text(2)]);
        let frame = gfx.frame();
        assert_eq!(
            frame.text_draws.len(),
            1,
            "restored asset needs a fresh text draw"
        );
        assert_eq!(
            capture.capture(&gfx, b"saved").unwrap().unwrap().rgba,
            expected
        );
    }

    #[test]
    fn plain_text_copy_soft_and_save() {
        for copy in ["COPY", "COPY2"] {
            let (frame, id, expected) = frozen_plain_text(copy);
            let mut renderer = SoftRenderer::new(glyph_store());
            renderer.render_frame(&frame);
            assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn plain_text_copy_gpu() {
        for copy in ["COPY", "COPY2"] {
            let (frame, id, expected) = frozen_plain_text(copy);
            let mut renderer = yu_render::wgpu::WgpuRenderer::new(glyph_store()).unwrap();
            renderer.set_defer_snapshots(false);
            renderer.render_frame_streaming(&frame).unwrap();
            assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
        }
    }

    #[test]
    fn cold_glyph_copy_soft_and_save() {
        for base in ["asset", "fill", "snapshot"] {
            for copy in ["COPY", "COPY2"] {
                let mut renderer = SoftRenderer::new(patch_store(&Surface::new(3, 2, PAPER)));
                let (frame, id, expected) = frozen_image_glyph(renderer.textures_mut(), base, copy);
                renderer.render_frame(&frame);
                assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
            }
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn cold_glyph_copy_gpu() {
        for base in ["asset", "fill", "snapshot"] {
            for copy in ["COPY", "COPY2"] {
                let mut renderer =
                    yu_render::wgpu::WgpuRenderer::new(patch_store(&Surface::new(3, 2, PAPER)))
                        .unwrap();
                renderer.set_defer_snapshots(false);
                let (frame, id, expected) = frozen_image_glyph(renderer.textures_mut(), base, copy);
                renderer.render_frame_streaming(&frame).unwrap();
                assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
            }
        }
    }

    #[test]
    fn resident_glyph_copy_soft_and_save() {
        for base in ["asset", "fill", "snapshot"] {
            for copy in ["COPY", "COPY2"] {
                let mut renderer = SoftRenderer::new(glyph_store());
                let (frame, id, expected) = frozen_image_glyph(renderer.textures_mut(), base, copy);
                renderer.render_frame(&frame);
                assert_eq!(renderer.snapshot_surface(id).unwrap().rgba, expected);
            }
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn resident_glyph_copy_gpu() {
        for base in ["asset", "fill", "snapshot"] {
            for copy in ["COPY", "COPY2"] {
                let mut renderer = yu_render::wgpu::WgpuRenderer::new(glyph_store()).unwrap();
                renderer.set_defer_snapshots(false);
                let (frame, id, expected) = frozen_image_glyph(renderer.textures_mut(), base, copy);
                renderer.render_frame_streaming(&frame).unwrap();
                assert_eq!(renderer.read_snapshot(id).unwrap().rgba, expected);
            }
        }
    }

    #[test]
    fn soft_glyph_copy_pixels() {
        for base in ["asset", "fill", "snapshot"] {
            let mut renderer = SoftRenderer::new(glyph_store());
            check_glyph_copy(base, |frame, id| {
                (
                    renderer.render_frame(frame).surface,
                    renderer.snapshot_surface(id).unwrap().clone(),
                )
            });
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn gpu_glyph_copy_pixels() {
        for base in ["asset", "fill", "snapshot"] {
            let mut renderer = yu_render::wgpu::WgpuRenderer::new(glyph_store()).unwrap();
            check_glyph_copy(base, |frame, id| {
                (
                    renderer.render_frame(frame).unwrap().surface,
                    renderer.read_snapshot(id).unwrap(),
                )
            });
        }
    }

    fn rotation_cases() -> Vec<(Texture, i64, Vec<u8>)> {
        let mut cases = Vec::new();
        for line in include_str!("../../../../reverse/evidence/rotation_vectors.tsv").lines() {
            if line.starts_with('#') || line.starts_with("width\t") {
                continue;
            }
            let mut fields = line.split('\t');
            let width = fields.next().unwrap().parse::<u32>().unwrap();
            let height = fields.next().unwrap().parse::<u32>().unwrap();
            let angle = fields.next().unwrap().parse::<i64>().unwrap();
            let input = Texture {
                width,
                height,
                rgba: (0..width * height)
                    .flat_map(|i| [i as u8 + 1, i as u8 + 11, i as u8 + 21, i as u8 + 31])
                    .collect(),
            };
            let expected: Vec<_> = fields
                .next()
                .unwrap()
                .split(' ')
                .flat_map(|value| {
                    let index = value.parse::<i64>().unwrap();
                    match index {
                        -1 => [204; 4],
                        0 => [0; 4],
                        _ => {
                            let i = (index - 1) as usize * 4;
                            [
                                input.rgba[i],
                                input.rgba[i + 1],
                                input.rgba[i + 2],
                                input.rgba[i + 3],
                            ]
                        }
                    }
                })
                .collect();
            cases.push((input, angle, expected));
        }
        assert_eq!(cases.len(), 4380);
        cases
    }

    fn rotation_input_name(width: u32, height: u32) -> Vec<u8> {
        format!("rotation-input-{width}x{height}").into_bytes()
    }

    fn rotation_store(cases: &[(Texture, i64, Vec<u8>)]) -> TextureStore {
        let mut store = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        let mut sizes = Vec::new();
        for (input, _, _) in cases {
            let size = (input.width, input.height);
            if !sizes.contains(&size) {
                sizes.push(size);
                store.insert_rgba(
                    &rotation_input_name(size.0, size.1),
                    size.0,
                    size.1,
                    input.rgba.clone(),
                );
            }
        }
        store
    }

    fn cgact_rotation_state(
        input: &Texture,
        angle: i64,
        assets: &yu_gfx::ResidentAssets,
    ) -> (GfxState, CopyId) {
        let table = screen_copy_table();
        let mut config = GfxConfig::new(Viewport::new(input.width, input.height));
        config.clear = yu_gfx::Clear::explicit([0; 4]);
        let name = rotation_input_name(input.width, input.height);
        let mut gfx = GfxState::new(table.clone(), config);
        gfx.set_resident_assets(assets.clone());
        gfx.set_asset_size(
            &name,
            SizeU32 {
                width: input.width,
                height: input.height,
            },
        );
        gfx.consume_events(&[
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"OUT".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(name)),
                ],
            ),
            VmEvent::FrameStart { frame: 1 },
            call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"OUT".to_vec())),
                    arg(&table, "CGACT", "ROTATION", Value::Int(1)),
                    arg(&table, "CGACT", "SET", Value::Int(angle)),
                ],
            ),
            VmEvent::FrameEnd { frame: 1 },
        ]);
        assert!(
            gfx.images().is_empty(),
            "rotation must publish at command time"
        );
        let layer = gfx
            .layer(&yu_gfx::path::normalize(b"OUT", None, false).path)
            .unwrap();
        assert_eq!(layer.alpha_aware, angle % 180 != 0);
        let TextureRef::Snapshot(id) = layer.texture else {
            panic!("rotation must publish a frozen snapshot");
        };
        (gfx, id)
    }

    #[test]
    fn soft_cgact_rotation_matches_unicorn_vectors() {
        let cases = rotation_cases();
        let store = rotation_store(&cases);
        let assets = store.resident_assets();
        let mut renderer = SoftRenderer::new(store);
        for (input, angle, expected) in cases {
            // A fresh GfxState restarts the copy counter, so drop the previous case's snapshots.
            renderer.reset();
            let (gfx, id) = cgact_rotation_state(&input, angle, &assets);
            renderer.render_frame(&gfx.frame());
            assert_eq!(
                renderer.snapshot_surface(id).unwrap().rgba,
                expected,
                "size={}x{} angle={angle}",
                input.width,
                input.height
            );
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn gpu_cgact_rotation_matches_unicorn_vectors() {
        let cases = rotation_cases();
        let store = rotation_store(&cases);
        let assets = store.resident_assets();
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(store).unwrap();
        for (input, angle, expected) in cases {
            renderer.reset();
            let (gfx, id) = cgact_rotation_state(&input, angle, &assets);
            renderer.render_frame(&gfx.frame()).unwrap();
            assert_eq!(
                renderer.read_snapshot(id).unwrap().rgba,
                expected,
                "size={}x{} angle={angle}",
                input.width,
                input.height
            );
        }
    }

    /// Pixels of cgact_pixels.tsv: engine memory order (B, G, R, A) -> the port's RGBA.
    fn pixels_of(text: &str) -> Vec<u8> {
        text.split(';')
            .flat_map(|pixel| {
                let px: [u8; 4] = pixel
                    .split(',')
                    .map(|value| value.parse::<u8>().unwrap())
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap();
                [px[2], px[1], px[0], px[3]]
            })
            .collect()
    }

    #[test]
    fn cgact_pixels_match_0474_unicorn_vectors() {
        cgact_pixels_against_vectors(false);
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn gpu_cgact_pixels_match_0474_unicorn_vectors() {
        cgact_pixels_against_vectors(true);
    }

    fn cgact_pixels_against_vectors(gpu: bool) {
        // Real CGACT entry 0x426fd4 with the engine's worker thread running in the modern CPU
        // configuration (reverse/evidence/cgact_pixels.tsv): every pixel operation Euphoria uses,
        // replayed through the command pipeline and read back through a COPY2 snapshot.
        let table = screen_copy_table();
        let mut cases = 0;
        for line in include_str!("../../../../reverse/evidence/cgact_pixels.tsv").lines() {
            if line.starts_with('#') || line.starts_with("case\t") {
                continue;
            }
            let mut fields = line.split('\t');
            let name = fields.next().unwrap();
            let layers = fields.next().unwrap();
            let command = fields.next().unwrap();
            let check = fields.next().unwrap();
            let width: u32 = fields.next().unwrap().parse().unwrap();
            let height: u32 = fields.next().unwrap().parse().unwrap();
            let expected = pixels_of(fields.next().unwrap());
            let mut store = TextureStore::new(
                Box::new(MemSource::new(Codec::Cp932)),
                Codec::Cp932,
                Vec::new(),
            );
            let mut events = Vec::new();
            let mut sizes = Vec::new();
            for layer in layers.split('|') {
                let mut parts = layer.split(':');
                let layer_name = parts.next().unwrap();
                let (lw, lh) = parts.next().unwrap().split_once('x').unwrap();
                let (lw, lh): (u32, u32) = (lw.parse().unwrap(), lh.parse().unwrap());
                let asset = format!("src-{layer_name}").into_bytes();
                store.insert_rgba(&asset, lw, lh, pixels_of(parts.next().unwrap()));
                sizes.push((asset.clone(), lw, lh));
                events.push(call(
                    1,
                    "CG",
                    vec![
                        arg(
                            &table,
                            "CG",
                            "ID",
                            Value::Str(layer_name.as_bytes().to_vec()),
                        ),
                        arg(&table, "CG", "Z", Value::Int(0)),
                        arg(&table, "CG", "FILE", Value::Str(asset)),
                    ],
                ));
            }
            let cgact = call(
                1,
                "CGACT",
                command
                    .split(' ')
                    .map(|token| {
                        let (key, value) = token.split_once('=').unwrap();
                        let value = if key.starts_with("ID") {
                            Value::Str(value.as_bytes().to_vec())
                        } else {
                            Value::Int(value.parse().unwrap())
                        };
                        arg(&table, "CGACT", key, value)
                    })
                    .collect(),
            );

            let mut config = GfxConfig::new(Viewport::new(16, 16));
            config.clear = yu_gfx::Clear::explicit([0; 4]);
            let mut gfx = GfxState::new(table.clone(), config);
            gfx.set_resident_assets(store.resident_assets());
            for (asset, lw, lh) in &sizes {
                gfx.set_asset_size(
                    asset,
                    SizeU32 {
                        width: *lw,
                        height: *lh,
                    },
                );
            }
            gfx.consume_events(&events);
            gfx.consume_events(&[cgact]);
            // Freeze the operated buffer the way the engine records it: COPY2 into a probe layer,
            // materialised by the soft renderer's snapshot path (image ops run at that point).
            gfx.consume_events(&[call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(check.as_bytes().to_vec())),
                    arg(&table, "CGACT", "ID2", Value::Str(b"__probe".to_vec())),
                    arg(&table, "CGACT", "COPY2", Value::Int(1)),
                ],
            )]);
            let probe = yu_gfx::path::normalize(b"__probe", None, false).path;
            let yu_gfx::TextureRef::Snapshot(id) = gfx.layer(&probe).unwrap().texture else {
                panic!("{name}: probe snapshot missing");
            };
            let image = if gpu {
                let mut renderer = yu_render::wgpu::WgpuRenderer::new(store).unwrap();
                renderer.render_frame(&gfx.frame()).unwrap();
                renderer
                    .read_snapshot(id)
                    .unwrap_or_else(|| panic!("{name}: probe pixels"))
            } else {
                let mut renderer = SoftRenderer::new(store);
                renderer.render_frame(&gfx.frame());
                renderer
                    .snapshot_surface_arc(id)
                    .map(|surface| (*surface).clone())
                    .unwrap_or_else(|| panic!("{name}: probe pixels"))
            };
            assert_eq!((image.width, image.height), (width, height), "{name}");
            assert_eq!(image.rgba, expected, "{name}");
            cases += 1;
        }
        assert_eq!(cases, 97);
    }

    #[test]
    fn size4_zero_ratio_has_no_result() {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
        let mut store = patch_store(&Surface::new(3, 3, [9, 8, 7, 255]));
        store.insert_rgba(
            b"size4-input",
            3,
            3,
            (0..9)
                .flat_map(|i| [i + 1, i + 11, i + 21, i + 31])
                .collect(),
        );
        gfx.set_resident_assets(store.resident_assets());
        gfx.set_asset_size(
            b"size4-input",
            SizeU32 {
                width: 3,
                height: 3,
            },
        );
        gfx.consume_events(&[
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"OUT".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(b"size4-input".to_vec())),
                ],
            ),
            VmEvent::FrameStart { frame: 1 },
            call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"OUT".to_vec())),
                    arg(&table, "CGACT", "SIZE4", Value::Int(4)),
                    arg(&table, "CGACT", "SX", Value::Int(5)),
                    arg(&table, "CGACT", "SY", Value::Int(4)),
                ],
            ),
            VmEvent::FrameEnd { frame: 1 },
        ]);
        assert!(gfx.images().is_empty());
        let path = yu_gfx::path::normalize(b"OUT", None, false).path;
        let before = gfx.layer_surface(&path);
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 2 },
            call(
                2,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"OUT".to_vec())),
                    arg(&table, "CGACT", "SIZE2", Value::Int(1)),
                    arg(&table, "CGACT", "SX", Value::Int(3)),
                    arg(&table, "CGACT", "SY", Value::Int(3)),
                ],
            ),
            VmEvent::FrameEnd { frame: 2 },
        ]);
        assert!(gfx.images().is_empty());
        assert_eq!(gfx.layer_surface(&path), before);
        assert_eq!(
            gfx.query_info(
                "CGINFO",
                &[
                    arg(&table, "CGINFO", "ID", Value::Str(b"OUT".to_vec())),
                    arg(&table, "CGINFO", "SX", Value::Int(1)),
                ]
            )
            .ok(),
            Some(Value::Int(3))
        );
    }

    fn cgact_saido_state(set: i64) -> GfxState {
        let table = screen_copy_table();
        let mut config = GfxConfig::new(Viewport::new(1, 1));
        config.clear = yu_gfx::Clear::explicit([0; 4]);
        let mut gfx = GfxState::new(table.clone(), config);
        gfx.set_asset_size(
            b"saido-input",
            SizeU32 {
                width: 1,
                height: 1,
            },
        );
        gfx.consume_events(&[
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"OUT".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(b"saido-input".to_vec())),
                ],
            ),
            VmEvent::FrameStart { frame: 1 },
            call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"OUT".to_vec())),
                    arg(&table, "CGACT", "SAIDO", Value::Int(1)),
                    arg(&table, "CGACT", "SET", Value::Int(set)),
                ],
            ),
            VmEvent::FrameEnd { frame: 1 },
        ]);
        gfx
    }

    fn cgact_saido_store() -> TextureStore {
        let mut store = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        store.insert_rgba(b"saido-input", 1, 1, [250, 100, 10, 255].to_vec());
        store
    }

    fn expected_saido_rgba(set: i64) -> Vec<u8> {
        match set {
            0 => vec![120, 120, 120, 255],
            32 => vec![152, 115, 92, 255],
            127 => vec![248, 100, 10, 255],
            128 => vec![250, 100, 10, 255],
            129 => vec![251, 99, 9, 255],
            200 | 255 | 256 => vec![254, 99, 6, 255],
            _ => unreachable!(),
        }
    }

    #[test]
    fn soft_cgact_saido_covers_full_set_domain() {
        let mut renderer = SoftRenderer::new(cgact_saido_store());
        for set in [0, 32, 127, 128, 129, 200, 255, 256] {
            let gfx = cgact_saido_state(set);
            assert_eq!(
                renderer.render_frame(&gfx.frame()).surface.rgba,
                expected_saido_rgba(set),
                "set={set}"
            );
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn gpu_cgact_saido_covers_full_set_domain() {
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(cgact_saido_store()).unwrap();
        for set in [0, 32, 127, 128, 129, 200, 255, 256] {
            let gfx = cgact_saido_state(set);
            assert_eq!(
                renderer.render_frame(&gfx.frame()).unwrap().surface.rgba,
                expected_saido_rgba(set),
                "set={set}"
            );
        }
    }

    fn cgact_transition_store() -> TextureStore {
        let mut store = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        store.insert_rgba(b"transition-a", 1, 1, [0, 0, 255, 255].to_vec());
        store.insert_rgba(b"transition-b", 1, 1, [255, 0, 0, 255].to_vec());
        store.insert_rgba(
            b"transition-a2",
            2,
            1,
            [0, 0, 255, 255, 91, 92, 93, 94].to_vec(),
        );
        store.insert_rgba(
            b"transition-b2",
            2,
            1,
            [255, 0, 0, 255, 81, 82, 83, 84].to_vec(),
        );
        store.insert_rgba(b"transition-target", 1, 1, [17, 23, 31, 255].to_vec());
        store
    }

    fn cgact_transition_state(set: i64, anchored: bool) -> GfxState {
        cgact_transition_state_sized(set, anchored, 1)
    }

    fn cgact_transition_state_sized(set: i64, anchored: bool, target_width: u32) -> GfxState {
        let table = screen_copy_table();
        let mut config = GfxConfig::new(Viewport::new(target_width, 1));
        config.clear = yu_gfx::Clear::explicit([9, 11, 13, 255]);
        let mut gfx = GfxState::new(table.clone(), config);
        for ((id, file), e) in [
            ((b"A".as_slice(), b"transition-a".as_slice()), 0),
            ((b"B".as_slice(), b"transition-b".as_slice()), 0),
            ((b"OUT".as_slice(), b"transition-target".as_slice()), 1),
        ] {
            gfx.set_asset_size(
                file,
                SizeU32 {
                    width: target_width,
                    height: 1,
                },
            );
            gfx.consume_events(&[call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(file.to_vec())),
                    arg(&table, "CG", "E", Value::Int(e)),
                ],
            )]);
        }
        let mut args = vec![
            arg(&table, "CGACT", "ID", Value::Str(b"A".to_vec())),
            arg(&table, "CGACT", "ID2", Value::Str(b"B".to_vec())),
            arg(&table, "CGACT", "ID3", Value::Str(b"OUT".to_vec())),
            arg(&table, "CGACT", "TRANSITION", Value::Int(1)),
            arg(&table, "CGACT", "SET", Value::Int(set)),
        ];
        if anchored {
            args.push(arg(&table, "CGACT", "X", Value::Int(0)));
            args.push(arg(&table, "CGACT", "Y", Value::Int(0)));
        }
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 1 },
            call(1, "CGACT", args),
            VmEvent::FrameEnd { frame: 1 },
        ]);
        gfx
    }

    #[derive(Clone, Copy, Debug)]
    enum TransitionSource {
        Asset,
        Copy,
        Crop,
        Fill,
        Text,
        Group,
        Screen,
    }

    const TRANSITION_SOURCES: [TransitionSource; 7] = [
        TransitionSource::Asset,
        TransitionSource::Copy,
        TransitionSource::Crop,
        TransitionSource::Fill,
        TransitionSource::Text,
        TransitionSource::Group,
        TransitionSource::Screen,
    ];

    fn cgact_transition_composite_state(
        set: i64,
        anchored: bool,
        source: TransitionSource,
    ) -> GfxState {
        let table = screen_copy_table();
        let mut config = GfxConfig::new(Viewport::new(1, 1));
        config.clear = yu_gfx::Clear::explicit([9, 11, 13, 255]);
        let mut gfx = GfxState::new(table.clone(), config);
        if matches!(source, TransitionSource::Text) {
            gfx.set_text_rasterizer(|draw| {
                let pixel = match draw.bytes.as_slice() {
                    b"A" => [0, 0, 255, 255],
                    b"B" => [255, 0, 0, 255],
                    _ => return None,
                };
                let placement = yu_render::core::GlyphPlacement {
                    x: draw.x as i32,
                    y: draw.y as i32,
                    blend: false,
                    image: Arc::new(yu_font::GlyphImage {
                        width: 1,
                        height: 1,
                        left: 0,
                        top: 0,
                        advance: 512,
                        rgba: pixel.to_vec(),
                    }),
                };
                Some(crate::engine::text_paint(vec![placement]))
            });
        }
        let specs: [(&[u8], &[u8], &[u8]); 2] =
            [(b"transition-a", b"A", b"A"), (b"transition-b", b"B", b"B")];
        for (file, dest, byte) in specs {
            gfx.set_asset_size(
                file,
                SizeU32 {
                    width: 1,
                    height: 1,
                },
            );
            let source_id: &[u8] = match source {
                TransitionSource::Text => b"TEXT",
                TransitionSource::Group => b"GROUP/",
                TransitionSource::Screen => b"SRC",
                _ => unreachable!(),
            };
            let create_id = if matches!(source, TransitionSource::Group) {
                b"GROUP/PIXEL".as_slice()
            } else {
                source_id
            };
            let mut create = vec![
                arg(&table, "CG", "ID", Value::Str(create_id.to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(
                    &table,
                    "CG",
                    "FILE",
                    Value::Str(
                        if matches!(source, TransitionSource::Text | TransitionSource::Group) {
                            Vec::new()
                        } else {
                            file.to_vec()
                        },
                    ),
                ),
                arg(
                    &table,
                    "CG",
                    "E",
                    Value::Int(i64::from(matches!(
                        source,
                        TransitionSource::Group | TransitionSource::Screen
                    ))),
                ),
            ];
            if matches!(source, TransitionSource::Text | TransitionSource::Group) {
                create.push(arg(&table, "CG", "SX", Value::Int(1)));
                create.push(arg(&table, "CG", "SY", Value::Int(1)));
            }
            if matches!(source, TransitionSource::Group) {
                gfx.consume_events(&[call(
                    1,
                    "CG",
                    vec![
                        arg(&table, "CG", "ID", Value::Str(b"GROUP/".to_vec())),
                        arg(&table, "CG", "Z", Value::Int(0)),
                        arg(&table, "CG", "E", Value::Int(1)),
                        arg(&table, "CG", "SX", Value::Int(1)),
                        arg(&table, "CG", "SY", Value::Int(1)),
                    ],
                )]);
            }
            gfx.consume_events(&[call(1, "CG", create)]);
            if matches!(source, TransitionSource::Group) {
                gfx.consume_events(&[call(
                    1,
                    "CGACT",
                    vec![
                        arg(&table, "CGACT", "ID", Value::Str(create_id.to_vec())),
                        arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                        arg(
                            &table,
                            "CGACT",
                            "SET",
                            Value::Int(if byte == b"A" { 0xff0000ff } else { 0xffff0000 }),
                        ),
                    ],
                )]);
            }
            match source {
                TransitionSource::Text => {
                    gfx.consume_events(&[call(
                        1,
                        "CGACT",
                        vec![
                            arg(&table, "CGACT", "ID", Value::Str(source_id.to_vec())),
                            arg(&table, "CGACT", "TEXT", Value::Int(1)),
                            arg(&table, "CGACT", "SETSTR", Value::Str(byte.to_vec())),
                        ],
                    )]);
                    gfx.consume_events(&[call(
                        1,
                        "CGACT",
                        vec![
                            arg(&table, "CGACT", "ID", Value::Str(source_id.to_vec())),
                            arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                            arg(&table, "CGACT", "COPY2", Value::Int(1)),
                        ],
                    )]);
                }
                TransitionSource::Group => {
                    gfx.consume_events(&[
                        call(
                            1,
                            "CGACT",
                            vec![
                                arg(&table, "CGACT", "ID", Value::Str(source_id.to_vec())),
                                arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                                arg(&table, "CGACT", "COPY2", Value::Int(1)),
                            ],
                        ),
                        call(
                            1,
                            "CG",
                            vec![
                                arg(&table, "CG", "ID", Value::Str(source_id.to_vec())),
                                arg(&table, "CG", "E", Value::Int(0)),
                            ],
                        ),
                    ]);
                }
                TransitionSource::Screen => {
                    gfx.consume_events(&[
                        call(
                            1,
                            "CGACT",
                            vec![
                                arg(&table, "CGACT", "ID", Value::Str(b":/W0/".to_vec())),
                                arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                                arg(&table, "CGACT", "COPY2", Value::Int(1)),
                            ],
                        ),
                        call(
                            1,
                            "CG",
                            vec![
                                arg(&table, "CG", "ID", Value::Str(source_id.to_vec())),
                                arg(&table, "CG", "E", Value::Int(0)),
                            ],
                        ),
                    ]);
                }
                _ => unreachable!(),
            }
            gfx.consume_events(&[call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(dest.to_vec())),
                    arg(&table, "CG", "E", Value::Int(0)),
                ],
            )]);
        }
        gfx.set_asset_size(
            b"transition-target",
            SizeU32 {
                width: 1,
                height: 1,
            },
        );
        gfx.consume_events(&[call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"OUT".to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(
                    &table,
                    "CG",
                    "FILE",
                    Value::Str(b"transition-target".to_vec()),
                ),
                arg(&table, "CG", "E", Value::Int(1)),
            ],
        )]);
        let mut args = vec![
            arg(&table, "CGACT", "ID", Value::Str(b"A".to_vec())),
            arg(&table, "CGACT", "ID2", Value::Str(b"B".to_vec())),
            arg(&table, "CGACT", "ID3", Value::Str(b"OUT".to_vec())),
            arg(&table, "CGACT", "TRANSITION", Value::Int(1)),
            arg(&table, "CGACT", "SET", Value::Int(set)),
        ];
        if anchored {
            args.push(arg(&table, "CGACT", "X", Value::Int(0)));
            args.push(arg(&table, "CGACT", "Y", Value::Int(0)));
        }
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 2 },
            call(2, "CGACT", args),
            VmEvent::FrameEnd { frame: 2 },
        ]);
        gfx
    }

    fn cgact_transition_variant_state(
        set: i64,
        anchored: bool,
        source: TransitionSource,
    ) -> GfxState {
        if matches!(source, TransitionSource::Asset) {
            return cgact_transition_state(set, anchored);
        }
        if matches!(
            source,
            TransitionSource::Text | TransitionSource::Group | TransitionSource::Screen
        ) {
            return cgact_transition_composite_state(set, anchored, source);
        }
        let table = screen_copy_table();
        let mut config = GfxConfig::new(Viewport::new(1, 1));
        config.clear = yu_gfx::Clear::explicit([9, 11, 13, 255]);
        let mut gfx = GfxState::new(table.clone(), config);
        let target = |id: &[u8]| arg(&table, "CGACT", "ID", Value::Str(id.to_vec()));
        if matches!(source, TransitionSource::Fill) {
            for (id, color) in [(b"A".as_slice(), 0xff0000ffi64), (b"B", 0xffff0000)] {
                gfx.consume_events(&[call(
                    1,
                    "CG",
                    vec![
                        arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                        arg(&table, "CG", "Z", Value::Int(0)),
                        arg(&table, "CG", "FILE", Value::Str(Vec::new())),
                        arg(&table, "CG", "E", Value::Int(0)),
                    ],
                )]);
                gfx.consume_events(&[call(
                    1,
                    "CGACT",
                    vec![
                        target(id),
                        arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                        arg(&table, "CGACT", "SET", Value::Int(color)),
                    ],
                )]);
            }
        } else {
            for (id, file) in [
                (b"A2".as_slice(), b"transition-a2".as_slice()),
                (b"B2", b"transition-b2"),
            ] {
                gfx.set_asset_size(
                    file,
                    SizeU32 {
                        width: 2,
                        height: 1,
                    },
                );
                gfx.consume_events(&[call(
                    1,
                    "CG",
                    vec![
                        arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                        arg(&table, "CG", "Z", Value::Int(0)),
                        arg(&table, "CG", "FILE", Value::Str(file.to_vec())),
                    ],
                )]);
            }
            for (original, dest) in [(b"A2".as_slice(), b"A".as_slice()), (b"B2", b"B")] {
                let mut args = vec![
                    arg(&table, "CGACT", "ID", Value::Str(original.to_vec())),
                    arg(&table, "CGACT", "ID2", Value::Str(dest.to_vec())),
                    arg(
                        &table,
                        "CGACT",
                        if matches!(source, TransitionSource::Crop) {
                            "COPY2"
                        } else {
                            "COPY"
                        },
                        Value::Int(1),
                    ),
                ];
                if matches!(source, TransitionSource::Crop) {
                    for key in ["X", "Y", "X2", "Y2"] {
                        args.push(arg(&table, "CGACT", key, Value::Int(0)));
                    }
                }
                gfx.consume_events(&[call(1, "CGACT", args)]);
            }
            for id in [b"A2".as_slice(), b"B2", b"A", b"B"] {
                gfx.consume_events(&[call(
                    1,
                    "CG",
                    vec![
                        arg(&table, "CG", "ID", Value::Str(id.to_vec())),
                        arg(&table, "CG", "E", Value::Int(0)),
                    ],
                )]);
            }
        }
        gfx.set_asset_size(
            b"transition-target",
            SizeU32 {
                width: 1,
                height: 1,
            },
        );
        gfx.consume_events(&[call(
            1,
            "CG",
            vec![
                arg(&table, "CG", "ID", Value::Str(b"OUT".to_vec())),
                arg(&table, "CG", "Z", Value::Int(0)),
                arg(
                    &table,
                    "CG",
                    "FILE",
                    Value::Str(b"transition-target".to_vec()),
                ),
                arg(&table, "CG", "E", Value::Int(1)),
            ],
        )]);
        let mut args = vec![
            target(b"A"),
            arg(&table, "CGACT", "ID2", Value::Str(b"B".to_vec())),
            arg(&table, "CGACT", "ID3", Value::Str(b"OUT".to_vec())),
            arg(&table, "CGACT", "TRANSITION", Value::Int(1)),
            arg(&table, "CGACT", "SET", Value::Int(set)),
        ];
        if anchored {
            args.push(arg(&table, "CGACT", "X", Value::Int(0)));
            args.push(arg(&table, "CGACT", "Y", Value::Int(0)));
        }
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 2 },
            call(2, "CGACT", args),
            VmEvent::FrameEnd { frame: 2 },
        ]);
        gfx
    }

    /// `reverse/evidence/cpu_blend_transition.tsv` (real CGACT TRANSITION handler, 1x1 target):
    /// the output pixel for `T = set`. `T = 127` is `127`, the scalar tail of the kernel, not the
    /// `pavgb` pair value `128`.
    fn expected_transition_rgba_for(_source: TransitionSource, set: i64, _gpu: bool) -> Vec<u8> {
        expected_transition_rgba(set)
    }

    fn expected_transition_rgba(set: i64) -> Vec<u8> {
        let text = include_str!("../../../../reverse/evidence/cpu_blend_transition.tsv");
        for line in text.lines().skip(1).filter(|line| !line.is_empty()) {
            let mut columns = line.split('\t');
            let pair: u8 = columns.next().unwrap().parse().unwrap();
            let width: u32 = columns.next().unwrap().parse().unwrap();
            let t: i64 = columns.next().unwrap().parse().unwrap();
            if pair == 0 && width == 1 && t == set {
                return columns
                    .next()
                    .unwrap()
                    .split(',')
                    .map(|v| v.parse().unwrap())
                    .collect();
            }
        }
        panic!("no 1x1 transition evidence for T={set}");
    }

    #[test]
    fn soft_cgact_transition_matches_0474_vectors() {
        let mut renderer = SoftRenderer::new(cgact_transition_store());
        for set in [63, 127, 200] {
            for source in TRANSITION_SOURCES {
                for anchored in [false, true] {
                    renderer.reset();
                    let gfx = cgact_transition_variant_state(set, anchored, source);
                    assert_eq!(
                        renderer.render_frame(&gfx.frame()).surface.rgba,
                        expected_transition_rgba_for(source, set, false),
                        "set={set} source={source:?} anchored={anchored}"
                    );
                }
            }
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn gpu_cgact_transition_matches_0474_vectors() {
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(cgact_transition_store()).unwrap();
        for set in [63, 127, 200] {
            for source in TRANSITION_SOURCES {
                for anchored in [false, true] {
                    renderer.reset();
                    let gfx = cgact_transition_variant_state(set, anchored, source);
                    assert_eq!(
                        renderer.render_frame(&gfx.frame()).unwrap().surface.rgba,
                        expected_transition_rgba_for(source, set, true),
                        "set={set} source={source:?} anchored={anchored}"
                    );
                }
            }
        }
        renderer.reset();
        for (key, pixel) in [
            (b"transition-a".as_slice(), [0, 0, 255, 255]),
            (b"transition-b", [255, 0, 0, 255]),
            (b"transition-target", [17, 23, 31, 255]),
        ] {
            renderer
                .textures_mut()
                .insert_rgba(key, 2, 1, pixel.repeat(2));
        }
        let gfx = cgact_transition_state_sized(127, false, 2);
        assert_eq!(
            renderer.render_frame(&gfx.frame()).unwrap().surface.rgba,
            [128, 0, 128, 255].repeat(2),
            "even target rows keep the paired pavgb midpoint"
        );
    }

    fn screen_group_image_op_state() -> GfxState {
        let table = screen_copy_table();
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(1, 1)));
        gfx.set_asset_size(
            b"transition-a",
            SizeU32 {
                width: 1,
                height: 1,
            },
        );
        gfx.consume_events(&[
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"SRC".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(b"transition-a".to_vec())),
                    arg(&table, "CG", "E", Value::Int(1)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b":/W0/".to_vec())),
                    arg(&table, "CGACT", "RECTPAINT3", Value::Int(1)),
                    arg(&table, "CGACT", "SET", Value::Int(0xffff0000)),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b":/W0/".to_vec())),
                    arg(&table, "CGACT", "ROTATION", Value::Int(1)),
                    arg(&table, "CGACT", "SET", Value::Int(90)),
                ],
            ),
        ]);
        gfx
    }

    fn check_screen_group_image_ops(frame: &CompositorFrame, surface: &Surface) {
        assert_eq!(surface.rgba, [0, 0, 255, 255]);
        assert_eq!(
            frame
                .diagnostics
                .iter()
                .filter(|diag| diag.code == yu_gfx::error::code::IMAGEOP_UNSUPPORTED)
                .count(),
            1,
            "identical unsupported group writes share one diagnostic"
        );
    }

    #[test]
    fn soft_screen_group_image_ops_preserve_visible_layers() {
        let mut renderer = SoftRenderer::new(cgact_transition_store());
        let gfx = screen_group_image_op_state();
        let out = renderer.render_frame(&gfx.frame());
        check_screen_group_image_ops(&gfx.frame(), &out.surface);
    }

    /// `render_compositor_vectors.json` `r1_r2_nested_group_and_flag7e.empty_group_root_pixels`:
    /// a visible sized group with no children still owns its canvas — the engine zeroes it and
    /// covers its parent with it, so the pixel under an empty 1x1 group turns black over the grey
    /// background while the rest of the root keeps the background.
    #[test]
    fn empty_visible_group_covers_its_parent_with_black() {
        use crate::test_evidence::{get, ints, rows};
        let evidence = rows(include_str!(
            "../../../../reverse/evidence/render_compositor_vectors.flat.tsv"
        ));
        let expected: Vec<[u8; 4]> = ints(get(
            &evidence,
            "r1_r2_nested_group_and_flag7e.empty_group_root_pixels",
        ))
        .chunks(4)
        .map(|px| std::array::from_fn(|c| px[c] as u8))
        .collect();
        let table = screen_copy_table();
        let mut store = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        store.insert_rgba(b"gray", 2, 2, [100, 100, 100, 255].repeat(4));
        let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(2, 2)));
        gfx.set_resident_assets(store.resident_assets());
        gfx.set_asset_size(
            b"gray",
            SizeU32 {
                width: 2,
                height: 2,
            },
        );
        gfx.consume_events(&[
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"BG".to_vec())),
                    arg(&table, "CG", "FILE", Value::Str(b"gray".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "E", Value::Int(1)),
                ],
            ),
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"G/".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(1)),
                    arg(&table, "CG", "SX", Value::Int(1)),
                    arg(&table, "CG", "SY", Value::Int(1)),
                    arg(&table, "CG", "X", Value::Int(0)),
                    arg(&table, "CG", "Y", Value::Int(0)),
                    arg(&table, "CG", "E", Value::Int(1)),
                ],
            ),
            VmEvent::FrameEnd { frame: 1 },
        ]);
        let frame = gfx.frame();
        let group = yu_gfx::path::normalize(b"G/", None, false).path;
        assert!(
            frame.passes.iter().any(|pass| {
                matches!(&pass.target, yu_gfx::PassTarget::Offscreen(id) if *id == group)
            }),
            "the empty group keeps its offscreen canvas"
        );
        let out = SoftRenderer::new(store).render_frame(&frame);
        let report = &out.report;
        assert!(
            report.skipped_ops_total == 0
                && report.failed_targets.is_empty()
                && report.missing_assets.is_empty(),
            "{report:?}"
        );
        for (n, px) in expected.into_iter().enumerate() {
            // The engine's root keeps the composed alpha (0 under the group); the presented
            // surface is opaque, so the comparison is on the colour bytes.
            let got = out.surface.pixel((n % 2) as u32, (n / 2) as u32).unwrap();
            assert_eq!(&got[..3], &px[..3], "pixel {n}");
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn gpu_screen_group_image_ops_preserve_visible_layers() {
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(cgact_transition_store()).unwrap();
        let gfx = screen_group_image_op_state();
        let out = renderer.render_frame(&gfx.frame()).unwrap();
        check_screen_group_image_ops(&gfx.frame(), &out.surface);
    }

    fn masked_transition_store() -> TextureStore {
        let mut store = patch_store(&Surface::new(2, 2, [255; 4]));
        // 0.474 CPU compositor samples mask Blue channel (BGRA byte 0); keep R=230 distinct from B.
        let mask = [0, 64, 128, 255].map(|b| [230, 11, b, 255]);
        store.insert_rgba(b"mask", 2, 2, mask.concat());
        store
    }

    fn check_masked_transition(
        assets: Option<yu_gfx::ResidentAssets>,
        exact: bool,
        mut render: impl FnMut(&CompositorFrame) -> Arc<Surface>,
    ) {
        let table = screen_copy_table();
        let mut config = GfxConfig::new(Viewport::new(2, 2));
        config.clear = yu_gfx::Clear::explicit([0, 0, 0, 255]);
        let mut gfx = GfxState::new(table.clone(), config);
        let resident = assets.is_some();
        if let Some(assets) = assets {
            gfx.set_resident_assets(assets);
        }
        let cg = |key, value| arg(&table, "CG", key, value);
        gfx.consume_events(&[
            call(
                0,
                "CG",
                vec![
                    cg("ID", Value::Str(b"hidden".to_vec())),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(b"mask".to_vec())),
                    cg("A", Value::Int(0)),
                ],
            ),
            call(
                0,
                "CG",
                vec![
                    cg("ID", Value::Str(b"src".to_vec())),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(b"patch".to_vec())),
                    cg("TID", Value::Str(b"hidden".to_vec())),
                    cg("TA", Value::Int(64)),
                ],
            ),
        ]);
        // render_compositor_vectors_game `r2_cg_tid_ta_mask_pixels` (real compositor on the game
        // build; identical to the SDK run): the opaque job reads every mask channel byte at TA=64,
        // so the screen is (B=255, G=0, R=LUT[R]) per pixel and the destination alpha survives;
        // progress 0 draws nothing, 256 everything.
        let evidence = crate::test_evidence::rows(include_str!(
            "../../../../reverse/evidence/render_compositor_vectors_game.flat.tsv"
        ));
        let base = "r2_cg_tid_ta_mask_pixels";
        let names = [
            "t0",
            "t128",
            "t128_horizontal",
            "t128_vertical",
            "t128_reverse",
            "t256",
        ];
        let action_of = |name: &str| match name {
            "t128_horizontal" => Some("HORIZONTAL"),
            "t128_vertical" => Some("VERTICAL"),
            "t128_reverse" => Some("REVERSE"),
            _ => None,
        };
        for (i, name) in names.into_iter().enumerate() {
            let t = crate::test_evidence::int(crate::test_evidence::get(
                &evidence,
                &format!("{base}.{name}.progress"),
            ));
            let action = action_of(name);
            let mut expected = crate::test_evidence::nested_u8(crate::test_evidence::get(
                &evidence,
                &format!("{base}.{name}.pixels"),
            ));
            if !exact && name == "t128_reverse" {
                assert_eq!(
                    expected[6], 96,
                    "GPU residual vector moved; update the note"
                );
                expected[6] = 97;
            }
            let frame = i as u64 + 1;
            gfx.consume_events(&[
                VmEvent::FrameStart { frame },
                call(
                    frame,
                    "CG",
                    vec![
                        cg("ID", Value::Str(b"src".to_vec())),
                        cg("T", Value::Int(t)),
                    ],
                ),
            ]);
            if let Some(action) = action {
                gfx.consume_events(&[call(
                    frame,
                    "CGACT",
                    vec![
                        arg(&table, "CGACT", "ID", Value::Str(b"hidden".to_vec())),
                        arg(&table, "CGACT", action, Value::Int(1)),
                    ],
                )]);
            }
            gfx.consume_events(&[VmEvent::FrameEnd { frame }]);
            if resident {
                assert!(
                    gfx.images().is_empty(),
                    "resident mask replay at frame {frame}"
                );
            }
            let screen = render(&gfx.frame());
            assert_eq!(
                screen.rgba, expected,
                "frame={frame} T={t} action={action:?}"
            );
        }
    }

    #[test]
    fn soft_masked_transition_pixels() {
        let mut renderer = SoftRenderer::new(masked_transition_store());
        for assets in [None, Some(renderer.textures().resident_assets())] {
            check_masked_transition(assets, true, |frame| renderer.render_frame(frame).surface);
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn gpu_masked_transition_pixels() {
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(masked_transition_store()).unwrap();
        renderer.set_defer_snapshots(true);
        for assets in [None, Some(renderer.textures_mut().resident_assets())] {
            check_masked_transition(assets, false, |frame| {
                renderer.render_frame(frame).unwrap().surface
            });
        }
    }

    /// The GPU backends keep their explicit fixed-function contract (vertex-alpha modulated
    /// texture alpha for every image layer), recorded here as plain values.
    /// The GPU path keeps the engine's colour bytes and writes the fixed-function alpha of
    /// its blend state (RE-GOAL.md "D3D9/GPU paths", RE-EUPHORIA.md §8.3.5): a fragment of
    /// weight `a` over the opaque background leaves alpha `255·(1 − a + a²)` under Normal
    /// (`SRCALPHA/INVSRCALPHA` on both channels), `255` under Add and Screen, and
    /// `255·(1 − a)` under Subtract (`ZERO/INVSRCCOLOR/REVSUBTRACT`). The per-pixel Normal
    /// pipeline takes the kernel weight over 256 (`eff = sa + 1` at full layer alpha, otherwise
    /// `((sa·A) >> 8) + 1`); the other modes use the 8-bit source alpha `round(sa·A/255)`
    /// over 255.
    fn gpu_contract_alpha(mode: i64, src_alpha: u8, layer_alpha: i64) -> u8 {
        let layer8 = layer_alpha.clamp(0, 255) as f64;
        let a = if mode == 0 {
            let eff = if layer_alpha >= 256 {
                i32::from(src_alpha) + 1
            } else {
                ((i32::from(src_alpha) * layer8 as i32) >> 8 & 0xff) + 1
            };
            f64::from(eff) / 256.0
        } else {
            f64::from((f64::from(src_alpha) * layer8 / 255.0).round() as u8) / 255.0
        };
        let value = match mode {
            0 => 255.0 * (1.0 - a + a * a),
            2 => 255.0 * (1.0 - a),
            _ => 255.0,
        };
        value.round().clamp(0.0, 255.0) as u8
    }

    fn check_blend_pixels_gpu_contract(
        mut render: impl FnMut(&CompositorFrame, &Surface) -> Arc<Surface>,
    ) {
        let alphas = [0u8, 85, 128, 255];
        let pixels = Surface {
            width: 4,
            height: 1,
            rgba: alphas.map(|a| [180, 90, 90, a]).concat(),
        };
        let bg = [60, 120, 180, 255];
        for (mode, expected) in [
            (
                0,
                [
                    bg,
                    [100, 110, 150, 255],
                    [120, 105, 135, 255],
                    [180, 90, 90, 255],
                ],
            ),
            (
                1,
                [
                    bg,
                    [120, 150, 210, 255],
                    [150, 165, 225, 255],
                    [240, 210, 255, 255],
                ],
            ),
            (
                2,
                [
                    bg,
                    [46, 106, 159, 255],
                    [39, 99, 148, 255],
                    [18, 78, 116, 255],
                ],
            ),
            (
                5,
                [
                    bg,
                    [106, 136, 189, 255],
                    [129, 144, 193, 255],
                    [198, 168, 206, 255],
                ],
            ),
        ] {
            let frame = patch_frame(4, 1, b"patch", mode, 256, yu_gfx::FilterMode::Point);
            let screen = render(&frame, &pixels);
            for (x, rgba) in expected.into_iter().enumerate() {
                let got = screen.pixel(x as u32, 0).expect("pixel");
                assert_eq!(&got[..3], &rgba[..3], "MODE={mode}, x={x}");
                let alpha = gpu_contract_alpha(mode, alphas[x], 256);
                assert!(
                    got[3].abs_diff(alpha) <= 1,
                    "MODE={mode}, x={x}: alpha {} vs contract {alpha}",
                    got[3]
                );
            }
        }
        let opaque = Surface::new(1, 1, [180, 90, 90, 255]);
        for (mode, alpha, expected) in [
            (0, 0, bg),
            (0, 85, [100, 110, 150, 255]),
            (1, 85, [120, 150, 210, 255]),
            (2, 85, [46, 106, 159, 255]),
        ] {
            let frame = patch_frame(1, 1, b"patch", mode, alpha, yu_gfx::FilterMode::Point);
            let got = render(&frame, &opaque).pixel(0, 0).expect("pixel");
            assert_eq!(&got[..3], &expected[..3], "MODE={mode}, A={alpha}");
            let want = gpu_contract_alpha(mode, 255, alpha);
            assert!(
                got[3].abs_diff(want) <= 1,
                "MODE={mode}, A={alpha}: alpha {} vs contract {want}",
                got[3]
            );
        }
    }

    fn png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc = !0u32;
        for &byte in &out[start..] {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    0xedb8_8320 ^ (crc >> 1)
                } else {
                    crc >> 1
                };
            }
        }
        out.extend_from_slice(&(!crc).to_be_bytes());
    }

    /// Minimal 8-bit PNG (no interlace, stored deflate blocks) in colour type 6 (RGBA) or 2 (RGB).
    fn png(width: u32, height: u32, rgba: &[u8], alpha: bool) -> Vec<u8> {
        let channels = if alpha { 4 } else { 3 };
        let mut raw = Vec::with_capacity((width as usize * channels + 1) * height as usize);
        for y in 0..height as usize {
            raw.push(0);
            for x in 0..width as usize {
                let i = (y * width as usize + x) * 4;
                raw.extend_from_slice(&rgba[i..i + 3]);
                if alpha {
                    raw.push(rgba[i + 3]);
                }
            }
        }
        let mut zlib = vec![0x78, 0x01];
        let mut offset = 0;
        loop {
            let n = (raw.len() - offset).min(65535);
            let last = offset + n == raw.len();
            zlib.push(u8::from(last));
            zlib.extend_from_slice(&(n as u16).to_le_bytes());
            zlib.extend_from_slice(&(!(n as u16)).to_le_bytes());
            zlib.extend_from_slice(&raw[offset..offset + n]);
            offset += n;
            if last {
                break;
            }
        }
        let (mut a, mut b) = (1u32, 0u32);
        for byte in &raw {
            a = (a + u32::from(*byte)) % 65521;
            b = (b + a) % 65521;
        }
        zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = width.to_be_bytes().to_vec();
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, if alpha { 6 } else { 2 }, 0, 0, 0]);
        png_chunk(&mut out, b"IHDR", &ihdr);
        png_chunk(&mut out, b"IDAT", &zlib);
        png_chunk(&mut out, b"IEND", &[]);
        out
    }

    /// `reverse/evidence/cpu_blend_capture_game.tsv`: the game build's compositor on this very
    /// scenario - a 4x1 / 1x1 patch `[180, 90, 90, a]` over the `[60, 120, 180, 255]` window for
    /// MODE 0/1/2/5 at A = 256 / 85 with both layer kinds (the soft renderer ships the game
    /// build's kernels, RE-EUPHORIA.md §8.2.3). The layer kind is produced the way the engine
    /// produces it: `CG[FILE]` on an RGBA PNG sets the transparency flag, on an RGB PNG it stays
    /// clear.
    fn check_blend_pixels_soft(
        render: impl FnMut(&CompositorFrame, TextureStore, &Surface) -> Arc<Surface>,
    ) {
        check_blend_pixels_file(
            include_str!("../../../../reverse/evidence/cpu_blend_capture_game.tsv"),
            None,
            None,
            None,
            0,
            render,
        );
    }

    fn check_blend_pixels_file(
        text: &str,
        only_mode: Option<i32>,
        only_flag7e: Option<bool>,
        min_width: Option<i32>,
        tolerance: i32,
        mut render: impl FnMut(&CompositorFrame, TextureStore, &Surface) -> Arc<Surface>,
    ) {
        let mut rows: Vec<Vec<i32>> = text
            .lines()
            .skip(1)
            .filter(|line| !line.is_empty())
            .map(|line| line.split('\t').map(|v| v.parse().unwrap()).collect())
            .filter(|row: &Vec<i32>| {
                only_mode.is_none_or(|mode| row[1] == mode)
                    && only_flag7e.is_none_or(|flag| row[3] == i32::from(flag))
                    && min_width.is_none_or(|width| row[0] >= width)
            })
            .collect();
        rows.sort_by_key(|row| (row[0], row[1], row[2], row[3]));
        let expected = rows.len();
        let mut checked = 0;
        let mut index = 0;
        while index < rows.len() {
            let head = &rows[index];
            let (width, mode, alpha, flag7e) = (head[0] as u32, head[1], head[2], head[3] == 1);
            let mut count = 0;
            while index + count < rows.len()
                && rows[index + count][0] == i32::try_from(width).unwrap()
                && rows[index + count][1..4] == rows[index][1..4]
            {
                count += 1;
            }
            let cell = &rows[index..index + count];
            index += count;
            let mut rgba = Vec::with_capacity(count * 4);
            for row in cell {
                rgba.extend_from_slice(&[
                    row[9] as u8,
                    row[10] as u8,
                    row[11] as u8,
                    row[12] as u8,
                ]);
            }
            let file = b"patch.png";
            let mut source = MemSource::new(Codec::Cp932);
            source
                .insert(file, png(width, 1, &rgba, flag7e))
                .expect("insert png");
            let mut store = TextureStore::new(Box::new(source), Codec::Cp932, Vec::new());
            store.resolve(file).expect("fixture png decodes");
            assert_eq!(
                store.has_alpha_channel(file),
                flag7e,
                "the 0.474 PNG decoder rule"
            );
            let frame = patch_frame(
                width,
                1,
                file,
                i64::from(mode),
                i64::from(alpha),
                yu_gfx::FilterMode::Point,
            );
            let screen = render(&frame, store, &Surface::new(width, 1, [0, 0, 0, 0]));
            for row in cell {
                let x = row[4] as u32;
                // The window is presented opaque (`px[3] = 255`, RE-EUPHORIA.md §8.2), so the
                // alpha the engine leaves in the window buffer is not part of the screen contract.
                let want = [row[13] as u8, row[14] as u8, row[15] as u8];
                let got = screen.pixel(x, 0).expect("pixel");
                for c in 0..3 {
                    assert!(
                        (i32::from(got[c]) - i32::from(want[c])).abs() <= tolerance,
                        "MODE={mode} A={alpha} flag7e={flag7e} x={x} channel={c}: \
                        got={} want={want:?} tolerance={tolerance}",
                        got[c]
                    );
                }
                checked += 1;
            }
        }
        assert_eq!(checked, expected);
    }

    #[test]
    fn soft_screen_blend_pixels() {
        check_blend_pixels_soft(|frame, store, pixels| {
            let _ = pixels;
            SoftRenderer::new(store).render_frame(frame).surface
        });
    }

    /// The game build's clean per-channel MMX Normal formula. The fixed pipeline sums before
    /// rounding while the kernel rounds each product separately, so RGB retains the documented
    /// ±1 residual; `min_width = 4` keeps the probe on the MMX path.
    #[test]
    #[ignore = "requires a GPU adapter"]
    fn gpu_normal_mmx_matches_game_capture_within_fixed_pipeline_rounding() {
        check_blend_pixels_file(
            include_str!("../../../../reverse/evidence/cpu_blend_capture_game.tsv"),
            Some(0),
            Some(true),
            Some(4),
            1,
            |frame, store, pixels| {
                let _ = pixels;
                yu_render::wgpu::WgpuRenderer::new(store)
                    .unwrap()
                    .render_frame(frame)
                    .unwrap()
                    .surface
            },
        );
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn gpu_normal_pixel_does_not_leak_source_red() {
        let mut outputs = Vec::new();
        for red in [0, 255] {
            let pixels = Surface {
                width: 4,
                height: 1,
                rgba: [85, 128, 255, 0]
                    .iter()
                    .flat_map(|alpha| [red, 90, 90, *alpha])
                    .collect(),
            };
            let frame = patch_frame(4, 1, b"patch", 0, 256, yu_gfx::FilterMode::Point);
            let screen = yu_render::wgpu::WgpuRenderer::new(patch_store(&pixels))
                .unwrap()
                .render_frame(&frame)
                .unwrap()
                .surface;
            outputs.push(
                (0..4)
                    .map(|x| screen.pixel(x, 0).unwrap())
                    .collect::<Vec<_>>(),
            );
        }
        for (before, after) in outputs[0].iter().zip(&outputs[1]) {
            assert_eq!(&before[1..3], &after[1..3], "source red changed G/B");
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn gpu_screen_blend_pixels() {
        check_blend_pixels_gpu_contract(|frame, pixels| {
            yu_render::wgpu::WgpuRenderer::new(patch_store(pixels))
                .unwrap()
                .render_frame(frame)
                .unwrap()
                .surface
        });
    }

    fn check_scale_pixels(mut render: impl FnMut(&CompositorFrame, &Surface) -> Arc<Surface>) {
        use yu_gfx::FilterMode::{Linear, Point};
        let ramp = |side, samples: &[u8]| Surface {
            width: side,
            height: side,
            rgba: samples
                .iter()
                .flat_map(|&v| [v, 192 - v, 24, 255])
                .collect(),
        };
        let source = ramp(2, &[0, 64, 128, 192]);
        for (filter, expected) in [
            (
                Point,
                [
                    0, 0, 64, 64, 0, 0, 64, 64, 128, 128, 192, 192, 128, 128, 192, 192,
                ],
            ),
            (
                Linear,
                [
                    0, 16, 48, 64, 32, 48, 80, 96, 96, 112, 144, 160, 128, 144, 176, 192,
                ],
            ),
        ] {
            let frame = patch_frame(4, 4, b"patch", 0, 256, filter);
            let screen = render(&frame, &source);
            assert_eq!(*screen, ramp(4, &expected), "2x magnification: {filter:?}");
        }
        let source = ramp(
            4,
            &[0, 8, 24, 32, 16, 24, 40, 48, 48, 56, 72, 80, 64, 72, 88, 96],
        );
        let frame = patch_frame(2, 2, b"patch", 0, 256, Linear);
        assert_eq!(
            *render(&frame, &source),
            ramp(2, &[12, 36, 60, 84]),
            "2x minification"
        );
    }

    #[test]
    fn soft_screen_scale_pixels() {
        check_scale_pixels(|frame, pixels| {
            SoftRenderer::new(patch_store(pixels))
                .render_frame(frame)
                .surface
        });
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn gpu_screen_scale_pixels() {
        check_scale_pixels(|frame, pixels| {
            yu_render::wgpu::WgpuRenderer::new(patch_store(pixels))
                .unwrap()
                .render_frame(frame)
                .unwrap()
                .surface
        });
    }

    #[test]
    fn save_screen_copy_clamps_and_copies_compact_regions() {
        check_crops(|rect, screen, expected| {
            for source in [b":/W0/".as_slice(), b"src"] {
                let (gfx, _) = cropped_copy(rect, source);
                let mut capture =
                    GfxCapture::new(patch_store(screen), SharedMem::new(Codec::Cp932));
                capture.set_last_screen(Some(Arc::new(screen.clone())));
                let frozen_size = gfx
                    .layer_surface(&yu_gfx::path::normalize(b"THUMB", None, false).path)
                    .map(|surface| surface.size());
                let image = capture.capture(&gfx, b"THUMB").unwrap().unwrap();
                assert_eq!(
                    (image.width, image.height),
                    clamped_copy_dimensions(rect),
                    "rect={rect:?}, source={source:?}, frozen={frozen_size:?}, copies={:?}",
                    gfx.copies()
                );
                assert_eq!(image.rgba, expected, "rect={rect:?}, source={source:?}");
            }
        });
    }

    #[test]
    fn save_applies_screen_and_layer_crops_in_command_order() {
        let (mut gfx, _) = cropped_screen([1, 0, 2, 1]);
        let table = screen_copy_table();
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 2 },
            call(
                2,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b"THUMB".to_vec())),
                    arg(&table, "CGACT", "ID2", Value::Str(b"SECOND".to_vec())),
                    arg(&table, "CGACT", "COPY", Value::Int(1)),
                    arg(&table, "CGACT", "X", Value::Int(1)),
                    arg(&table, "CGACT", "Y", Value::Int(0)),
                    arg(&table, "CGACT", "X2", Value::Int(1)),
                    arg(&table, "CGACT", "Y2", Value::Int(1)),
                ],
            ),
            VmEvent::FrameEnd { frame: 2 },
        ]);
        let mut screen = Surface::new(3, 2, [42, 42, 42, 255]);
        screen.set_pixel(2, 0, [255, 0, 0, 128]);
        screen.set_pixel(2, 1, [0, 0, 255, 255]);
        let mut capture = GfxCapture::new(patch_store(&screen), SharedMem::new(Codec::Cp932));
        capture.set_last_screen(Some(Arc::new(screen)));
        let image = capture.capture(&gfx, b"SECOND").unwrap().unwrap();
        assert_eq!((image.width, image.height), (1, 2));
        assert_eq!(image.rgba, [[255, 0, 0, 128], [0, 0, 255, 255]].concat());
    }

    #[test]
    fn soft_copy_clips_and_preserves_alpha() {
        check_crops(|rect, pixels, expected| {
            let (gfx, id) = cropped_copy(rect, b"src");
            let mut renderer = SoftRenderer::new(patch_store(pixels));
            renderer.render_frame(&gfx.frame());
            assert_eq!(
                renderer.snapshot_surface(id).unwrap().rgba,
                expected,
                "rect={rect:?}"
            );
        });
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn gpu_copy_clips_and_preserves_alpha() {
        check_crops(|rect, pixels, expected| {
            let (gfx, id) = cropped_copy(rect, b"src");
            let mut renderer = yu_render::wgpu::WgpuRenderer::new(patch_store(pixels)).unwrap();
            renderer.render_frame_streaming(&gfx.frame()).unwrap();
            assert_eq!(
                renderer.read_snapshot(id).unwrap().rgba,
                expected,
                "rect={rect:?}"
            );
        });
    }

    fn screen_copy_state() -> GfxState {
        let table = screen_copy_table();
        let mut config = GfxConfig::new(Viewport::new(800, 600));
        config.image_probe_order = vec![yu_gfx::ImageFormat::Png];
        let mut gfx = GfxState::new(table.clone(), config);
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 1 },
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"THUMB".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(0)),
                    arg(&table, "CG", "FILE", Value::Str(b"placeholder".to_vec())),
                ],
            ),
            call(
                1,
                "CGACT",
                vec![
                    arg(&table, "CGACT", "ID", Value::Str(b":/W0/".to_vec())),
                    arg(&table, "CGACT", "ID2", Value::Str(b"THUMB".to_vec())),
                    arg(&table, "CGACT", "COPY2", Value::Int(1)),
                ],
            ),
            VmEvent::FrameEnd { frame: 1 },
        ]);
        gfx
    }

    #[test]
    fn screen_copy_prefers_backend_screen_surface() {
        let store = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        let mut capture = GfxCapture::new(store, SharedMem::new(Codec::Cp932));
        capture.set_last_screen(Some(Arc::new(Surface::new(4, 4, [9, 8, 7, 255]))));
        let calls = Rc::new(RefCell::new(0));
        capture.set_source(Box::new(ScreenSource {
            surface: Some(Surface::new(4, 4, [200, 100, 50, 255])),
            calls: Rc::clone(&calls),
        }));
        capture.set_eager(false);

        let gfx = screen_copy_state();
        assert_eq!(gfx.screen_snapshot_requests(), 1);
        let image = capture
            .capture(&gfx, b"THUMB")
            .expect("capture")
            .expect("screen source must produce a snapshot");
        assert_eq!((image.width, image.height), (4, 4));
        assert_eq!(&image.rgba[..4], [200, 100, 50, 255]);
        assert_eq!(*calls.borrow(), 1);
    }

    #[test]
    fn screen_copy_without_frozen_readback_defers_instead_of_replaying() {
        let mut store = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        store.insert_rgba(b"placeholder", 1, 1, vec![200, 100, 50, 255]);
        let mut capture = GfxCapture::new(store, SharedMem::new(Codec::Cp932));
        capture.set_eager(false);
        let gfx = screen_copy_state();
        let id = gfx.copies()[0].id;

        assert!(capture.capture(&gfx, b"THUMB").expect("capture").is_none());
        assert_eq!(capture.missing_pixels, 1);
        assert!(capture.observe(&gfx.frame()).contains(&id));
    }

    #[test]
    fn screen_copy_shares_last_surface_without_an_intermediate_copy() {
        let store = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        let mut capture = GfxCapture::new(store, SharedMem::new(Codec::Cp932));
        let screen = Arc::new(Surface::new(4, 4, [9, 8, 7, 255]));
        capture.set_last_screen(Some(Arc::clone(&screen)));
        let gfx = screen_copy_state();
        let id = gfx.copies()[0].id;

        let mirror = capture.chain_snapshot(id, &gfx).expect("screen surface");
        let MirrorPixels::Surface(actual) = mirror else {
            panic!("screen mirror must retain its Surface allocation");
        };
        assert!(Arc::ptr_eq(&screen, &actual));
    }

    #[test]
    fn full_crop_preserves_identity_and_partial_crop_copies_exact_region() {
        let mirror = MirrorPixels::Surface(Arc::new(Surface::new(3, 2, [1, 2, 3, 255])));
        let original = mirror.clone();
        let gfx = screen_copy_state();
        let full = crop_mirror_region(mirror, &gfx.copies()[0]).expect("full crop");
        assert!(full.ptr_eq(&original));
        assert!(full.ptr_eq(&full.clone()));

        let (cropped, _) = cropped_screen([1, 1, 2, 2]);
        let partial = crop_mirror_region(original, &cropped.copies()[0]).expect("partial crop");
        assert_eq!((partial.width(), partial.height()), (2, 1));
        assert_eq!(partial.rgba(), Surface::new(2, 1, [1, 2, 3, 255]).rgba);
    }

    #[test]
    fn snapshot_source_reads_on_demand_and_caches() {
        let store = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        let mut capture = GfxCapture::new(store, SharedMem::new(Codec::Cp932));
        let calls = Rc::new(RefCell::new(0));
        capture.set_source(Box::new(FakeSource {
            calls: Rc::clone(&calls),
        }));
        capture.set_eager(false);

        let first = capture.snapshot_pixels(CopyId(7)).expect("source read");
        assert_eq!((first.width(), first.height()), (2, 2));
        assert_eq!(first.rgba(), Surface::new(2, 2, [1, 2, 3, 255]).rgba);
        assert_eq!(*calls.borrow(), 1, "first read is on demand");

        let second = capture.snapshot_pixels(CopyId(7)).expect("cached");
        assert!(first.ptr_eq(&second));
        assert_eq!(*calls.borrow(), 1, "the second read must hit the cache");

        assert!(capture.snapshot_pixels(CopyId(8)).is_none());
        assert_eq!(
            *calls.borrow(),
            2,
            "an unknown snapshot queries the port only once"
        );
    }

    fn compositor_oracle_scenario() -> (TextureStore, CompositorFrame, CompositorFrame) {
        let table = screen_copy_table();
        let mut store = TextureStore::new(
            Box::new(MemSource::new(Codec::Cp932)),
            Codec::Cp932,
            Vec::new(),
        );
        store.insert_rgba(b"red", 2, 2, [200, 10, 20, 255].repeat(4));
        store.insert_rgba(b"green", 2, 2, [20, 200, 10, 255].repeat(4));
        store.insert_rgba(b"blue", 2, 2, [10, 20, 200, 255].repeat(4));
        store.insert_rgba(b"bg", 4, 4, [10, 50, 200, 255].repeat(16));
        store.insert_rgba(
            b"quad4",
            2,
            2,
            vec![
                1, 1, 1, 255, 2, 2, 2, 255, //
                3, 3, 3, 255, 4, 4, 4, 255,
            ],
        );
        store.insert_rgba(
            b"overhang",
            2,
            2,
            vec![
                92, 91, 90, 255, 95, 94, 93, 255, //
                98, 97, 96, 255, 101, 100, 99, 255,
            ],
        );

        let mut gfx_z = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(2, 2)));
        for (id, file, z) in [("A", "red", 10), ("B", "green", 20), ("C", "blue", 20)] {
            gfx_z.consume_events(&[call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(id.as_bytes().to_vec())),
                    arg(&table, "CG", "FILE", Value::Str(file.as_bytes().to_vec())),
                    arg(&table, "CG", "Z", Value::Int(z)),
                    arg(&table, "CG", "E", Value::Int(1)),
                ],
            )]);
        }
        // Move A into Z=20 (tail), then re-assign B to Z=20 (tail) -> draw order C, A, B.
        gfx_z.consume_events(&[
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"A".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(20)),
                ],
            ),
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"B".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(20)),
                ],
            ),
        ]);
        gfx_z.consume_events(&[VmEvent::FrameEnd { frame: 1 }]);
        let frame_z = gfx_z.frame();

        let mut gfx_g = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(4, 4)));
        gfx_g.consume_events(&[
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"BG".to_vec())),
                    arg(&table, "CG", "FILE", Value::Str(b"bg".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(10)),
                    arg(&table, "CG", "E", Value::Int(1)),
                ],
            ),
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"G/".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(20)),
                    arg(&table, "CG", "E", Value::Int(1)),
                    arg(&table, "CG", "X", Value::Int(1)),
                    arg(&table, "CG", "Y", Value::Int(1)),
                    arg(&table, "CG", "SX", Value::Int(2)),
                    arg(&table, "CG", "SY", Value::Int(2)),
                ],
            ),
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"G/C".to_vec())),
                    arg(&table, "CG", "FILE", Value::Str(b"quad4".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(5)),
                    arg(&table, "CG", "E", Value::Int(1)),
                    arg(&table, "CG", "X", Value::Int(-1)),
                    arg(&table, "CG", "Y", Value::Int(-1)),
                ],
            ),
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"OV".to_vec())),
                    arg(&table, "CG", "FILE", Value::Str(b"overhang".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(30)),
                    arg(&table, "CG", "E", Value::Int(1)),
                    arg(&table, "CG", "X", Value::Int(3)),
                    arg(&table, "CG", "Y", Value::Int(3)),
                ],
            ),
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"HID_E".to_vec())),
                    arg(&table, "CG", "FILE", Value::Str(b"red".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(40)),
                    arg(&table, "CG", "E", Value::Int(0)),
                ],
            ),
            call(
                1,
                "CG",
                vec![
                    arg(&table, "CG", "ID", Value::Str(b"HID_A".to_vec())),
                    arg(&table, "CG", "FILE", Value::Str(b"red".to_vec())),
                    arg(&table, "CG", "Z", Value::Int(41)),
                    arg(&table, "CG", "E", Value::Int(1)),
                    arg(&table, "CG", "A", Value::Int(0)),
                ],
            ),
        ]);
        gfx_g.consume_events(&[VmEvent::FrameEnd { frame: 1 }]);
        let frame_g = gfx_g.frame();
        (store, frame_z, frame_g)
    }

    fn assert_compositor_oracle_pixels(surface_z: &Surface, surface_g: &Surface) {
        // Z reinsertion: B (green) is topmost after A->20 then B->20.
        assert_eq!(surface_z.pixel(0, 0), Some([20, 200, 10, 255]));
        // Nested group local clipping + OPAQUE_TEX (0x421911 flag7e=0) + overhang + E=0/A=0 skip.
        assert_eq!(surface_g.pixel(0, 0), Some([10, 50, 200, 255]));
        assert_eq!(surface_g.pixel(1, 1), Some([4, 4, 4, 255]));
        assert_eq!(surface_g.pixel(2, 1), Some([0, 0, 0, 255]));
        assert_eq!(surface_g.pixel(1, 2), Some([0, 0, 0, 255]));
        assert_eq!(surface_g.pixel(2, 2), Some([0, 0, 0, 255]));
        assert_eq!(surface_g.pixel(3, 3), Some([92, 91, 90, 255]));
    }

    #[test]
    fn compositor_oracle_z_reinsert_group_opaque_and_clipping_soft() {
        let (store, frame_z, frame_g) = compositor_oracle_scenario();
        let mut renderer = SoftRenderer::new(store);
        let out_z = renderer.render_frame(&frame_z).surface;
        let out_g = renderer.render_frame(&frame_g).surface;
        assert_compositor_oracle_pixels(&out_z, &out_g);
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn compositor_oracle_z_reinsert_group_opaque_and_clipping_gpu() {
        let (store, frame_z, frame_g) = compositor_oracle_scenario();
        let mut renderer = yu_render::wgpu::WgpuRenderer::new(store).unwrap();
        let out_z = renderer.render_frame(&frame_z).unwrap().surface;
        let out_g = renderer.render_frame(&frame_g).unwrap().surface;
        assert_compositor_oracle_pixels(&out_z, &out_g);
    }
}
