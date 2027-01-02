use std::collections::BTreeMap;
use std::collections::HashMap;
use std::sync::Arc;

use yu_diag::Diag;

use crate::core::report::code_diag;
use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::fnv_mix;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GlyphAtlasKey {
    width: u32,
    height: u32,
    pixels: u64,
    mask: bool,
}

impl GlyphAtlasKey {
    fn of(image: &yu_font::GlyphImage) -> Self {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        fnv_mix(&mut hash, u64::from(image.width));
        fnv_mix(&mut hash, u64::from(image.height));
        for chunk in image.rgba.chunks_exact(4) {
            let word = u32::from(chunk[0])
                | (u32::from(chunk[1]) << 8)
                | (u32::from(chunk[2]) << 16)
                | (u32::from(chunk[3]) << 24);
            fnv_mix(&mut hash, u64::from(word));
        }
        Self {
            width: image.width,
            height: image.height,
            pixels: hash,
            mask: false,
        }
    }

    fn of_mask(bitmap: &yu_font::GlyphBitmap) -> Self {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        fnv_mix(&mut hash, u64::from(bitmap.width));
        fnv_mix(&mut hash, u64::from(bitmap.height));
        crate::wgpu::frame::fnv_bytes(&mut hash, &bitmap.coverage);
        Self {
            width: bitmap.width,
            height: bitmap.height,
            pixels: hash,
            mask: true,
        }
    }
}

pub struct GlyphKeyCache {
    pub by_ptr: HashMap<usize, GlyphAtlasKey>,
    mask_by_ptr: HashMap<usize, GlyphAtlasKey>,
}

impl GlyphKeyCache {
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            by_ptr: HashMap::with_capacity(capacity),
            mask_by_ptr: HashMap::with_capacity(capacity),
        }
    }

    pub fn key_for(&mut self, image: &Arc<yu_font::GlyphImage>) -> GlyphAtlasKey {
        let ptr = Arc::as_ptr(image) as usize;
        if let Some(key) = self.by_ptr.get(&ptr) {
            return *key;
        }
        let key = GlyphAtlasKey::of(image);
        self.by_ptr.insert(ptr, key);
        key
    }

    pub fn mask_key_for(&mut self, bitmap: &Arc<yu_font::GlyphBitmap>) -> GlyphAtlasKey {
        let ptr = Arc::as_ptr(bitmap) as usize;
        if let Some(key) = self.mask_by_ptr.get(&ptr) {
            return *key;
        }
        let key = GlyphAtlasKey::of_mask(bitmap);
        self.mask_by_ptr.insert(ptr, key);
        key
    }
}

pub(crate) const ATLAS_PAGE: u32 = 1024;
#[cfg(target_os = "horizon")]
pub(crate) const ATLAS_BUDGET_BYTES: usize = crate::wgpu::GpuBudgets::HORIZON.glyph_atlas;
#[cfg(not(target_os = "horizon"))]
pub(crate) const ATLAS_BUDGET_BYTES: usize = 32 * 1024 * 1024;
const ATLAS_IDLE_FRAMES: u64 = 120;

pub(super) struct AtlasPage {
    pub id: u64,
    pub view: wgpu::TextureView,
    texture: wgpu::Texture,
    format: wgpu::TextureFormat,
    bytes: usize,
    x: u32,
    y: u32,
    row_h: u32,
    generation: u64,
}

