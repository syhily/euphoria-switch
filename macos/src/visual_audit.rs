use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use yu_engine::LayerStatus;
use yu_engine::engine::Engine;
use yu_gfx::FrozenSurface;
use yu_gfx::TextureRef;
use yu_render::core::Surface;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::readback;

use crate::present::MetalPresenter;
use crate::window::MacWindow;

#[derive(Default)]
struct AuditStats {
    frames_checked: u64,
    screenshots_saved: usize,
    max_gray128_cluster: usize,
    max_black_cluster: usize,
    non_black_failures: u32,
    gray_cluster_failures: u32,
    black_cluster_failures: u32,
    alpha_flag_failures: u32,
    script_error_frames: u32,
    dialog_auto_answers: u32,
}

impl AuditStats {
    fn failed(&self) -> bool {
        self.non_black_failures > 0
            || self.gray_cluster_failures > 0
            || self.alpha_flag_failures > 0
            || self.script_error_frames > 0
    }
}

struct FrameAnalysis {
    non_black: usize,
    max_gray_cluster: usize,
    max_black_cluster: usize,
}

pub fn run_visual_audit(
    window: &mut MacWindow,
    ctx: &GpuContext,
    presenter: &mut MetalPresenter,
    engine: &mut Engine,
    out_dir: &Path,
) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("create audit dir {} failed: {e}", out_dir.display()))?;
    let mut stats = AuditStats::default();
    let mut report = String::from("# Visual audit report\n\n");

    tick_frames(window, ctx, presenter, engine, &mut stats, 540, "boot");
    report.push_str(&format!("- boot-title warmup complete, lifecycle={:?}\n", engine.lifecycle()));
    let mut checkpoints = Vec::new();
    capture_checkpoint(ctx, engine, out_dir, "01-title", &mut checkpoints, &mut stats)?;

    let tabs = [(240i64, 52i64), (392, 52), (548, 52), (724, 52)];
    let btn_task = find_btn_task(engine);
    if let Some(task) = &btn_task {
        let ok = call_label(engine, task, b"ES.TITLE.BTN.CONFIG.ON", 120, window, ctx, presenter, &mut stats);
        report.push_str(&format!("- title config open via {task}: {ok}\n"));
    }
    for (idx, &(x, y)) in tabs.iter().enumerate() {
        click(engine, x, y, 150, window, ctx, presenter, &mut stats);
        capture_checkpoint(ctx, engine, out_dir, &format!("02-config-tab{idx}"), &mut checkpoints, &mut stats)?;
    }
    click(engine, tabs[1].0, tabs[1].1, 120, window, ctx, presenter, &mut stats);
    for (i, &btn) in ["MOUSE_D", "MOUSE_D", "MOUSE_U", "MOUSE_U"].iter().enumerate() {
        pulse_button(engine, btn, 20, window, ctx, presenter, &mut stats);
        if i == 1 {
            capture_checkpoint(ctx, engine, out_dir, "03-config-text-wheel", &mut checkpoints, &mut stats)?;
        }
    }
    click(engine, 760, 340, 30, window, ctx, presenter, &mut stats);
    capture_checkpoint(ctx, engine, out_dir, "04-config-hover", &mut checkpoints, &mut stats)?;

    if let Some(task) = &btn_task {
        call_label(engine, task, b"ES.CONFIG.BTN.BACK.ON", 100, window, ctx, presenter, &mut stats);
    }
    capture_checkpoint(ctx, engine, out_dir, "05-title-returned", &mut checkpoints, &mut stats)?;

    for _ in 0..53 {
        click(engine, 820, 405, 7, window, ctx, presenter, &mut stats);
    }
    tick_frames(window, ctx, presenter, engine, &mut stats, 60, "prologue");
    capture_checkpoint(ctx, engine, out_dir, "06-prologue", &mut checkpoints, &mut stats)?;

    engine
        .debug_jump_task("es.ScenarioScript", 139, 100)
        .map_err(|e| format!("debug_jump_task s139: {e}"))?;
    let mut found_line = false;
    for f in 0..400u32 {
        if f % 6 == 0 {
            engine.set_cursor(820, 405);
            engine.set_input("MOUSE_L", true);
        } else if f % 6 == 1 {
            engine.set_input("MOUSE_L", false);
        }
        audit_one_frame(window, ctx, presenter, engine, &mut stats, "s139-advance")?;
        let (raw_text, _) = engine.debug_text_state().unwrap_or_default();
        let text = yu_format::Codec::Cp932.decode_lossy(&raw_text).0.into_iter().collect::<String>();
        if text.contains("梨香也不太明白") {
            found_line = true;
            break;
        }
    }
    engine.set_input("MOUSE_L", false);
    report.push_str(&format!("- s139 target line reached: {found_line}\n"));
    tick_frames(window, ctx, presenter, engine, &mut stats, 200, "line-typewriter");
    capture_checkpoint(ctx, engine, out_dir, "07-game-s139-rikarika", &mut checkpoints, &mut stats)?;

    engine.pulse_input("KEY_H");
    tick_frames(window, ctx, presenter, engine, &mut stats, 90, "shortcut-h");
    capture_checkpoint(ctx, engine, out_dir, "08-shortcut-list", &mut checkpoints, &mut stats)?;
    engine.pulse_input("KEY_H");
    tick_frames(window, ctx, presenter, engine, &mut stats, 60, "shortcut-close");

    if let Some(task) = &btn_task {
        call_label(engine, task, b"ES.GAMEMAIN.BTN.MENU.ON", 90, window, ctx, presenter, &mut stats);
    }
    capture_checkpoint(ctx, engine, out_dir, "09-menu", &mut checkpoints, &mut stats)?;

    if let Some(task) = &btn_task {
        call_label(engine, task, b"ES.MENU.BTN.CONFIG.ON", 120, window, ctx, presenter, &mut stats);
    }
    for (idx, &(x, y)) in tabs.iter().enumerate() {
        if idx > 0 {
            click(engine, x, y, 140, window, ctx, presenter, &mut stats);
        }
        capture_checkpoint(ctx, engine, out_dir, &format!("10-menu-config-tab{idx}"), &mut checkpoints, &mut stats)?;
    }

    if let Some(task) = &btn_task {
        call_label(engine, task, b"ES.CONFIG.BTN.BACK.ON", 90, window, ctx, presenter, &mut stats);
        call_label(engine, task, b"ES.MENU.BTN.SAVE.ON", 120, window, ctx, presenter, &mut stats);
    }
    capture_checkpoint(ctx, engine, out_dir, "11-save-page", &mut checkpoints, &mut stats)?;
    click(engine, 130, 190, 90, window, ctx, presenter, &mut stats);
    capture_checkpoint(ctx, engine, out_dir, "12-save-slot-selected", &mut checkpoints, &mut stats)?;
    answer_all_dialogs(engine, &mut stats);
    tick_frames(window, ctx, presenter, engine, &mut stats, 90, "save-after-dialog");

    if let Some(task) = &btn_task {
        call_label(engine, task, b"ES.SAVE.BTN.BACK.ON", 90, window, ctx, presenter, &mut stats);
        call_label(engine, task, b"ES.MENU.BTN.LOAD.ON", 120, window, ctx, presenter, &mut stats);
    }
    capture_checkpoint(ctx, engine, out_dir, "13-load-page", &mut checkpoints, &mut stats)?;
    if let Some(task) = &btn_task {
        call_label(engine, task, b"ES.LOAD.BTN.PAGENEXT.ON", 60, window, ctx, presenter, &mut stats);
        capture_checkpoint(ctx, engine, out_dir, "14-load-page2", &mut checkpoints, &mut stats)?;
        call_label(engine, task, b"ES.LOAD.BTN.PAGEPREV.ON", 60, window, ctx, presenter, &mut stats);
        call_label(engine, task, b"ES.LOAD.BTN.BACK.ON", 90, window, ctx, presenter, &mut stats);
        call_label(engine, task, b"ES.MENU.BTN.BACK.ON", 90, window, ctx, presenter, &mut stats);
    }

    engine.pulse_input("KEY_BS");
    tick_frames(window, ctx, presenter, engine, &mut stats, 120, "backlog");
    capture_checkpoint(ctx, engine, out_dir, "15-backlog", &mut checkpoints, &mut stats)?;
    if let Some(task) = &btn_task {
        call_label(engine, task, b"ES.LOG.BTN.BACK.ON", 90, window, ctx, presenter, &mut stats);
    }

    if let Some(task) = &btn_task {
        call_label(engine, task, b"ES.GAMEMAIN.BTN.CGMODE.ON", 120, window, ctx, presenter, &mut stats);
        capture_checkpoint(ctx, engine, out_dir, "16-cgmode", &mut checkpoints, &mut stats)?;
        for &(x, y) in &[(160i64, 190i64), (360, 190), (560, 190), (760, 190)] {
            engine.set_cursor(x, y);
            tick_frames(window, ctx, presenter, engine, &mut stats, 6, "cg-hover");
        }
        call_label(engine, task, b"ES.CGMODE.BTN.BACK.ON", 90, window, ctx, presenter, &mut stats);
        call_label(engine, task, b"ES.MENU.BTN.BACK.ON", 90, window, ctx, presenter, &mut stats);
    }

    tick_frames(window, ctx, presenter, engine, &mut stats, 120, "final-story");
    capture_checkpoint(ctx, engine, out_dir, "17-final-story", &mut checkpoints, &mut stats)?;

    report.push_str(&format!(
        "\n## Summary\n\n- total frames checked: {}\n- screenshots saved: {}\n- max (128,128,128) 4-connected cluster seen: {}\n- max (0,0,0) 4-connected cluster seen: {}\n- non-black failures: {}\n- gray cluster failures (>40,000 px): {}\n- frames with large (0,0,0) clusters (transitions included, informational): {}\n- alpha flag invariant failures: {}\n- script error frames: {}\n- auto-answered dialogs: {}\n",
        stats.frames_checked,
        stats.screenshots_saved,
        stats.max_gray128_cluster,
        stats.max_black_cluster,
        stats.non_black_failures,
        stats.gray_cluster_failures,
        stats.black_cluster_failures,
        stats.alpha_flag_failures,
        stats.script_error_frames,
        stats.dialog_auto_answers,
    ));
    report.push_str("\n## Checkpoints\n\n");
    for line in &checkpoints {
        report.push_str(line);
        report.push('\n');
    }
    fs::write(out_dir.join("report.md"), &report).map_err(|e| format!("write report failed: {e}"))?;
    fs::write(out_dir.join("report.json"), build_json(&stats, &checkpoints))
        .map_err(|e| format!("write json report failed: {e}"))?;

    println!(
        "visual-audit {}: frames={} shots={} max_gray_cluster={} max_black_cluster={} failures(gray={} black={} nonblack={} alpha={} script_err={}) dir={}",
        if stats.failed() { "FAILED" } else { "OK" },
        stats.frames_checked,
        stats.screenshots_saved,
        stats.max_gray128_cluster,
        stats.max_black_cluster,
        stats.gray_cluster_failures,
        stats.black_cluster_failures,
        stats.non_black_failures,
        stats.alpha_flag_failures,
        stats.script_error_frames,
        out_dir.display()
    );

    if stats.failed() {
        Err(format!(
            "visual audit detected {} frame-level rendering failures; see {}",
            stats.non_black_failures
                + stats.gray_cluster_failures
                + stats.black_cluster_failures
                + stats.alpha_flag_failures
                + stats.script_error_frames,
            out_dir.join("report.md").display()
        ))
    } else {
        Ok(())
    }
}

