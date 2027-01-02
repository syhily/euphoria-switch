#![allow(clippy::unwrap_used)]

use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let root = args.get(1).map_or("game", String::as_str);
    let frames = args
        .get(2)
        .map_or(900, |value| value.parse::<u32>().expect("frame count"));
    let shot = args.get(3).map_or("target/euphoria-smoke.png", String::as_str);
    let click_interval = args
        .get(4)
        .map_or(0, |value| value.parse::<u32>().expect("click interval"));
    let clicks: Vec<(u32, i64, i64)> = args.get(5).map_or(Vec::new(), |script| {
        script
            .split(';')
            .filter(|step| !step.is_empty())
            .map(|step| {
                let mut fields = step.split(':');
                let frame = fields.next().unwrap().parse::<u32>().expect("frame");
                let x = fields.next().unwrap().parse::<i64>().expect("x");
                let y = fields.next().unwrap().parse::<i64>().expect("y");
                (frame, x, y)
            })
            .collect()
    });
    let save = Path::new("target/switch-save");
    let mut engine = yu_devtools::create_game_engine(Path::new(root), save).expect("engine creation");
    for frame in 0..frames {
        if click_interval > 0 && frame % click_interval == 0 {
            engine.set_cursor(820, 405);
            engine.set_input("MOUSE_L", true);
        } else if click_interval > 0 && frame % click_interval == 1 {
            engine.set_input("MOUSE_L", false);
        }
        if let Some((_, x, y)) = clicks.iter().find(|(at, _, _)| *at == frame) {
            engine.set_cursor(*x, *y);
            engine.set_input("MOUSE_L", true);
        } else if clicks.iter().any(|(at, _, _)| *at + 1 == frame) {
            engine.set_input("MOUSE_L", false);
        }
        engine.tick().expect("running game frames");
    }
    let bytes = engine.write_png(Path::new(shot)).expect("writing screenshots");
    let report = engine.last_report();
    let viewport = engine.viewport();
    println!(
        "game={} frame={} viewport={}x{} layers={} ops={} png={} bytes={}",
        engine.identity().display_title(),
        report.frame,
        viewport.width,
        viewport.height,
        report.layers,
        report.ops,
        shot,
        bytes
    );
    println!("translation_counts={:?}", engine.translation_counts());
    let Some(gfx) = engine.gfx_state() else {
        return;
    };
    let stats = gfx.surfaces.surface_stats();
    let kinds = yu_gfx::SurfaceCommandKind::ALL
        .iter()
        .filter_map(|kind| {
            let index = kind.index();
            (stats.kind_calls[index] > 0).then(|| {
                format!(
                    "{}={}/{}gpu/{}us/{}kus",
                    kind.name(),
                    stats.kind_calls[index],
                    stats.kind_gpu[index],
                    stats.kind_us[index],
                    stats.kind_kernel_ns[index] / 1000
                )
            })
        })
        .collect::<Vec<_>>();
    let ops = yu_gfx::SurfaceOpClass::ALL
        .iter()
        .filter(|class| stats.op_calls[class.index()] > 0)
        .map(|class| {
            format!(
                "{}={}/{}",
                class.name(),
                stats.op_calls[class.index()],
                stats.op_gpu[class.index()]
            )
        })
        .collect::<Vec<_>>();
    let sources = yu_gfx::CopySource::ALL
        .iter()
        .map(|source| format!("{}={}", source.name(), stats.copy_sources[source.index()]))
        .collect::<Vec<_>>();
    let refusals = yu_gfx::FreezeRefusal::ALL
        .iter()
        .filter(|refusal| stats.freeze_refusals[refusal.index()] > 0)
        .map(|refusal| format!("{}={}", refusal.name(), stats.freeze_refusals[refusal.index()]))
        .collect::<Vec<_>>();
    println!("surface_kinds={}", kinds.join(" "));
    println!("surface_ops={}", ops.join(" "));
    println!(
        "copy_sources={} freeze_refusals={}",
        sources.join(" "),
        if refusals.is_empty() {
            "none".to_owned()
        } else {
            refusals.join(" ")
        }
    );
}
