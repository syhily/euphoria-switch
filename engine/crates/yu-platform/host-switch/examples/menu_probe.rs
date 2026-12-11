//! 菜单页进出回归探针(宿主无窗口,soft 后端)。
//!
//! 复现真机报告的「进入设置/存/读档页面再退出后掉帧」:预热到游戏主画面,
//! 依次打开页面 → 退出 → 关闭菜单,打印每段逻辑帧的层数/op 数与耗时。
//! 用法:`cargo run --release -p yu-host-switch --example menu_probe -- game [warm] [mode]`
//! `mode` = `config`(默认)/`save`/`load`。

use std::path::Path;
use std::time::Instant;

use yu_host_switch::create_engine;

fn stats(label: &str, times: &[f64]) {
    if times.is_empty() {
        return;
    }
    let mut sorted = times.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let sum: f64 = sorted.iter().sum();
    let p = |q: f64| sorted[((sorted.len() - 1) as f64 * q) as usize];
    println!(
        "{label}: n={} avg={:.2}ms p50={:.2} p90={:.2} max={:.2}",
        sorted.len(),
        sum / sorted.len() as f64,
        p(0.5),
        p(0.9),
        p(1.0)
    );
}

fn config_visible(engine: &yu_engine::engine::Engine) -> bool {
    engine.last_frame().is_some_and(|frame| {
        frame.layers.iter().any(|layer| {
            layer.visible
                && layer
                    .id
                    .as_bytes()
                    .windows(b"ES.CONFIG.".len())
                    .any(|part| part == b"ES.CONFIG.")
        })
    })
}

fn run(
    engine: &mut yu_engine::engine::Engine,
    frames: usize,
    label: &str,
    click_every: usize,
) -> Vec<f64> {
    let mut times = Vec::with_capacity(frames);
    for i in 0..frames {
        if click_every > 0 && i % click_every == 0 {
            engine.set_cursor(820, 405);
            engine.set_input("MOUSE_L", true);
        } else if click_every > 0 && i % click_every == 1 {
            engine.set_input("MOUSE_L", false);
        }
        let started = Instant::now();
        engine.tick().expect("tick");
        times.push(started.elapsed().as_secs_f64() * 1e3);
        if i % 30 == 0 || i + 1 == frames {
            let report = engine.last_report();
            println!(
                "  {label} frame {i}: layers={} ops={} events={} ms={:.1}",
                report.layers,
                report.ops,
                engine.events_drained(),
                times[i]
            );
        }
    }
    let report = engine.last_report();
    println!(
        "{label}: layers={} ops={} tasks={} config={}",
        report.layers,
        report.ops,
        engine.live_tasks(),
        config_visible(engine)
    );
    times
}

fn call(engine: &mut yu_engine::engine::Engine, label: &[u8]) {
    match engine.call_task_at_label("es.IDBtnTask", label) {
        Ok(true) => {}
        Ok(false) => println!("label {}: task missing (skipped)", String::from_utf8_lossy(label)),
        Err(error) => println!("label {}: {error}", String::from_utf8_lossy(label)),
    }
}

struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        eprintln!("[{}] {}", record.level(), record.args());
    }

    fn flush(&self) {}
}

static LOGGER: StderrLogger = StderrLogger;

fn main() {
    if std::env::var_os("EUPHORIA_PROBE_LOG").is_some() {
        let _ = log::set_logger(&LOGGER);
        log::set_max_level(log::LevelFilter::Warn);
    }
    let mut args = std::env::args().skip(1);
    let root = args.next().unwrap_or_else(|| "game".into());
    let warm: usize = args.next().map_or(1200, |v| v.parse().unwrap());
    let mode = args.next().unwrap_or_else(|| "config".into());

    let save = Path::new("target/switch-save-probe");
    let mut engine = create_engine(Path::new(&root), save).expect("engine");
    let warm_times = run(&mut engine, warm, "warm", 20);
    stats("warm", &warm_times);
    let _ = engine.write_png(Path::new("target/menu_probe_boot.png"));

    // 进菜单,再进目标页面。
    call(&mut engine, b"ES.GAMEMAIN.BTN.MENU.ON");
    let menu_times = run(&mut engine, 40, "menu", 0);
    stats("menu", &menu_times);

    let page = match mode.as_str() {
        "save" => b"ES.MENU.BTN.SAVE.ON".to_vec(),
        "load" => b"ES.MENU.BTN.LOAD.ON".to_vec(),
        _ => b"ES.MENU.BTN.CONFIG.ON".to_vec(),
    };
    let back = match mode.as_str() {
        "save" => b"ES.SAVE.BTN.BACK.ON".to_vec(),
        "load" => b"ES.LOAD.BTN.BACK.ON".to_vec(),
        _ => b"ES.CONFIG.BTN.BACK.ON".to_vec(),
    };
    for cycle in 0..3 {
        call(&mut engine, &page);
        let open = run(&mut engine, 60, &format!("open{cycle}"), 0);
        stats(&format!("open{cycle}"), &open);
        let _ = engine.write_png(Path::new("target/menu_probe_open.png"));
        call(&mut engine, &back);
        let closed = run(&mut engine, 60, &format!("closed{cycle}"), 0);
        stats(&format!("closed{cycle}"), &closed);
    }

    // 退出菜单回到游戏主画面。
    call(&mut engine, b"ES.MENU.BTN.BACK.ON");
    let back_times = run(&mut engine, 180, "main", 0);
    stats("main", &back_times);
    let _ = engine.write_png(Path::new("target/menu_probe_main.png"));

    let frame = engine.last_frame().expect("frame");
    let spl = frame
        .layers
        .iter()
        .filter(|l| l.id.display().contains("/SPL"))
        .count();
    println!(
        "layers={} spl={} active={} build_ms={:.2} tick_avg={:.2} render_avg={:.2}",
        frame.layers.len(),
        spl,
        frame.active_layers.as_ref().map_or(0, |v| v.len()),
        engine.frame_build_ms(),
        engine.tick_avg_ms(),
        engine.render_avg_ms()
    );

    let mut totals = engine.take_frame_diag_totals();
    totals.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    for (d, n) in totals.iter().take(10) {
        println!(
            "diag [{}] {} x{} {}",
            d.command,
            d.code,
            n,
            d.detail.chars().take(100).collect::<String>()
        );
    }
}