fn find_btn_task(engine: &Engine) -> Option<String> {
    engine
        .task_positions()
        .into_iter()
        .map(|(t, _, _)| t)
        .find(|t| t == "es.IDBtnTask")
        .or_else(|| {
            engine
                .task_positions()
                .into_iter()
                .map(|(t, _, _)| t)
                .find(|t| t == "es.IDSubTask")
        })
}

fn call_label(
    engine: &mut Engine,
    task: &str,
    label: &[u8],
    frames: u32,
    window: &mut MacWindow,
    ctx: &GpuContext,
    presenter: &mut MetalPresenter,
    stats: &mut AuditStats,
) -> bool {
    let ok = engine.call_task_at_label(task, label).unwrap_or(false);
    if !ok {
        println!(
            "visual-audit: label {} returned false",
            String::from_utf8_lossy(label)
        );
    }
    tick_frames(window, ctx, presenter, engine, stats, frames, &String::from_utf8_lossy(label));
    ok
}

#[allow(clippy::too_many_arguments)]
fn click(
    engine: &mut Engine,
    x: i64,
    y: i64,
    wait: u32,
    window: &mut MacWindow,
    ctx: &GpuContext,
    presenter: &mut MetalPresenter,
    stats: &mut AuditStats,
) {
    engine.set_cursor(x, y);
    tick_frames(window, ctx, presenter, engine, stats, 3, "click-hover");
    engine.set_input("MOUSE_L", true);
    tick_frames(window, ctx, presenter, engine, stats, 1, "click-down");
    engine.set_input("MOUSE_L", false);
    tick_frames(window, ctx, presenter, engine, stats, wait, "click-wait");
}

