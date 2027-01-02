mod cache;
mod targets;

use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use bytemuck::Pod;
pub use cache::TextureCache;
pub use targets::TargetSet;
use yu_diag::Diag;

use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::surfaces::TexRef;

static NEXT_TEXTURE_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) fn allocate_texture_id() -> u64 {
    NEXT_TEXTURE_ID.fetch_add(1, Ordering::Relaxed)
}

const TARGET_USAGE: wgpu::TextureUsages = wgpu::TextureUsages::RENDER_ATTACHMENT
    .union(wgpu::TextureUsages::TEXTURE_BINDING)
    .union(wgpu::TextureUsages::COPY_SRC)
    .union(wgpu::TextureUsages::COPY_DST)
    .union(wgpu::TextureUsages::STORAGE_BINDING);

pub type GpuTexture = TexRef;

const MOVIE_SLOTS: usize = 4;
const FROZEN_CACHE_CAP: usize = 192;
#[cfg(target_os = "horizon")]
pub(crate) const IDLE_TEXTURE_POOL_MAX_BYTES: usize = crate::wgpu::GpuBudgets::HORIZON.idle_textures;
#[cfg(not(target_os = "horizon"))]
// target/macos-soak-evidence/l0-measure-baseline: 8 hits in 5,384 uploads while holding 26-71 MiB
// (columns idle_pool_hits, idle_pool_misses, idle_pool_bytes); the sink's LayerSurfaces pool carries the
// real reuse (sink_pool_reused), so the byte budget is zero and IDLE_TEXTURE_POOL_PER_SIZE keeps the count.
pub(crate) const IDLE_TEXTURE_POOL_MAX_BYTES: usize = 0;
#[cfg(target_os = "horizon")]
const IDLE_TEXTURE_POOL_PER_SIZE: usize = 2;
#[cfg(not(target_os = "horizon"))]
const IDLE_TEXTURE_POOL_PER_SIZE: usize = 8;

struct FrozenEntry {
    source: yu_gfx::WeakStorageHandle,
    texture: crate::wgpu::surfaces::WeakGpuPixels,
    used: u64,
}

#[derive(Clone, Copy, Default)]
struct MovieSlot {
    frame: Option<u32>,
    id: u64,
    width: u32,
    height: u32,
}

pub struct RenderTarget {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
}

#[cfg(target_os = "horizon")]
const MAX_TARGET_BYTES: usize = 32 * 1024 * 1024;
#[cfg(not(target_os = "horizon"))]
const MAX_TARGET_BYTES: usize = 128 * 1024 * 1024;
#[cfg(target_os = "horizon")]
const MAX_TOTAL_TARGET_BYTES: usize = crate::wgpu::GpuBudgets::HORIZON.targets;
#[cfg(not(target_os = "horizon"))]
const MAX_TOTAL_TARGET_BYTES: usize = 2 * 1024 * 1024 * 1024;

pub(crate) static TOTAL_TARGET_BUDGET: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(crate) fn total_target_budget() -> usize {
    total_budget(MAX_TOTAL_TARGET_BYTES)
}

pub(crate) fn total_budget(default: usize) -> usize {
    match TOTAL_TARGET_BUDGET.load(std::sync::atomic::Ordering::Relaxed) {
        0 => default,
        bytes => bytes,
    }
}

fn create_target(ctx: &GpuContext, width: u32, height: u32, what: &'static str) -> Result<RenderTarget, Diag> {
    let bytes = (width as usize).saturating_mul(height as usize).saturating_mul(4);
    if width == 0 || height == 0 || bytes > MAX_TARGET_BYTES {
        return Err(
            Diag::recoverable(crate::wgpu::device::TARGET, yu_diag::Boundary::Platform)
                .with_detail(format!("{what} size {width}x{height} exceeds per-target budget")),
        );
    }
    ctx.check_dimensions(width, height, what)?;
    let descriptor = wgpu::TextureDescriptor {
        texture_binding_view_dimension: None,
        label: Some(what),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TARGET_FORMAT,
        usage: TARGET_USAGE,
        view_formats: &[],
    };

    let texture = ctx.checked_oom(&format!("{what} {width}x{height}"), || {
        ctx.device.create_texture(&descriptor)
    })?;
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let id = allocate_texture_id();
    Ok(RenderTarget {
        id,
        width,
        height,
        texture,
        view,
    })
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 2],
    pub uv: [f32; 2],
    pub alpha: f32,
}

impl Vertex {
    pub const SIZE: u64 = std::mem::size_of::<Self>() as u64;
}
