use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let root = args.get(1).map_or("game", String::as_str);
    let frames = args
        .get(2)
        .map_or(900, |value| value.parse::<u32>().expect("frame count"));
    let shot = args
        .get(3)
        .map_or("target/euphoria-smoke.png", String::as_str);
    let click_interval = args
        .get(4)
        .map_or(0, |value| value.parse::<u32>().expect("click interval"));
    let save = Path::new("target/switch-save");
    let mut engine = yu_host_switch::create_engine(Path::new(root), save).expect("engine creation");
    for frame in 0..frames {
        if click_interval > 0 && frame % click_interval == 0 {
            engine.set_cursor(820, 405);
            engine.set_input("MOUSE_L", true);
        } else if click_interval > 0 && frame % click_interval == 1 {
            engine.set_input("MOUSE_L", false);
        }
        engine.tick().expect("running game frames");
    }
    let bytes = engine
        .write_png(Path::new(shot))
        .expect("writing screenshots");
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
    println!("translation_stats={:?}", engine.translation_stats());
}