#[allow(clippy::too_many_arguments)]
fn pulse_button(
    engine: &mut Engine,
    name: &str,
    wait: u32,
    window: &mut MacWindow,
    ctx: &GpuContext,
    presenter: &mut MetalPresenter,
    stats: &mut AuditStats,
) {
    engine.pulse_input(name);
    tick_frames(window, ctx, presenter, engine, stats, wait, "pulse");
}

#[allow(clippy::too_many_arguments)]
fn tick_frames(
    window: &mut MacWindow,
    ctx: &GpuContext,
    presenter: &mut MetalPresenter,
    engine: &mut Engine,
    stats: &mut AuditStats,
    n: u32,
    tag: &str,
) {
    for _ in 0..n {
        let _ = audit_one_frame(window, ctx, presenter, engine, stats, tag);
    }
}

fn audit_one_frame(
    window: &mut MacWindow,
    ctx: &GpuContext,
    presenter: &mut MetalPresenter,
    engine: &mut Engine,
    stats: &mut AuditStats,
    tag: &str,
) -> Result<(), String> {
    if !engine.pending_dialogs().is_empty() {
        answer_all_dialogs(engine, stats);
    }
    window.pump_once();
    engine.tick().map_err(|e| format!("audit tick ({tag}) failed: {e}"))?;
    answer_all_dialogs(engine, stats);

    let (bw, bh) = window.backing_size();
    presenter.resize(&ctx.device, bw, bh);
    if !window.is_minimized() {
        presenter
            .present(ctx, engine)
            .map_err(|e| format!("audit present ({tag}) failed: {e}"))?;
    }

    stats.frames_checked += 1;
    if !engine.script_errors().is_empty() {
        stats.script_error_frames += 1;
        if stats.script_error_frames <= 5 {
            eprintln!("visual-audit script errors at {tag}: {:?}", engine.script_errors());
        }
    }

    let Some((_, w, h, tex)) = engine.wgpu_renderer().and_then(|r| r.screen_target()) else {
        return Ok(());
    };
    let rgba = readback::dump_texture(ctx, tex, w, h).map_err(|e| format!("readback ({tag}): {e}"))?;
    let analysis = analyze_pixels(w, h, &rgba);
    stats.max_gray128_cluster = stats.max_gray128_cluster.max(analysis.max_gray_cluster);
    stats.max_black_cluster = stats.max_black_cluster.max(analysis.max_black_cluster);

    if stats.frames_checked > 120 && analysis.non_black == 0 {
        stats.non_black_failures += 1;
    }
    if analysis.max_gray_cluster > 40_000 {
        stats.gray_cluster_failures += 1;
        if stats.gray_cluster_failures <= 5 {
            eprintln!("visual-audit large (128,128,128) cluster={} at {tag} frame={}", analysis.max_gray_cluster, stats.frames_checked);
        }
    }
    if analysis.max_black_cluster > 30_000 {
        stats.black_cluster_failures += 1;
    }

    let mut snapshot_alpha_bugs = Vec::new();
    if let Some(gfx) = engine.gfx_state()
        && let Some(frame) = engine.last_frame.as_ref()
    {
        for l in &frame.layers {
            if !l.visible || l.alpha == 0 || l.status != LayerStatus::Executable || l.alpha_aware {
                continue;
            }
            if let TextureRef::Snapshot(id) = &l.texture
                && let Some(FrozenSurface::Asset(asset)) = gfx.frozen_surface(*id)
            {
                let tex = asset.pixels();
                let mut transparent = 0usize;
                for px in tex.rgba.chunks_exact(4) {
                    if px[3] < 250 {
                        transparent += 1;
                    }
                }
                if transparent > 64 && transparent * 4 > tex.rgba.len() / 4 {
                    snapshot_alpha_bugs.push(format!("{}({transparent}px)", l.id.display()));
                }
            }
        }
    }
    if !snapshot_alpha_bugs.is_empty() {
        stats.alpha_flag_failures += 1;
        if stats.alpha_flag_failures <= 10 {
            eprintln!(
                "visual-audit alpha_aware=false on transparent Snapshot layer(s) {:?} at {tag} frame={}",
                snapshot_alpha_bugs,
                stats.frames_checked
            );
        }
    }
    Ok(())
}

