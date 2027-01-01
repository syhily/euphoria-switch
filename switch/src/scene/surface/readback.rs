use std::time::Instant;

use yu_gfx::layer::SizeU32;
use yu_model::event::VmEvent;
use yu_render::wgpu::GpuContext;

use crate::scene::surface::COLOURS;
use crate::scene::surface::Checkpoint;
use crate::scene::surface::Scene;
use crate::scene::surface::percentiles_sorted;
use crate::scene::surface::summary;

pub(super) fn readback_latency(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    for (width, height) in [(1u32, 1u32), (64, 64), (1280, 720), (1920, 1080)] {
        let mut scene = Scene::gpu(ctx, width.max(64), height.max(64))?;
        scene.event(&VmEvent::FrameStart { frame: 1 });
        scene.cg(1, "P", "", 0, Some(SizeU32 { width, height }));
        let mut samples = Vec::new();
        let mut bytes = 0usize;
        let mut size = SizeU32 { width, height };
        for run in 0..7u64 {
            scene.paint(
                1,
                "P",
                COLOURS[(run % 4) as usize] + run as i64,
                SizeU32 { width, height },
            );
            let started = Instant::now();
            let (size_, pixels) = scene.pixels("P").ok_or("readback lost the painted layer")?;
            samples.push(started.elapsed().as_micros() as u64);
            bytes = pixels.len();
            size = size_;
        }
        let (p50, _, max) = percentiles_sorted(&samples);
        scene.check_sink("readback latency")?;
        checkpoint(&format!(
            "save read point {}x{} ({bytes} bytes): p50={p50}us max={max}us",
            size.width, size.height
        ));
    }
    Ok(())
}

pub(super) fn read_points_per_tick(ctx: &GpuContext, checkpoint: Checkpoint<'_>) -> Result<(), String> {
    const LAYERS: u64 = 8;
    for reads in [0u64, 1, 2, 4, 8] {
        let mut scene = Scene::gpu(ctx, 1280, 720)?;
        scene.publish(b"tile", 320, 180);
        let mut samples = Vec::new();
        for tick in 0..40u64 {
            let frame = tick + 2;
            let sample = scene.tick(frame, |scene| {
                for index in 0..LAYERS {
                    let name = format!("L{index}");
                    if tick == 0 {
                        scene.cg(frame, &name, "tile", index as i64, None);
                    }
                    scene.paint(
                        frame,
                        &name,
                        COLOURS[(tick % 4) as usize] + index as i64,
                        SizeU32 {
                            width: 320,
                            height: 180,
                        },
                    );
                }
                for index in 0..reads {
                    if scene.pixels(&format!("L{index}")).is_none() {
                        return;
                    }
                }
            })?;
            samples.push(sample);
        }
        scene.check_sink("read points per tick")?;
        let first = samples[0];
        let last = samples[samples.len() - 1];
        let readback_bytes = last.readback_bytes.saturating_sub(first.readback_bytes);
        if reads > 0 && readback_bytes == 0 {
            return Err(format!("read points={reads}: the reads never reached the GPU readback"));
        }
        let readpoint_submits = last.readpoint_submits.saturating_sub(first.readpoint_submits);
        if reads > 0 && readpoint_submits < samples.len() as u64 - 1 {
            return Err(format!(
                "read points={reads}: {readpoint_submits} read-point submits for {} reading ticks",
                samples.len() - 1
            ));
        }
        checkpoint(&format!("read points={reads}: {}", summary(&samples)));
    }
    Ok(())
}
