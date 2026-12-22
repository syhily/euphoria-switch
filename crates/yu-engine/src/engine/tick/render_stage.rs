use std::sync::Arc;
use std::time::Instant;

use yu_gfx::TextureRef;
use yu_render::soft::frame_has_drawable_output;

use crate::Failure;
use crate::engine::Engine;

type StageRenderOutput = crate::CliResult<(
    yu_gfx::CompositorFrame,
    f64,
    std::sync::Arc<yu_render::core::Surface>,
    std::sync::Arc<yu_render::core::RenderReport>,
    bool,
    f64,
    bool,
)>;

impl Engine {
    pub(crate) fn apply_text_and_render_frame(
        &mut self,
        text_frame: Option<yu_model::text::TextFrame>,
        skip_frame: bool,
        tick_started: std::time::Instant,
    ) -> StageRenderOutput {
        {
            let state = self
                .state
                .as_ref()
                .ok_or_else(|| Failure::runtime("engine not started"))?;
            let mut gfx = state.borrow_mut();
            match text_frame {
                Some(frame) => {
                    gfx.apply_text_frame(&frame);
                }
                None => {
                    gfx.clear_text_pending();
                }
            }
        }
        let build_started = Instant::now();
        let frame = self
            .state
            .as_ref()
            .ok_or_else(|| Failure::runtime("engine not started"))?
            .borrow()
            .frame();
        self.last_frame_build_ms = build_started.elapsed().as_secs_f64() * 1000.0;
        let tick_ms = tick_started.elapsed().as_secs_f64() * 1000.0;
        let drawable = frame_has_drawable_output(&frame);
        let unchanged = self
            .last_frame
            .as_ref()
            .is_some_and(|previous| frame.same_output(previous));
        let will_render = ((self.opts.render && !unchanged) || self.last_render_out.is_none())
            && (!skip_frame || self.last_render_out.is_none());
        if will_render {
            let sweep_started = Instant::now();
            let mut missing_assets: Vec<Vec<u8>> = Vec::new();
            {
                let mut seen: std::collections::BTreeSet<&[u8]> = std::collections::BTreeSet::new();
                for layer in &frame.layers {
                    if let TextureRef::Asset(key) = &layer.texture
                        && !self.renderer.asset_cached(key)
                        && seen.insert(&key[..])
                    {
                        missing_assets.push(key.to_vec());
                    }
                }
                for draw in frame.text_draws.iter() {
                    let Some(image) = &draw.image else { continue };
                    if !self.renderer.asset_cached(&image.asset) && seen.insert(image.asset.as_slice()) {
                        missing_assets.push(image.asset.clone());
                    }
                }
            }
            if !missing_assets.is_empty() {
                let (assets, errors) = self.renderer.preload_assets(&missing_assets);
                let ms = sweep_started.elapsed().as_secs_f64() * 1000.0;
                self.last_preload_ms += ms;
                self.last_preload_assets += assets;
                self.last_preload_errors += errors;
            }
        }
        let render_started = Instant::now();
        let (surface, report, screen, rendered_now) = if will_render {
            let out = self.renderer.render(&frame)?;
            self.last_render_out = Some(out.clone());
            (out.0, out.1, out.2, true)
        } else {
            (
                self.last_render_out
                    .as_ref()
                    .map(|out| out.0.clone())
                    .ok_or_else(|| Failure::runtime("no cached render output"))?,
                self.last_render_out
                    .as_ref()
                    .map(|out| Arc::clone(&out.1))
                    .ok_or_else(|| Failure::runtime("no cached render output"))?,
                self.last_render_out.as_ref().and_then(|out| out.2),
                false,
            )
        };
        if let Some(state) = &self.state {
            if rendered_now && self.renderer.is_wgpu() {
                state.borrow().commit_baked(&report.failed_targets);
            } else if !skip_frame {
                state.borrow().discard_baked();
            }
        }
        self.last_screen = screen;
        let render_ms = render_started.elapsed().as_secs_f64() * 1000.0;
        Ok((frame, tick_ms, surface, report, rendered_now, render_ms, drawable))
    }
}
