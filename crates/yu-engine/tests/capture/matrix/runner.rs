use yu_gfx::CompositorFrame;
use yu_gfx::GfxState;
use yu_gfx::ParamTable;
use yu_gfx::TextureRef;
use yu_render::soft::SoftRenderer;
use yu_render::wgpu::WgpuRenderer;

use crate::matrix::Model;
use crate::matrix::NAMES;
use crate::matrix::Step;
use crate::matrix::fixtures::bitmap_fixture;
use crate::matrix::step::Failure;
use crate::matrix::step::check_report;
use crate::matrix::step::compare;
use crate::matrix::step::empty_store;
use crate::screen_copy_table;

pub(super) struct Runner {
    pub(super) linear: bool,
    pub(super) table: ParamTable,
    pub(super) soft: SoftRenderer,
    pub(super) gpu: Option<WgpuRenderer>,
}

impl Runner {
    pub(super) fn new(gpu: bool) -> Self {
        Self {
            linear: false,
            table: screen_copy_table(),
            soft: SoftRenderer::new(empty_store()),
            gpu: gpu.then(|| {
                WgpuRenderer::new_with_context(
                    empty_store(),
                    yu_render::wgpu::test_gpu_context().expect("gpu adapter available"),
                )
                .unwrap()
            }),
        }
    }

    pub(super) fn publish_bitmap(&mut self, color: u32) {
        let pixels = bitmap_fixture(color);
        self.soft
            .textures_mut()
            .insert_rgba_with_alpha_channel(b"glyph", 2, 2, pixels.concat());
        if let Some(gpu) = &mut self.gpu {
            gpu.textures_mut()
                .insert_rgba_with_alpha_channel(b"glyph", 2, 2, pixels.concat());
        }
    }

    pub(super) fn publish_mask(&mut self, color: u32) {
        let pixels = bitmap_fixture(color).concat();
        self.soft.textures_mut().insert_rgba(b"mask", 2, 2, pixels.clone());
        if let Some(gpu) = &mut self.gpu {
            gpu.textures_mut().insert_rgba(b"mask", 2, 2, pixels);
        }
    }

    pub(super) fn render(&mut self, frame: &CompositorFrame, model: &Model, gfx: &GfxState) -> Result<(), Failure> {
        let mut previous = None;
        for _ in 0..2 {
            let out = self.soft.render_frame(frame);
            check_report(&out.report)?;
            let gpu_screen = if let Some(gpu) = &mut self.gpu {
                let out = gpu.render_frame(frame).map_err(|_| Failure::RenderError)?;
                check_report(&out.report)?;
                Some(out.surface)
            } else {
                None
            };
            let screens = (out.surface, gpu_screen);
            if previous.as_ref().is_some_and(|prev| prev != &screens) {
                return Err(Failure::StaticFrame);
            }
            previous = Some(screens);
            for (i, expected) in model.layers.iter().enumerate() {
                if model.scale_bases[i].is_some() {
                    continue;
                }
                let Some(expected) = expected else { continue };
                let layer = gfx
                    .layer(&yu_gfx::path::normalize(NAMES[i], None, false).path)
                    .ok_or(Failure::Missing(i))?;
                if let TextureRef::Snapshot(id) = layer.texture {
                    compare(
                        i,
                        &self.soft.snapshot_surface(id).ok_or(Failure::Missing(i))?.rgba,
                        expected,
                    )?;
                    if let Some(gpu) = &mut self.gpu {
                        compare(i, &gpu.read_snapshot(id).ok_or(Failure::Missing(i))?.rgba, expected)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn run(&mut self, size: (usize, usize), seed: u64, steps: &[Step]) -> Result<(), (usize, Failure)> {
        self.run_stream(size, seed, steps.iter().copied(), Self::render)
    }

    pub(super) fn reset_renderers(&mut self) {
        self.soft.reset();
        if let Some(gpu) = &mut self.gpu {
            gpu.reset();
            gpu.set_defer_snapshots(false);
        }
    }
}
