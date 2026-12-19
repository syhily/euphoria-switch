use std::fmt::Write as _;

use crate::perf::result::Level;
use crate::perf::result::ScenarioResult;
use crate::perf::result::StepResult;

pub(crate) fn evaluate_step(result: &mut ScenarioResult, step: &StepResult, strict_transitions: bool) {
    let level = if step.warm {
        Level::Info
    } else if step.transition {
        if strict_transitions { Level::Warn } else { Level::Info }
    } else {
        Level::Warn
    };
    if step.frames == 0 {
        return;
    }
    if let Some(peak) = step.peak_tick.as_ref().filter(|sample| sample.tick_ms > 25.0) {
        result.find(
            level,
            step.name,
            "tick-heavy",
            format!(
                "frame {} tick {:.1}ms (commands={}, pump={:.1}ms, other={:.1}ms, build={:.1}ms, preload={:.1}ms)",
                peak.frame,
                peak.tick_ms,
                peak.commands,
                peak.pump_ms,
                peak.outside_pump_ms,
                peak.build_ms,
                peak.tick_preload_ms
            ),
        );
    }
    if step.max_ms > 60.0 && step.max_ms > step.p50_ms * 6.0 {
        let mut detail = format!(
            "frame {:.1}ms (p50 {:.1}ms), commands={}, ops={}, layers={}",
            step.max_ms, step.p50_ms, step.max_commands, step.max_ops, step.max_layers
        );
        if step.max_build_ms > 1.0 {
            let _ = write!(detail, ", build={:.1}ms", step.max_build_ms);
        }
        if step.max_preload_ms > 1.0 {
            let _ = write!(detail, ", preload={:.1}ms", step.max_preload_ms);
        }
        result.find(level, step.name, "spike", detail);
    }
    let avg_commands = if step.frames > 0 {
        step.commands as f64 / f64::from(step.frames)
    } else {
        0.0
    };
    if avg_commands > 15_000.0 {
        result.find(
            level,
            step.name,
            "command-heavy",
            format!(
                "average {:.0} VM commands per frame ({:.0} total / {} frames)",
                avg_commands, step.commands, step.frames
            ),
        );
    }
    if step.max_commands > 50_000 && f64::from(step.max_commands) > avg_commands.max(1.0) * 5.0 {
        result.find(
            level,
            step.name,
            "command-burst",
            format!(
                "{:.0} VM commands in one frame (mean {:.0}/frame, ×{:.1}); watch batched script paths",
                step.max_commands,
                avg_commands,
                f64::from(step.max_commands) / avg_commands.max(1.0)
            ),
        );
    }

    if !step.warm && step.max_commands >= 30_000 {
        result.find(
            Level::Warn,
            step.name,
            "burst-frame",
            format!(
                "{} commands in one frame ≥ 30000 (over a console frame budget; mean {:.0}/frame)",
                step.max_commands, avg_commands
            ),
        );
    }

    if step.glyph_evictions >= 256 {
        result.find(
            Level::Warn,
            step.name,
            "glyph-churn",
            format!(
                "glyph cache evicted {} times (misses {} / inserts {}); the working set flips within the cache",
                step.glyph_evictions, step.glyph_misses, step.glyph_insertions
            ),
        );
    }
    let avg_glyph_misses = f64::from(step.glyph_misses as u32) / f64::from(step.frames.max(1));
    if avg_glyph_misses >= 150.0 {
        result.find(
            Level::Info,
            step.name,
            "glyph-raster-heavy",
            format!(
                "average {:.0} newly rasterized glyphs per frame (misses {} / {} frames)",
                avg_glyph_misses, step.glyph_misses, step.frames
            ),
        );
    }
    let avg_varact = step.varact_ops as f64 / f64::from(step.frames.max(1));
    if avg_varact >= 2_000.0 {
        result.find(
            Level::Info,
            step.name,
            "varact-heavy",
            format!(
                "average {:.0} VARACT string sub-ops per frame ({:.1}KB payload/frame)",
                avg_varact,
                step.varact_bytes as f64 / f64::from(step.frames.max(1)) / 1024.0
            ),
        );
    }
    if step.max_layers > 3_000 {
        result.find(
            level,
            step.name,
            "layer-flood",
            format!("{} layers in one frame", step.max_layers),
        );
    }
    if step.max_ops > 1_000 {
        result.find(
            level,
            step.name,
            "op-flood",
            format!("{} draw ops in one frame", step.max_ops),
        );
    }
    if step.max_build_ms > 8.0 {
        result.find(
            level,
            step.name,
            "build-heavy",
            format!("frame() build {:.1}ms", step.max_build_ms),
        );
    }
    if step.max_render_ms > 25.0 {
        result.find(
            Level::Info,
            step.name,
            "render-heavy",
            format!(
                "soft render {:.1}ms (the console uses the GPU; not comparable)",
                step.max_render_ms
            ),
        );
    }
    if step.max_preload_ms > 15.0 {
        result.find(
            level,
            step.name,
            "preload-heavy",
            format!("asset preload {:.1}ms", step.max_preload_ms),
        );
    }
    if step.underruns > 0 {
        result.find(
            level,
            step.name,
            "sound-underrun",
            format!("audio underruns: {}", step.underruns),
        );
    }
    if step.slow_seeks > 0 {
        result.find(
            level,
            step.name,
            "sound-seek",
            format!("slow seeks: {}", step.slow_seeks),
        );
    }
    if step.max_sound_decode_ms > 8.0 {
        result.find(
            level,
            step.name,
            "sound-decode",
            format!("in-tick decode {:.1}ms", step.max_sound_decode_ms),
        );
    }
    if step.drift > 1.6 {
        result.find(
            if step.warm { Level::Info } else { Level::Warn },
            step.name,
            "drift",
            format!(
                "second-half p50 is {:.2}× the first half ({}→{} frames)",
                step.drift, step.start_frame, step.end_frame
            ),
        );
    }
}