#[derive(Clone, Copy)]
struct AtlasEntry {
    page: usize,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

pub(super) struct GlyphAtlas {
    pub pages: Vec<AtlasPage>,
    entries: BTreeMap<GlyphAtlasKey, AtlasEntry>,
    generation: u64,
    pub retired_pages: Vec<u64>,
    pub(super) budget_bytes: usize,
    hits: u64,
    uploads: u64,
}

pub(super) struct AtlasGlyph {
    pub page_id: u64,
    pub view: wgpu::TextureView,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl GlyphAtlas {
    pub(super) fn new() -> Self {
        Self {
            pages: Vec::new(),
            entries: BTreeMap::new(),
            generation: 0,
            retired_pages: Vec::new(),
            budget_bytes: ATLAS_BUDGET_BYTES,
            hits: 0,
            uploads: 0,
        }
    }

    pub(super) fn stats(&self) -> (u64, u64, usize) {
        (self.hits, self.uploads, self.entries.len())
    }

    pub(super) fn begin_frame(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        loop {
            let victim = self
                .pages
                .iter()
                .enumerate()
                .filter(|(_, page)| page.generation.saturating_add(ATLAS_IDLE_FRAMES) < self.generation)
                .min_by_key(|(_, page)| page.generation)
                .map(|(index, _)| index);
            let Some(victim) = victim else {
                break;
            };
            self.evict_page(victim);
        }
        while self.page_bytes() > self.budget_bytes {
            let victim = self
                .pages
                .iter()
                .enumerate()
                .filter(|(_, page)| page.generation < self.generation.saturating_sub(1))
                .min_by_key(|(_, page)| page.generation)
                .map(|(index, _)| index);
            let Some(victim) = victim else {
                break;
            };
            self.evict_page(victim);
        }
    }

    pub(super) fn page_bytes(&self) -> usize {
        self.pages.iter().map(|page| page.bytes).sum()
    }

    pub(super) fn mask_pages(&self) -> (usize, usize) {
        let masks = self.pages.iter().filter(|page| page.bytes == mask_page_bytes()).count();
        (masks, self.pages.len() - masks)
    }

    fn evict_page(&mut self, index: usize) {
        let page = self.pages.remove(index);
        self.retired_pages.push(page.id);
        self.entries.retain(|_, entry| entry.page != index);
        for entry in self.entries.values_mut() {
            if entry.page > index {
                entry.page -= 1;
            }
        }
    }

    pub(super) fn ensure(
        &mut self,
        ctx: &GpuContext,
        key: GlyphAtlasKey,
        image: &yu_font::GlyphImage,
    ) -> Result<AtlasGlyph, Diag> {
        debug_assert_eq!(
            (key.width, key.height),
            (image.width, image.height),
            "GlyphAtlasKey and GlyphImage sizes disagree"
        );
        if let Some(entry) = self.entries.get(&key) {
            self.pages[entry.page].generation = self.generation;
            self.hits += 1;
            return Ok(self.glyph(entry));
        }
        let (width, height) = (image.width, image.height);
        if width == 0 || height == 0 {
            return Err(code_diag("text.gpu.atlas_empty_glyph"));
        }
        if width > ATLAS_PAGE || height > ATLAS_PAGE {
            return Err(code_diag("text.gpu.atlas_glyph_too_large"));
        }
        let (page_index, x, y) = self.allocate(ctx, width, height, wgpu::TextureFormat::Rgba8Unorm)?;
        let page = &mut self.pages[page_index];
        ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &page.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &image.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        page.generation = self.generation;
        let entry = AtlasEntry {
            page: page_index,
            x,
            y,
            width,
            height,
        };
        self.entries.insert(key, entry);
        self.uploads += 1;
        Ok(self.glyph(&entry))
    }

    pub(super) fn ensure_mask(
        &mut self,
        ctx: &GpuContext,
        key: GlyphAtlasKey,
        bitmap: &yu_font::GlyphBitmap,
    ) -> Result<AtlasGlyph, Diag> {
        debug_assert!(key.mask, "mask keys come from mask_key_for");
        debug_assert_eq!((key.width, key.height), (bitmap.width, bitmap.height));
        if let Some(entry) = self.entries.get(&key) {
            self.pages[entry.page].generation = self.generation;
            self.hits += 1;
            return Ok(self.glyph(entry));
        }
        let (width, height) = (bitmap.width, bitmap.height);
        if width == 0 || height == 0 {
            return Err(code_diag("text.gpu.atlas_empty_glyph"));
        }
        if width > ATLAS_PAGE || height > ATLAS_PAGE {
            return Err(code_diag("text.gpu.atlas_glyph_too_large"));
        }
        let (page_index, x, y) = self.allocate(ctx, width, height, wgpu::TextureFormat::R8Unorm)?;
        let page = &mut self.pages[page_index];
        ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &page.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &bitmap.coverage,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        page.generation = self.generation;
        let entry = AtlasEntry {
            page: page_index,
            x,
            y,
            width,
            height,
        };
        self.entries.insert(key, entry);
        self.uploads += 1;
        Ok(self.glyph(&entry))
    }

    fn glyph(&self, entry: &AtlasEntry) -> AtlasGlyph {
        let page = &self.pages[entry.page];
        AtlasGlyph {
            page_id: page.id,
            view: page.view.clone(),
            x: entry.x,
            y: entry.y,
            width: entry.width,
            height: entry.height,
        }
    }

    pub(super) fn parked_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        for page in &self.pages {
            visit(page.id, page.bytes);
        }
    }

    fn allocate(
        &mut self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Result<(usize, u32, u32), Diag> {
        let page_bytes = if format == wgpu::TextureFormat::R8Unorm {
            mask_page_bytes()
        } else {
            rgba_page_bytes()
        };
        for (index, page) in self.pages.iter_mut().enumerate() {
            if page.format != format {
                continue;
            }
            if page.x + width > ATLAS_PAGE {
                page.y += page.row_h;
                page.x = 0;
                page.row_h = 0;
            }
            if page.y + height > ATLAS_PAGE {
                continue;
            }
            let (x, y) = (page.x, page.y);
            page.x += width;
            page.row_h = page.row_h.max(height);
            return Ok((index, x, y));
        }
        if self.page_bytes() + page_bytes > self.budget_bytes {
            let victim = self
                .pages
                .iter()
                .enumerate()
                .filter(|(_, page)| page.generation < self.generation)
                .min_by_key(|(_, page)| page.generation)
                .map(|(index, _)| index);
            if let Some(victim) = victim {
                self.evict_page(victim);
            }
        }
        if self.page_bytes() + page_bytes > self.budget_bytes {
            return Err(code_diag("text.gpu.atlas_full"));
        }
        let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
            texture_binding_view_dimension: None,
            label: Some("yu-backend-wgpu glyph atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_PAGE,
                height: ATLAS_PAGE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let index = self.pages.len();
        self.pages.push(AtlasPage {
            id: crate::wgpu::textures::allocate_texture_id(),
            view,
            texture,
            format,
            bytes: page_bytes,
            x: width,
            y: 0,
            row_h: height,
            generation: self.generation,
        });
        Ok((index, 0, 0))
    }
}

fn rgba_page_bytes() -> usize {
    (ATLAS_PAGE as usize) * (ATLAS_PAGE as usize) * 4
}

fn mask_page_bytes() -> usize {
    (ATLAS_PAGE as usize) * (ATLAS_PAGE as usize)
}
