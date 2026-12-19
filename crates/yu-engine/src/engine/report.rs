mod profile;
mod summary;

use yu_gfx::CompositorFrame;
use yu_render::core::RenderPhases;

use crate::engine::DiagReport;
use crate::engine::Engine;
use crate::engine::Renderer;
use crate::engine::WaitingTask;
use crate::engine::boot::average;
use crate::engine::options::FrameDiagTotal;

impl Engine {
    pub fn render_phases(&self) -> Option<RenderPhases> {
        match &self.renderer {
            Renderer::Wgpu { renderer, .. } => Some(renderer.render_phases()),
            Renderer::Soft(_) => None,
        }
    }

    pub fn wgpu_reconciled(&self) -> Option<bool> {
        match &self.renderer {
            Renderer::Wgpu { check, configured, .. } => {
                if !*configured {
                    return None;
                }
                Some(check.is_none())
            }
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

    pub fn frame_diagnostics(&self) -> Vec<yu_gfx::FrameDiag> {
        self.last_frame
            .as_ref()
            .map(|frame| frame.diagnostics.clone())
            .unwrap_or_default()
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

    pub fn take_diag_report(&mut self) -> DiagReport {
        let mut diags = self.take_diags();

        diags.extend(self.take_save_diags());
        diags.extend(self.take_sound_diags());
        let mut report = DiagReport {
            frame: self.frame,
            diags,
            sound_diags_dropped: self.sound_diags_dropped,
            ..DiagReport::default()
        };
        if let Some(vm) = self.vm.as_ref() {
            report.script_errors = vm.script_errors().to_vec();
            report.unimplemented_cmds = vm
                .unimplemented_cmds()
                .iter()
                .map(|(name, hits)| (name.clone(), *hits))
                .collect();
            for node in vm.scheduler().nodes() {
                let waiting = node.wait_frames > 0 || node.deadline_ms.is_some() || node.text_rest;
                if waiting {
                    report.waiting_tasks.push(WaitingTask {
                        id: node.id.to_string(),
                        main: node.main,
                        script: node.script_id,
                        pc: node.pc,
                        wait_frames: node.wait_frames,
                        deadline_ms: node.deadline_ms,
                        text_rest: node.text_rest,
                        enabled: node.enabled,
                    });
                }
            }
        }
        report.sound_layers = self.sound_layers();
        if let Some(snapshot) = self.save_snapshot() {
            report.save_slots = snapshot.slots.len();
            report.save_reservations = snapshot.reservations.len();
            report.save_calls = snapshot.save_calls;
            report.load_calls = snapshot.load_calls;
            report.saveend_calls = snapshot.saveend_calls;
            report.fileact_calls = snapshot.fileact_calls;
        }
        report
    }
}
