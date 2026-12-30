use std::sync::Arc;
use std::time::Instant;

use yu_gfx::TextureRef;
use yu_render::core::frame_has_drawable_output;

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
        suppress_render: bool,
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
            let (pending, _, style, _) = gfx.text_state();
            self.renderer.prefetch_text_page(pending, style);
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
        let will_render = if self.last_render_out.is_none() {
            true
        } else {
            !skip_frame && !suppress_render && self.opts.render && !unchanged
        };
        // Official 0x4040f8 keeps preloading on a skipped-present frame so the next presented frame does not stall.
        let preload = will_render || (self.opts.render && !skip_frame && !unchanged && suppress_render);
        if preload {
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
                self.renderer.preload_assets(&missing_assets);
            }
        }
        let render_started = Instant::now();
        let (surface, report, rendered_now) = if will_render {
            match self.renderer.render(&frame) {
                Ok(out) => {
                    let report = Arc::new(out.report);
                    self.last_render_out = Some((Arc::clone(&out.surface), Arc::clone(&report)));
                    (out.surface, report, true)
                }
                Err(diag) if diag.severity == yu_diag::Severity::Recoverable && self.last_render_out.is_some() => {
                    log::warn!(target: "yu-render", "recoverable render error; keeping previous frame: {diag}");
                    self.last_render_out
                        .as_ref()
                        .map(|(surface, report)| (Arc::clone(surface), Arc::clone(report), false))
                        .ok_or_else(|| Failure::runtime("cached render output missing"))?
                }
                Err(diag) => return Err(Failure::runtime(format!("render failed: {diag}"))),
            }
        } else {
            self.last_render_out
                .as_ref()
                .map(|(surface, report)| (Arc::clone(surface), Arc::clone(report), false))
                .ok_or_else(|| Failure::runtime("no cached render output"))?
        };
        if let Some(state) = &self.state {
            if rendered_now && self.renderer.as_wgpu().is_some() {
                state.borrow().commit_baked(&report.failed_targets);
            } else {
                state.borrow().discard_baked();
            }
        }
        let render_ms = render_started.elapsed().as_secs_f64() * 1000.0;
        Ok((frame, tick_ms, surface, report, rendered_now, render_ms, drawable))
    }
}
