use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let root = args.get(1).map_or("game", String::as_str);
    let frames = args
        .get(2)
        .map_or(900, |value| value.parse::<u32>().expect("帧数"));
    let shot = args
        .get(3)
        .map_or("target/euphoria-smoke.png", String::as_str);
    let save = Path::new("target/switch-save");
    let mut engine = yu_host_switch::create_engine(Path::new(root), save).expect("创建引擎");
    for _ in 0..frames {
        engine.tick().expect("执行游戏帧");
    }
    let bytes = engine.write_png(Path::new(shot)).expect("写出截图");
    let report = engine.last_report();
    let viewport = engine.viewport();
    println!(
        "game={} frame={} viewport={}x{} layers={} ops={} boot_ms={:.2} tick_avg_ms={:.2} render_avg_ms={:.2} png={} bytes={}",
        engine.identity().display_title(),
        report.frame,
        viewport.width,
        viewport.height,
        report.layers,
        report.ops,
        engine.boot_ms(),
        engine.tick_avg_ms(),
        engine.render_avg_ms(),
        shot,
        bytes
    );
}