fn answer_all_dialogs(engine: &mut Engine, stats: &mut AuditStats) {
    while let Some(req) = engine.pending_dialogs().first().cloned() {
        let text = if req.requires_text() { Some(b"player" as &[u8]) } else { None };
        if engine.answer_dialog(req.id, 1, text).is_err() {
            break;
        }
        stats.dialog_auto_answers += 1;
    }
}

fn capture_checkpoint(
    ctx: &GpuContext,
    engine: &Engine,
    out_dir: &Path,
    name: &str,
    lines: &mut Vec<String>,
    stats: &mut AuditStats,
) -> Result<(), String> {
    let (_, w, h, tex) = engine
        .wgpu_renderer()
        .and_then(|r| r.screen_target())
        .ok_or_else(|| "engine has no GPU screen target during audit".to_string())?;
    let rgba = readback::dump_texture(ctx, tex, w, h).map_err(|e| format!("checkpoint readback {name}: {e}"))?;
    let analysis = analyze_pixels(w, h, &rgba);

    let mut opaque = rgba.clone();
    for px in opaque.chunks_exact_mut(4) {
        px[3] = 255;
    }
    let file_name = format!("{name}.png");
    let path = out_dir.join(&file_name);
    yu_render::core::png::write_png(&path, &Surface { width: w, height: h, rgba: opaque })
        .map_err(|e| format!("write checkpoint {name}: {e}"))?;
    stats.screenshots_saved += 1;

    let vis_layers = engine
        .last_frame
        .as_ref()
        .map(|f| f.layers.iter().filter(|l| l.visible && l.status == LayerStatus::Executable).count())
        .unwrap_or(0);
    let line = format!(
        "| {name} | {}x{} | {vis_layers} | {} | {} | {} | {} |",
        w, h, analysis.non_black, analysis.max_gray_cluster, analysis.max_black_cluster, file_name
    );
    println!("visual-audit checkpoint {line}");
    lines.push(line);
    Ok(())
}

