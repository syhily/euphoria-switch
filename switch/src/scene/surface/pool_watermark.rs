use yu_gfx::layer::SizeU32;
use yu_render::wgpu::GpuContext;

use crate::scene::surface::COLOURS;
use crate::scene::surface::Checkpoint;
use crate::scene::surface::Scene;
use crate::scene::surface::summary;
use crate::scene::surface::text;

pub(super) fn pool_watermark(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    let mut scene = Scene::gpu(ctx, 1280, 720)?;
    scene.publish(b"page", 1280, 720);
    scene.publish(b"big", 1920, 1080);
    let budget = std::fs::read_to_string("sdmc:/switch/euphoria/gpu-budget")
        .ok()
        .and_then(|text| text.trim().parse::<usize>().ok());
    if let Some(bytes) = budget {
        scene.renderer.set_gpu_budget(bytes);
        checkpoint(&format!("budget override {bytes} bytes"));
    }
    let mut samples = Vec::new();
    for index in 0..24u64 {
        let frame = index + 2;
        let name = format!("P{index}");
        let sample = scene.tick(frame, |scene| {
            scene.cg(frame, &name, "page", index as i64, None);
            scene.paint(
                frame,
                &name,
                COLOURS[(index % 4) as usize] + index as i64,
                SizeU32 {
                    width: 1280,
                    height: 720,
                },
            );
        })?;
        samples.push(sample);
    }
    let (bytes, cap) = scene.renderer.target_bytes();
    let surfaces = scene.renderer.surface_stats();
    let store = scene.state.borrow().surfaces.surface_stats();
    let memory = scene.renderer.gpu_memory();
    let memory_cap = scene.renderer.gpu_memory_cap();
    checkpoint(&format!(
        "24 live 720p versions: gpu_total={} (targets={} surfaces={} textures={} sink={} readback={} text={} vertices={} text_uploads={}) of cap {memory_cap} pinned_groups={}",
        memory.total,
        memory.targets,
        memory.surfaces,
        memory.textures,
        memory.sink,
        memory.readback,
        memory.text,
        memory.vertices,
        memory.text_uploads,
        memory.unaccounted_groups
    ));
    if memory.total > memory_cap {
        return Err(format!(
            "gpu memory {} exceeds the budget sum {memory_cap}",
            memory.total
        ));
    }
    if memory.unaccounted_groups != 0 {
        return Err(format!(
            "{} bind group(s) still reference retired textures",
            memory.unaccounted_groups
        ));
    }
    let budgets = scene.renderer.gpu_budgets();
    checkpoint(&format!(
        "gpu budgets: targets={} renderer_surfaces={} sink_surfaces={} texture_store={} sink_inputs={} text_layers={} glyph_atlas={} idle_textures={} total={}",
        budgets.targets,
        budgets.renderer_surfaces,
        budgets.sink_surfaces,
        budgets.texture_store,
        budgets.sink_inputs,
        budgets.text_layers,
        budgets.glyph_atlas,
        budgets.idle_textures,
        budgets.total()
    ));
    let hal = crate::deko3d::memory_stats();
    checkpoint(&format!(
        "deko3d memblocks: image={}/{}B buffer={}/{}B code={}/{}B command={}/{}B descriptors=image{}/8192 sampler{}/2048 peak={}/{}B",
        hal.image_blocks,
        hal.image_bytes,
        hal.buffer_blocks,
        hal.buffer_bytes,
        hal.code_blocks,
        hal.code_bytes,
        hal.command_blocks,
        hal.command_bytes,
        hal.image_descriptors,
        hal.sampler_descriptors,
        hal.peak_blocks,
        hal.peak_bytes
    ));
    checkpoint(&format!(
        "24 live 720p versions: targets={bytes}/{cap} live_surfaces={} live_bytes={} pooled={} pending={} pinned_bytes={} installed_bytes={} {}",
        surfaces.live_surfaces,
        surfaces.live_bytes,
        surfaces.pooled,
        surfaces.pending,
        store.pinned_bytes,
        store.installed_bytes,
        summary(&samples)
    ));
    let mut released = Vec::new();
    for index in 0..24u64 {
        let frame = index + 40;
        let sample = scene.tick(frame, |scene| {
            scene.call(frame, "CGEND", &[("ID", text(&format!("P{index}")))]);
        })?;
        released.push(sample);
    }
    let (bytes, cap) = scene.renderer.target_bytes();
    let surfaces = scene.renderer.surface_stats();
    let store = scene.state.borrow().surfaces.surface_stats();
    checkpoint(&format!(
        "after CGEND: targets={bytes}/{cap} live_surfaces={} live_bytes={} pooled={} pending={} pinned_bytes={} installed_bytes={} retired_after_fence={}",
        surfaces.live_surfaces,
        surfaces.live_bytes,
        surfaces.pooled,
        surfaces.pending,
        store.pinned_bytes,
        store.installed_bytes,
        released[released.len() - 1].retired.saturating_sub(released[0].retired)
    ));
    if budget.is_none() {
        scene.renderer.set_gpu_budget(4 * 1024 * 1024);
        let before = scene.sink_stats().executed;
        scene.tick(100, |scene| {
            scene.cg(100, "BIG", "big", 0, None);
            scene.paint(
                100,
                "BIG",
                0xff00_ff00,
                SizeU32 {
                    width: 1920,
                    height: 1080,
                },
            );
        })?;
        let executed = scene.sink_stats().executed.saturating_sub(before);
        let (size, pixels) = scene.pixels("BIG").ok_or("budget fallback lost the layer")?;
        let centre = (((size.height / 2) * size.width + size.width / 2) * 4) as usize;
        let green = pixels.get(centre..centre + 4) == Some(&[0, 255, 0, 255][..]);
        let (_, cap) = scene.renderer.target_bytes();
        checkpoint(&format!(
            "4 MiB budget (cap {cap}): sink executed delta={executed} cpu_fallback_centre_green={green}"
        ));
        if !green || executed != 0 {
            return Err("the budget fallback did not route the paint through the CPU kernel".into());
        }
        scene.renderer.set_gpu_budget(0);
    }
    Ok(())
}
