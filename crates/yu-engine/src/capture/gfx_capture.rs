use super::*;
pub struct GfxCapture {
    pub soft: SoftRenderer,

    pub(crate) last_screen: Option<Arc<Surface>>,

    pub(crate) overlay: SharedMem,

    pub(crate) seen: BTreeSet<CopyId>,

    pub(crate) pixels: BTreeMap<CopyId, MirrorPixels>,

    pub(crate) wanted: BTreeSet<CopyId>,

    pub(crate) source: Option<Box<dyn yu_render::core::SnapshotSource>>,

    pub(crate) eager: bool,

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

    pub(crate) fn retain_live(&mut self, frame: &CompositorFrame) {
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

    pub(crate) fn screen_pixels(&mut self) -> Option<MirrorPixels> {
        let screen = self
            .source
            .as_mut()
            .and_then(|source| source.read_screen())
            .map(Arc::new)
            .or_else(|| self.last_screen.clone())?;
        Some(MirrorPixels::Surface(screen))
    }

    pub fn snapshot_pixels(&mut self, id: CopyId) -> Option<MirrorPixels> {
        if let Some(mirror) = self.pixels.get(&id) {
            return Some(mirror.clone());
        }
        let surface = self.source.as_mut()?.read(id)?;
        let mirror = MirrorPixels::Surface(Arc::new(surface));
        self.pixels.insert(id, mirror.clone());
        Some(mirror)
    }

    pub fn chain_snapshot(&mut self, id: CopyId, state: &GfxState) -> Option<MirrorPixels> {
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
