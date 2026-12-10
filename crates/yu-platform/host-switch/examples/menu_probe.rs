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
        if i % 60 == 0 || i + 1 == frames {
            let report = engine.last_report();
            println!(
                "  {label} frame {i}: layers={} ops={} ms={:.1}",
                report.layers, report.ops, times[i]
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

fn print_vars(engine: &yu_engine::engine::Engine, tag: &str) {
    let mut out = String::new();
    for (name, id) in [
        ("@0x0030", 0x0030u16),
        ("@0x0b11", 0x0b11),
        ("@0x0e04", 0x0e04),
        ("@0x0e05", 0x0e05),
        ("@0x0e06", 0x0e06),
        ("@0x0e07", 0x0e07),
        ("@0x0430", 0x0430),
    ] {
        out.push_str(&format!(" {name}={:?}", engine.debug_var_int(id)));
    }
    println!("{tag} vars:{out}");
}

fn main() {
    let mut args = std::env::args().skip(1);
    let root = args.next().unwrap_or_else(|| "game".into());
    let warm: usize = args.next().map_or(1200, |v| v.parse().unwrap());

    let save = Path::new("target/switch-save-probe");
    let mut engine = create_engine(Path::new(&root), save).expect("engine");
    let boot_times = run(&mut engine, warm, "warm", 20);
    stats("warm", &boot_times);
    let _ = engine.write_png(Path::new("target/menu_probe_boot.png"));
    print_vars(&engine, "warm");

    for (task, label) in [
        ("es.IDBtnTask", b"ES.GAMEMAIN.BTN.MENU.ON".to_vec()),
        ("es.IDBtnTask", b"ES.MENU.BTN.CONFIG.ON".to_vec()),
    ] {
        let called = engine.call_task_at_label(task, &label).expect("call");
        println!(
            "open {} on {task} -> {called}",
            String::from_utf8_lossy(&label)
        );
        let times = run(&mut engine, 40, "open", 0);
        stats("open", &times);
    }
    let _ = engine.write_png(Path::new("target/menu_probe_open.png"));
    print_vars(&engine, "open");

    let called = engine
        .call_task_at_label("es.IDBtnTask", b"ES.CONFIG.BTN.BACK.ON")
        .expect("call");
    println!("close label -> {called}");
    print_vars(&engine, "pre-close");
    let _ = engine.take_diags();
    let _ = engine.take_frame_diag_totals();
    let close_times = run(&mut engine, 1, "closed", 0);
    {
        let mut totals = engine.take_frame_diag_totals();
        totals.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        println!("close-frame diag kinds={}", totals.len());
        for (d, n) in totals.iter().take(25) {
            println!(
                "diag [{}] {} x{} at={:?} detail={:?}",
                d.command,
                d.code,
                n,
                d.at.iter().take(3).collect::<Vec<_>>(),
                d.detail.chars().take(90).collect::<String>()
            );
        }
        let spl: usize = totals
            .iter()
            .filter(|(d, _)| d.detail.contains("SPL") || d.at.iter().any(|a| a.pc.to_string().contains("SPL")))
            .map(|(_, n)| *n as usize)
            .sum();
        println!("diags mentioning SPL: {spl}");
        let mut by_site: std::collections::BTreeMap<String, usize> = Default::default();
        for (d, n) in totals.iter() {
            if d.command != "CG" {
                continue;
            }
            if !d.detail.contains("SPL") {
                continue;
            }
            let site = d
                .at
                .first()
                .map(|a| format!("{}@{}", a.script, a.pc))
                .unwrap_or_else(|| "?".into());
            *by_site.entry(site).or_insert(0) += *n as usize;
        }
        let mut sites: Vec<_> = by_site.into_iter().collect();
        sites.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        for (site, n) in sites.iter().take(12) {
            println!("cg spl site {site} x{n}");
        }
        for (name, space) in [("$0x0b83", 0x0b83u16), ("$0x0d7d", 0x0d7d), ("$0x0b85", 0x0b85), ("$0x0b84", 0x0b84)] {
            println!(
                "var {name} = {:?}",
                engine.debug_var_value(space).map(|v| format!("{v:?}").chars().take(60).collect::<String>())
            );
        }
        let cg: Vec<_> = totals
            .iter()
            .filter(|(d, _)| d.command == "CG" || d.code.contains("cg"))
            .take(10)
            .collect();
        for (d, n) in cg {
            println!(
                "cg diag {} x{} at={:?} detail={:?}",
                d.code,
                n,
                d.at.iter().take(5).collect::<Vec<_>>(),
                d.detail.chars().take(150).collect::<String>()
            );
        }
    }
    let close_times = run(&mut engine, 300, "closed", 0);
    stats("closed", &close_times);
    print_vars(&engine, "post-close");
    let _ = engine.write_png(Path::new("target/menu_probe_closed.png"));

    let frame = engine.last_frame().expect("frame");
    let mut spl = 0usize;
    let mut config_layers = 0usize;
    let mut nums: Vec<u32> = Vec::new();
    let mut with_size = 0usize;
    let mut with_tex = 0usize;
    let mut alpha_hist: std::collections::BTreeMap<i16, usize> = Default::default();
    for layer in &frame.layers {
        let id = layer.id.display();
        if id.contains("ES.CONFIG.") {
            config_layers += 1;
        }
        if let Some(rest) = id.rsplit("SPL").next() {
            if id.contains("/SPL") && rest.chars().all(|c| c.is_ascii_digit()) {
                spl += 1;
                nums.push(rest.parse().unwrap_or(0));
                if layer.image_size().is_some() {
                    with_size += 1;
                }
                if !format!("{:?}", layer.texture).starts_with("None") {
                    with_tex += 1;
                }
                *alpha_hist.entry(layer.alpha).or_insert(0) += 1;
            }
        }
    }
    nums.sort_unstable();
    println!(
        "spl numeric min={:?} max={:?} distinct={} size_some={} tex_some={} alpha_hist={:?}",
        nums.first(),
        nums.last(),
        nums.windows(2).filter(|w| w[0] != w[1]).count() + 1,
        with_size,
        with_tex,
        alpha_hist.iter().take(8).collect::<Vec<_>>()
    );
    println!("spl nums head={:?} tail={:?}", &nums.iter().take(10).collect::<Vec<_>>(), &nums.iter().rev().take(10).collect::<Vec<_>>());
    println!(
        "timing build_ms={:.2} tick_avg={:.2} render_avg={:.2}",
        engine.frame_build_ms(),
        engine.tick_avg_ms(),
        engine.render_avg_ms()
    );
    if let Some(sum) = engine.frame_op_summary(10) {
        println!(
            "ops: screen={} offscreen={} texture={} layer={} group={} transition={} mask={} copy={} image={} img_log={} copy_log={}",
            sum.screen_passes,
            sum.offscreen_passes,
            sum.texture_passes,
            sum.layer_ops,
            sum.group_ops,
            sum.transition_ops,
            sum.mask_ops,
            sum.copy_ops,
            sum.image_ops,
            sum.image_log_len,
            sum.copy_log_len
        );
        println!("image_actions={:?}", sum.image_actions.iter().take(10).collect::<Vec<_>>());
        println!("screen_layers={:?}", sum.screen_layers.iter().take(10).collect::<Vec<_>>());
        println!("screen_layer_count={}", sum.screen_layers.len());
        println!("top_targets={:?}", sum.top_targets.iter().take(10).collect::<Vec<_>>());
        for l in sum.sprite_layers.iter().take(12) {
            println!("spl {l}");
        }
    }
    println!(
        "layers={} spl={} config_layers={} active={}",
        frame.layers.len(),
        spl,
        config_layers,
        frame.active_layers.as_ref().map_or(0, |v| v.len())
    );
}