fn analyze_pixels(w: u32, h: u32, rgba: &[u8]) -> FrameAnalysis {
    let w = w as usize;
    let h = h as usize;
    let n = w * h;
    let mut non_black = 0usize;
    let mut gray = vec![false; n];
    let mut black = vec![false; n];
    for i in 0..n {
        let r = rgba[i * 4];
        let g = rgba[i * 4 + 1];
        let b = rgba[i * 4 + 2];
        if r > 8 || g > 8 || b > 8 {
            non_black += 1;
        }
        gray[i] = r == 128 && g == 128 && b == 128;
        black[i] = r == 0 && g == 0 && b == 0;
    }
    FrameAnalysis {
        non_black,
        max_gray_cluster: largest_component(&gray, w, h, 64),
        max_black_cluster: largest_component(&black, w, h, 64),
    }
}

fn largest_component(mask: &[bool], w: usize, h: usize, min_probe: usize) -> usize {
    let mut visited = vec![false; mask.len()];
    let mut queue = Vec::new();
    let mut best = 0usize;
    for y in (0..h).step_by(1) {
        for x in (0..w).step_by(1) {
            let start = y * w + x;
            if !mask[start] || visited[start] {
                continue;
            }
            visited[start] = true;
            queue.clear();
            queue.push(start);
            let mut count = 0usize;
            let mut head = 0usize;
            while head < queue.len() {
                let cur = queue[head];
                head += 1;
                count += 1;
                let cx = cur % w;
                let cy = cur / w;
                if cx > 0 {
                    let nb = cur - 1;
                    if mask[nb] && !visited[nb] {
                        visited[nb] = true;
                        queue.push(nb);
                    }
                }
                if cx + 1 < w {
                    let nb = cur + 1;
                    if mask[nb] && !visited[nb] {
                        visited[nb] = true;
                        queue.push(nb);
                    }
                }
                if cy > 0 {
                    let nb = cur - w;
                    if mask[nb] && !visited[nb] {
                        visited[nb] = true;
                        queue.push(nb);
                    }
                }
                if cy + 1 < h {
                    let nb = cur + w;
                    if mask[nb] && !visited[nb] {
                        visited[nb] = true;
                        queue.push(nb);
                    }
                }
            }
            if count >= min_probe {
                best = best.max(count);
            }
        }
    }
    best
}

