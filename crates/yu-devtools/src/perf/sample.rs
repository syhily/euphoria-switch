use yu_engine::engine::FrameReport;
use yu_format::json::Value as Json;
use yu_render::core::RenderPhases;

use crate::perf::report::json_num;
use crate::perf::report::json_obj;

#[derive(Clone, Copy)]
pub struct RenderSample {
    pub frame: u64,
    pub render_ms: f64,
    pub phases: RenderPhases,
}

#[derive(Clone)]
pub struct TickSample {
    pub graphics_host: Option<std::sync::Arc<yu_engine::graphics_profile::GraphicsProfile>>,
    pub pump_profile: Option<std::sync::Arc<yu_engine::graphics_profile::PumpSample>>,
    pub frame: u64,
    pub commands: u32,
    pub tick_ms: f64,
    pub pump_ms: f64,
    pub outside_pump_ms: f64,
    pub build_ms: f64,
    pub tick_preload_ms: f64,
    pub sweep_ms: f64,
    pub render_ms: f64,
}

impl TickSample {
    pub fn new(report: &FrameReport, build_ms: f64, preload_ms: f64) -> Self {
        Self {
            graphics_host: report.graphics_host.clone(),
            pump_profile: report.pump_profile.clone(),
            frame: report.frame,
            commands: report.commands,
            tick_ms: report.tick_ms,
            pump_ms: report.pump_ms,
            outside_pump_ms: (report.tick_ms - report.pump_ms - build_ms - report.tick_preload_ms).max(0.0),
            build_ms,
            tick_preload_ms: report.tick_preload_ms,
            sweep_ms: (preload_ms - report.tick_preload_ms).max(0.0),
            render_ms: report.render_ms,
        }
    }

    pub fn vm_ms(&self) -> f64 {
        self.pump_ms + self.outside_pump_ms
    }

    pub fn graphics_json(&self) -> Json {
        let Some(profile) = &self.graphics_host else {
            return Json::Null;
        };
        let mut total = 0.0;
        let mut costs = Vec::new();
        for (&name, cost) in profile.iter() {
            let ms = cost.elapsed.as_secs_f64() * 1000.0;
            total += ms;
            costs.push((
                name,
                json_obj(vec![
                    ("calls", json_num(cost.calls as f64)),
                    ("items", json_num(cost.items as f64)),
                    ("ms", json_num(ms)),
                ]),
            ));
        }
        let mut fields = vec![
            ("operations", json_obj(costs)),
            ("total_ms", json_num(total)),
            ("remaining_pump_ms", json_num(self.pump_ms - total)),
        ];
        if let Some(pump) = &self.pump_profile {
            let scheduler = &pump.scheduler;
            let wait = scheduler.wait_check.as_secs_f64() * 1000.0;
            let mut sound_ms = 0.0;
            let sound = pump.sound.as_ref().map(|ops| {
                json_obj(
                    ops.iter()
                        .map(|(&name, cost)| {
                            let ms = cost.elapsed.as_secs_f64() * 1000.0;
                            sound_ms += ms;
                            (
                                name,
                                json_obj(vec![("calls", json_num(cost.calls as f64)), ("ms", json_num(ms))]),
                            )
                        })
                        .collect(),
                )
            });
            fields.extend([
                ("logical_frames", json_num(pump.logical_frames as f64)),
                ("tasks_stepped", json_num(pump.tasks_stepped as f64)),
                ("wait_checks", json_num(scheduler.wait_checks as f64)),
                ("blocked", json_num(scheduler.blocked as f64)),
                ("wait_check_ms", json_num(wait)),
                ("bursts", json_num(scheduler.bursts as f64)),
                (
                    "burst_inclusive_ms",
                    json_num(scheduler.execution.as_secs_f64() * 1000.0),
                ),
                ("sound_host", sound.unwrap_or(Json::Null)),
                ("sound_ms", json_num(sound_ms)),
                ("unattributed_ms", json_num(self.pump_ms - total - sound_ms - wait)),
            ]);
        }
        json_obj(fields)
    }
}
