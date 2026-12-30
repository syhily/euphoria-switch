use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::GfxState;
use yu_gfx::Op;
use yu_render::core::Surface;
use yu_render::core::Texture;
use yu_render::core::TextureStore;
use yu_vfs::SharedMem;

use crate::capture::MirrorPixels;
use crate::capture::TextureRef;
use crate::capture::crop_mirror_region;

pub struct GfxCapture {
    pub(crate) textures: Rc<std::cell::RefCell<TextureStore>>,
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
        Self::with_store(Rc::new(std::cell::RefCell::new(textures)), overlay)
    }

    pub fn with_store(textures: Rc<std::cell::RefCell<TextureStore>>, overlay: SharedMem) -> Self {
        Self {
            textures,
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
            .chain(frame.layers.iter().filter_map(|layer| match &layer.texture {
                TextureRef::Snapshot(id) => Some(*id),
                _ => None,
            }))
            .collect();
        self.seen.retain(|id| live.contains(id));
        self.pixels.retain(|id, _| live.contains(id));
        self.wanted.retain(|id| live.contains(id));
    }

    pub(crate) fn insert_mirror(&mut self, id: CopyId, width: u32, height: u32, rgba: Vec<u8>) {
        self.wanted.remove(&id);
        self.pixels
            .insert(id, MirrorPixels::Texture(Rc::new(Texture { width, height, rgba })));
    }

    pub(crate) fn insert_mirror_surface(&mut self, id: CopyId, surface: Arc<Surface>) {
        self.wanted.remove(&id);
        self.pixels.insert(id, MirrorPixels::Surface(surface));
    }
}

impl GfxCapture {
    pub fn textures(&self) -> std::cell::Ref<'_, TextureStore> {
        self.textures.borrow()
    }

    pub fn textures_mut(&self) -> std::cell::RefMut<'_, TextureStore> {
        self.textures.borrow_mut()
    }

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
                base = Some(MirrorPixels::Surface(Arc::new(Surface::from_frozen(frozen))));
                break;
            }
            let copy = state
                .copies()
                .iter()
                .rev()
                .find(|copy| copy.id == current && copy.status == yu_gfx::OpStatus::Executable)?;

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
                        self.textures.borrow_mut().resolve_shared(key).ok()?,
                    ));
                    break;
                }
                TextureRef::Movie { asset, frame } => {
                    base = Some(MirrorPixels::Texture(
                        self.textures.borrow_mut().resolve_movie_shared(asset, *frame).ok()?,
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
