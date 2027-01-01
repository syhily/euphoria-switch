use yu_render::wgpu::GpuContext;

use crate::scene::surface::Checkpoint;

const PROBE_TEXTURE: (u32, u32) = (456, 256);

const PROBE_BATCH: usize = 32;

const PROBE_DEFAULT_BLOCKS: usize = 256;

pub fn memblock_probe(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    let wanted = std::fs::read_to_string("sdmc:/switch/euphoria/gpu-probe")
        .ok()
        .and_then(|text| text.trim().parse::<usize>().ok())
        .unwrap_or(PROBE_DEFAULT_BLOCKS);
    let descriptor = wgpu::TextureDescriptor {
        texture_binding_view_dimension: None,
        label: Some("memblock probe"),
        size: wgpu::Extent3d {
            width: PROBE_TEXTURE.0,
            height: PROBE_TEXTURE.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: yu_render::wgpu::pipelines::TARGET_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::STORAGE_BINDING,
        view_formats: &[],
    };
    let before = crate::deko3d::memory_stats();
    if ctx.backend != wgpu::Backend::Gl || before.code_blocks == 0 {
        checkpoint("memblock probe skipped: the context is not the deko3d HAL");
        return Ok(());
    }
    let mut previous = before;
    let mut textures = Vec::with_capacity(wanted);
    while textures.len() < wanted {
        let batch = PROBE_BATCH.min(wanted - textures.len());
        for _ in 0..batch {
            textures.push(ctx.device.create_texture(&descriptor));
        }
        let now = crate::deko3d::memory_stats();
        let grown = now.image_blocks.saturating_sub(before.image_blocks);
        if now.image_blocks < previous.image_blocks || grown > textures.len() + 1 {
            return Err(format!(
                "after {} probe textures the hal accounts {} new image blocks",
                textures.len(),
                grown
            ));
        }
        checkpoint(&format!(
            "probe sharing: {} textures in {} image blocks ({:.2} textures per block)",
            textures.len(),
            grown,
            textures.len() as f64 / grown.max(1) as f32 as f64
        ));
        checkpoint(&format!(
            "probe {} x {}x{} textures: image blocks={} bytes={} total blocks={} bytes={}",
            textures.len(),
            PROBE_TEXTURE.0,
            PROBE_TEXTURE.1,
            now.image_blocks,
            now.image_bytes,
            now.blocks(),
            now.bytes()
        ));
        previous = now;
    }
    drop(textures);
    let after = crate::deko3d::memory_stats();
    if after.image_blocks != before.image_blocks {
        return Err(format!(
            "the probe left {} image blocks behind",
            after.image_blocks.saturating_sub(before.image_blocks)
        ));
    }
    checkpoint(&format!(
        "probe released every block: peak={}/{}B now={}/{}B",
        previous.peak_blocks,
        previous.peak_bytes,
        after.blocks(),
        after.bytes()
    ));
    Ok(())
}
