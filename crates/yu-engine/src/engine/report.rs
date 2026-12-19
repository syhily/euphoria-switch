mod profile;
mod summary;

use yu_gfx::CompositorFrame;
use yu_render::core::RenderPhases;

use crate::engine::Engine;
use crate::engine::Renderer;
use crate::engine::boot::average;
use crate::engine::options::FrameDiagTotal;

impl Engine {
    pub fn render_phases(&self) -> Option<RenderPhases> {
        match &self.renderer {
            Renderer::Wgpu { renderer, .. } => Some(renderer.render_phases()),
            Renderer::Soft(_) => None,
        }
    }

    pub fn textures_cached(&self) -> usize {
        match &self.renderer {
            Renderer::Soft(r) => r.textures().cache_len(),
            Renderer::Wgpu { renderer, .. } => renderer.textures().cache_len(),
        }
    }

    pub fn textures_decoded(&self) -> usize {
        match &self.renderer {
            Renderer::Soft(r) => r.textures().decoded_count() as usize,
            Renderer::Wgpu { renderer, .. } => renderer.textures().decoded_count() as usize,
        }
    }

    pub fn texture_cache_bytes(&self) -> (usize, u64) {
        match &self.renderer {
            Renderer::Soft(r) => {
                let store = r.textures();
                (store.resident_bytes(), store.evicted_count())
            }
            Renderer::Wgpu { renderer, .. } => {
                let store = renderer.textures();
                (store.resident_bytes(), store.evicted_count())
            }
        }
    }

    pub fn tick_avg_ms(&self) -> f64 {
        average(&self.tick_history)
    }

    pub fn render_avg_ms(&self) -> f64 {
        average(&self.render_history)
    }

    pub fn take_frame_diag_totals(&mut self) -> Vec<(yu_gfx::FrameDiag, u64)> {
        let totals = std::mem::take(&mut self.frame_diag_totals);
        totals
            .into_iter()
            .map(|((code, command, detail), acc)| {
                (
                    yu_gfx::FrameDiag {
                        code,
                        severity: acc.severity,
                        command,
                        detail,
                        count: 0,
                        at: acc.at,
                        at_more: acc.at_more,
                    },
                    acc.total,
                )
            })
            .collect()
    }

    pub(crate) fn accumulate_frame_diags(&mut self, frame: &CompositorFrame) {
        for d in &frame.diagnostics {
            let acc = self
                .frame_diag_totals
                .entry((d.code.clone(), d.command.clone(), d.detail.clone()))
                .or_insert(FrameDiagTotal {
                    severity: d.severity,
                    total: 0,
                    at: Vec::new(),
                    at_more: 0,
                });
            acc.total += d.count as u64;
            for at in &d.at {
                if acc.at.contains(at) {
                    continue;
                }
                if acc.at.len() < yu_gfx::MAX_FRAME_AT {
                    acc.at.push(at.clone());
                } else {
                    acc.at_more += 1;
                }
            }
        }
    }
}