fn build_json(stats: &AuditStats, checkpoints: &[String]) -> String {
    let mut s = String::new();
    let _ = write!(
        s,
        "{{\"ok\":{},\"frames_checked\":{},\"screenshots_saved\":{},\"max_gray128_cluster\":{},\"max_black_cluster\":{},\"non_black_failures\":{},\"gray_cluster_failures\":{},\"black_cluster_failures\":{},\"alpha_flag_failures\":{},\"script_error_frames\":{},\"dialog_auto_answers\":{},\"checkpoints\":[",
        !stats.failed(),
        stats.frames_checked,
        stats.screenshots_saved,
        stats.max_gray128_cluster,
        stats.max_black_cluster,
        stats.non_black_failures,
        stats.gray_cluster_failures,
        stats.black_cluster_failures,
        stats.alpha_flag_failures,
        stats.script_error_frames,
        stats.dialog_auto_answers,
    );
    let mut first = true;
    for line in checkpoints {
        let cols: Vec<&str> = line.trim_matches('|').split('|').map(|c| c.trim()).collect();
        if cols.len() >= 7 {
            if !first {
                s.push(',');
            }
            first = false;
            let _ = write!(
                s,
                "{{\"name\":\"{}\",\"size\":\"{}\",\"visible_layers\":{},\"non_black\":{},\"max_gray_cluster\":{},\"max_black_cluster\":{},\"file\":\"{}\"}}",
                cols[0], cols[1], cols[2], cols[3], cols[4], cols[5], cols[6]
            );
        }
    }
    s.push_str("]}\n");
    s
}
