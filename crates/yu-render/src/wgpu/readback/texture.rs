use yu_diag::Diag;

use crate::core::Surface;
use crate::wgpu::device::GpuContext;
use crate::wgpu::readback::ReadbackCache;

pub fn read_region_now_cached(
    ctx: &GpuContext,
    texture: &wgpu::Texture,
    origin: (u32, u32),
    width: u32,
    height: u32,
) -> Result<Surface, Diag> {
    let mut cache = ReadbackCache::new();
    cache.read_region_now(ctx, texture, origin, width, height)
}

pub fn read_texture(ctx: &GpuContext, texture: &wgpu::Texture, width: u32, height: u32) -> Result<Surface, Diag> {
    let mut cache = ReadbackCache::new();
    let encoder = ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("yu-backend-wgpu read texture"),
    });
    cache.read_now(ctx, texture, width, height, encoder)
}

pub fn dump_texture(ctx: &GpuContext, texture: &wgpu::Texture, width: u32, height: u32) -> Result<Vec<u8>, Diag> {
    let mut cache = ReadbackCache::new();
    let encoder = ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("yu-backend-wgpu dump texture"),
    });
    let surface = cache.read_now(ctx, texture, width, height, encoder)?;
    Ok(surface.rgba)
}

impl Default for ReadbackCache {
    fn default() -> Self {
        Self::new()
    }
}
