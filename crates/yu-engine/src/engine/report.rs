mod profile;

use yu_gfx::CompositorFrame;
use yu_render::core::RenderReport;

use crate::engine::Engine;
use crate::engine::options::FrameDiagTotal;

impl Engine {
    pub fn take_frame_diag_totals(&mut self) -> Vec<(yu_gfx::FrameDiag, u64)> {
        let totals = std::mem::take(&mut self.report.frame_diag_totals);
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
                .report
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

impl Engine {
    pub fn last_frame(&self) -> Option<&CompositorFrame> {
        self.render.last_frame.as_ref()
    }

    pub fn render_report(&self) -> Option<&RenderReport> {
        self.render.last_render.as_deref()
    }

    pub fn frame_build_ms(&self) -> f64 {
        self.render.last_frame_build_ms
    }
}
