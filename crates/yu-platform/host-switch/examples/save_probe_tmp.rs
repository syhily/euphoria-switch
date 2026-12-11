use std::path::Path;

use yu_host_switch::create_engine;

const ADVANCE: (i64, i64) = (820, 405);

fn call(engine: &mut yu_engine::engine::Engine, label: &[u8]) {
    let task = if engine.script_running("scenario_start.txt") { "es.IDSubTask" } else { "es.IDBtnTask" };
    let ok = engine.call_task_at_label(task, label).expect("call");
    println!("call {} ok={}", String::from_utf8_lossy(label), ok);
}

fn main() {
    if std::env::var_os("EUPHORIA_PROBE_LOG").is_some() {
        struct StderrLogger;
        impl log::Log for StderrLogger {
            fn enabled(&self, _: &log::Metadata) -> bool { true }
            fn log(&self, record: &log::Record) { eprintln!("[{}] {}", record.level(), record.args()); }
            fn flush(&self) {}
        }
        static LOGGER: StderrLogger = StderrLogger;
        let _ = log::set_logger(&LOGGER);
        log::set_max_level(log::LevelFilter::Info);
    }
    let save = std::path::Path::new("target/save-screenshot-probe");
    let _ = std::fs::remove_dir_all(save);
    let mut engine = create_engine(Path::new("game"), save).expect("engine");

    for _ in 0..420 { engine.tick().expect("boot"); }
    for _ in 0..120 { engine.tick().expect("title idle"); }
    for i in 0..520 {
        if i % 10 == 0 {
            engine.set_cursor(ADVANCE.0, ADVANCE.1);
            engine.set_input("MOUSE_L", true);
        } else if i % 10 == 1 {
            engine.set_input("MOUSE_L", false);
        }
        engine.tick().expect("warm");
    }
    for _ in 0..60 { engine.tick().expect("warm tail"); }
    engine.write_png(std::path::Path::new("target/save-screenshot-game.png")).expect("game png");
    println!("script={:?}", engine.current_position());

    call(&mut engine, b"ES.GAMEMAIN.BTN.MENU.ON");
    for _ in 0..60 { engine.tick().expect("menu"); }
    call(&mut engine, b"ES.MENU.BTN.SAVE.ON");
    for _ in 0..120 { engine.tick().expect("save page"); }
    engine.write_png(std::path::Path::new("target/save-screenshot-page.png")).expect("page png");

    engine.set_cursor(130, 190);
    engine.set_input("MOUSE_L", true);
    engine.tick().expect("slot down");
    engine.set_input("MOUSE_L", false);
    for _ in 0..60 { engine.tick().expect("slot"); }
    call(&mut engine, b"ES.SAVE.BTN.PLATE.ON");
    for _ in 0..180 { engine.tick().expect("save"); }
    engine.write_png(std::path::Path::new("target/save-screenshot-after.png")).expect("after png");

    println!("script={:?}", engine.current_position());
    let snapshot = engine.save_snapshot().expect("save snapshot");
    println!("save_calls={} load_calls={} saveend_calls={}", snapshot.save_calls, snapshot.load_calls, snapshot.saveend_calls);
    let mut totals = engine.take_frame_diag_totals();
    totals.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    for (d, n) in totals.iter().take(30) {
        println!("diag [{}] {} x{} {}", d.command, d.code, n, d.detail.chars().take(140).collect::<String>());
    }
}
