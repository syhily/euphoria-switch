use crate::perf::report::overall;
use crate::perf::result::Level;
use crate::perf::result::ScenarioResult;
use crate::perf::result::SlowFrame;
use crate::perf::result::StepResult;

pub(super) fn print_findings(results: &[ScenarioResult]) -> (u64, u64, u64) {
    let mut counts = [0u64; 3];
    for result in results {
        for finding in &result.findings {
            counts[finding.level as usize] += 1;
        }
    }
    if counts[1] + counts[2] > 0 {
        println!("\n== findings ==");
        for result in results {
            for finding in &result.findings {
                if finding.level >= Level::Warn {
                    println!(
                        "[{}] {} / {} / {}: {}",
                        finding.level.as_str(),
                        finding.scenario,
                        finding.step,
                        finding.kind,
                        finding.detail
                    );
                }
            }
        }
    }
    let info = results
        .iter()
        .flat_map(|result| result.findings.iter())
        .filter(|finding| finding.level == Level::Info)
        .take(12);
    let mut printed = false;
    for finding in info {
        if !printed {
            println!("\n== info ==");
            printed = true;
        }
        println!(
            "[info] {} / {} / {}: {}",
            finding.scenario, finding.step, finding.kind, finding.detail
        );
    }
    (counts[0], counts[1], counts[2])
}

pub(super) fn print_hotspots(results: &[ScenarioResult]) {
    let mut steps: Vec<(&ScenarioResult, &StepResult)> = results
        .iter()
        .flat_map(|result| result.steps.iter().map(move |step| (result, step)))
        .filter(|(_, step)| step.frames > 0 && !step.warm)
        .collect();
    steps.sort_by(|a, b| b.1.p99_ms.partial_cmp(&a.1.p99_ms).unwrap_or(std::cmp::Ordering::Equal));
    println!("\n== hot spots: steps by p99 (non-warm) ==");
    println!(
        "{:<24} {:>9} {:>9} {:>12} {:>9} {:>7}",
        "scenario/step", "p99", "max", "max_commands", "layers", "kind"
    );
    for (result, step) in steps.iter().take(10) {
        println!(
            "{:<24} {:>8.2}ms {:>8.2}ms {:>12} {:>9} {:>7}",
            format!("{}/{}", result.name, step.name),
            step.p99_ms,
            step.max_ms,
            step.max_commands,
            step.max_layers,
            if step.transition { "page" } else { "input" }
        );
    }

    let mut frames: Vec<(&ScenarioResult, &SlowFrame)> = results
        .iter()
        .flat_map(|result| result.slow_frames.iter().map(move |frame| (result, frame)))
        .collect();
    frames.sort_by(|a, b| {
        b.1.report
            .ms
            .partial_cmp(&a.1.report.ms)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    println!("\n== hot spots: slowest frames (non-warm) ==");
    for (result, frame) in frames.iter().take(12) {
        println!(
            "{}/{} frame {}: {:.1}ms(tick {:.1}/render {:.1}, cmd {}, ops {}, layers {}) {}",
            result.name,
            frame.step,
            frame.report.frame,
            frame.report.ms,
            frame.report.tick_ms,
            frame.report.render_ms,
            frame.report.commands,
            frame.report.ops,
            frame.report.layers,
            frame.position.clone().unwrap_or_default()
        );
    }
}

pub(super) fn print_summary(results: &[ScenarioResult]) {
    println!("\n== summary ==");
    println!("\nScenario percentiles count non-warmup frames only; see warm-* steps for startup/load spikes.");
    println!(
        "{:<16} {:>7} {:>8} {:>8} {:>8} {:>9} {:>9} {:>22}",
        "scenario", "wall_s", "p50", "p95", "p99", "max", "slowest", "slowest_at"
    );
    for result in results {
        let overall = overall(result);
        let slow = result.slow_frames.first();
        println!(
            "{:<16} {:>7.1} {:>7.2}ms {:>7.2}ms {:>7.2}ms {:>8.2}ms {:>8.0}ms {}",
            result.name,
            result.wall_s,
            overall.p50,
            overall.p95,
            overall.p99,
            overall.max,
            slow.map_or(0.0, |f| f.report.ms),
            slow.and_then(|f| f.position.clone()).unwrap_or_default()
        );
    }
    println!(
        "\n{:<16} {:>8} {:>10} {:>10} {:>8}",
        "scenario", "frames", "worst_step", "worst_p99", "audit_layers"
    );
    for result in results {
        let worst = result
            .steps
            .iter()
            .filter(|step| step.frames > 0 && !step.warm)
            .max_by(|a, b| a.p99_ms.partial_cmp(&b.p99_ms).unwrap_or(std::cmp::Ordering::Equal));
        let layers = result.audits.last().map_or(0, |audit| audit.layers);
        println!(
            "{:<16} {:>8} {:>10} {:>9.2}ms {:>8}",
            result.name,
            overall(result).frames,
            worst.map_or("-", |step| step.name),
            worst.map_or(0.0, |step| step.p99_ms),
            layers
        );
    }
}
