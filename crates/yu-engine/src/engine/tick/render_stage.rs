use std::sync::Arc;
use std::time::Instant;

use yu_gfx::TextureRef;
use yu_render::soft::frame_has_drawable_output;

use crate::Failure;
use crate::engine::Engine;
use crate::engine::trace::dump_frame_surface;
use crate::engine::trace::write_frame_digest;

#[derive(Clone, Debug)]
pub(crate) struct TickTimingMarks {
    pub t_after_movie: std::time::Duration,
    pub t_after_preload: std::time::Duration,
    pub tick_preload_ms: f64,
    pub t_vm: std::time::Duration,
    pub before_vm: std::time::Duration,
    pub pump_ms: f64,
    pub commands_pumped: u64,
}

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
        params: TickTimingMarks,
    ) -> StageRenderOutput {
        let TickTimingMarks {
            t_after_movie,
            t_after_preload,
            tick_preload_ms,
            t_vm,
            before_vm,
            pump_ms,
            commands_pumped,
        } = params;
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
        let t_after_text = tick_started.elapsed();
        let build_started = Instant::now();
        let frame = self
            .state
            .as_ref()
            .ok_or_else(|| Failure::runtime("engine not started"))?
            .borrow()
            .frame();
        self.last_frame_build_ms = build_started.elapsed().as_secs_f64() * 1000.0;
        let tick_ms = tick_started.elapsed().as_secs_f64() * 1000.0;
        if self.opts.tuning.tick_split && tick_ms >= 8.0 {
            log::warn!(
                target : "yu-kernel",
                "[ticksplit] frame={} total={:.1}ms setup={:.1} pump={:.1} post={:.1} preload={:.1} movie={:.1} text={:.1} build={:.1} cmds={}",
                self.frame, tick_ms, before_vm.as_secs_f64() * 1e3, pump_ms,
                ((t_after_preload - t_vm).as_secs_f64() * 1e3 - tick_preload_ms)
                .max(0.0), tick_preload_ms, (t_after_movie - t_after_preload)
                .as_secs_f64() * 1e3, (t_after_text - t_after_movie).as_secs_f64() * 1e3,
                self.last_frame_build_ms, commands_pumped
            );
        }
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
                        && seen.insert(key.as_slice())
                    {
                        missing_assets.push(key.clone());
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
        if let Some(trace) = self.command_trace.clone()
            && let Some(frame) = trace.take_pending_snapshot()
            && let Some(state) = &self.state
        {
            let snapshot = state.borrow().trace_snapshot();
            trace.write_snapshot(frame, &snapshot);
        }
        write_frame_digest(&mut self.frame_digest, self.frame, &surface);
        self.write_vm_digest(self.frame);
        if let Some(dir) = &self.frame_dump_dir {
            dump_frame_surface(dir, &self.frame_dump_selection, self.frame, &surface);
        }
        self.last_screen = screen;
        let render_ms = render_started.elapsed().as_secs_f64() * 1000.0;
        Ok((frame, tick_ms, surface, report, rendered_now, render_ms, drawable))
    }
}
