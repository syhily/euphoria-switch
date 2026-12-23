#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use yu_engine::engine::{Backend, Engine, EngineOptions, FontChoice};
use yu_engine::project::Project;
use yu_gfx::{BlendMode, Layer, TextureRef};
use yu_render::core::{RenderTuning, TextureStore};
use yu_render::soft::render::SoftRenderer;
use yu_render::wgpu::{DeviceOptions, GpuBackend, GpuContext, WgpuRenderer};

#[test]
fn audit_modes() {
    let out = PathBuf::from("target/mode-audit-v2");
    std::fs::create_dir_all(&out).unwrap();
    let ctx = GpuContext::new(&DeviceOptions::default()).expect("gpu");
    let fonts: Vec<Arc<Vec<u8>>> = ["OPPOSans.ttf", "MiSans.ttf", "OPPOSerif.ttf"]
        .iter()
        .map(|n| Arc::new(std::fs::read(format!("localization/fonts/{n}")).unwrap()))
        .collect();

    let root = Path::new("game");
    let project = Project::discover(root, None).unwrap();
    let tuning = RenderTuning {
        prefetch: true, prefetch_mb: 64, asset_cache_mb: 128, snapshot_defer: true,
        text_gpu: false, exact_compute: false, ..Default::default()
    };
    let save = out.join("save");
    let _ = std::fs::remove_dir_all(&save);
    let options = EngineOptions {
        backend: Backend::Wgpu,
        gpu_backend: GpuBackend::Gl,
        gpu_context: Some(ctx.clone()),
        font_bytes: fonts,
        font: FontChoice::HostFont(0),
        warm_text: true,
        save_root: Some(save.clone()),
        path_overrides: yu_engine::host_paths::HostPathOverrides {
            system_path: Some(root.to_path_buf()),
            appdata_path: Some(save),
            personal_path: Some(root.to_path_buf()),
            ..Default::default()
        },
        tuning,
        local_time: yu_engine::host_clock::local_now(),
        ..Default::default()
    };
    let mut e = Engine::new(project, options).unwrap();

    let mut blend_census: BTreeMap<String, usize> = BTreeMap::new();
    let mut examples: BTreeMap<String, Layer> = BTreeMap::new();

    let scan = |e: &Engine, blend_census: &mut BTreeMap<String, usize>, examples: &mut BTreeMap<String, Layer>| {
        if let Some(f) = e.last_frame() {
            for l in &f.layers {
                *blend_census.entry(format!("{:?}", l.blend)).or_default() += 1;
                if l.blend != BlendMode::Normal || l.alpha_aware {
                    let k = format!("{:?}_aa{}_a{}", l.blend, u8::from(l.alpha_aware), l.alpha / 32);
                    examples.entry(k).or_insert_with(|| (**l).clone());
                }
            }
        }
    };
    let steps = |e: &mut Engine, n: u32, bc: &mut BTreeMap<String, usize>, ex: &mut BTreeMap<String, Layer>| {
        for _ in 0..n {
            let _ = e.tick();
            for req in e.pending_dialogs().to_vec() {
                let text = if req.requires_text() { Some(b"player" as &[u8]) } else { None };
                let btn = req.default_button.clamp(1, req.buttons.count());
                let _ = e.answer_dialog(req.id, btn, text);
            }
            scan(e, bc, ex);
        }
    };
    let click = |e: &mut Engine, x: i64, y: i64, w: u32, bc: &mut BTreeMap<String, usize>, ex: &mut BTreeMap<String, Layer>| {
        e.set_cursor(x, y);
        steps(e, 2, bc, ex);
        e.set_input("MOUSE_L", true); steps(e, 1, bc, ex);
        e.set_input("MOUSE_L", false); steps(e, w, bc, ex);
    };
    let call = |e: &mut Engine, task: &str, lbl: &[u8], w: u32, bc: &mut BTreeMap<String, usize>, ex: &mut BTreeMap<String, Layer>| {
        let _ = e.call_task_at_label(task, lbl);
        steps(e, w, bc, ex);
    };

    steps(&mut e, 540, &mut blend_census, &mut examples);
    for _ in 0..30 {
        if e.last_frame().is_some_and(|f| f.layers.iter().any(|l| l.visible && l.id.display().contains("ES.TITLE."))) { break; }
        click(&mut e, 820, 405, 15, &mut blend_census, &mut examples);
    }
    steps(&mut e, 120, &mut blend_census, &mut examples);

    call(&mut e, "es.IDSubTask", b"ES.TITLE.BTN.CONFIG.ON", 120, &mut blend_census, &mut examples);
    for (x, y) in [(240i64,45i64),(392,45),(548,45),(724,45)] {
        click(&mut e, x, y, 90, &mut blend_census, &mut examples);
    }
    click(&mut e, 392, 45, 60, &mut blend_census, &mut examples);
    click(&mut e, 588, 588, 60, &mut blend_census, &mut examples);
    for i in 0..8 {
        e.set_cursor(588, 570 + i * 36);
        steps(&mut e, 15, &mut blend_census, &mut examples);
    }
    click(&mut e, 588, 588, 30, &mut blend_census, &mut examples);
    call(&mut e, "es.IDBtnTask", b"ES.CONFIG.BTN.BACK.ON", 90, &mut blend_census, &mut examples);

    // Enter story and advance a long stretch with scene transitions and sprite CGs
    e.set_cursor(820, 405);
    for _ in 0..60 {
        if e.last_frame().is_some_and(|f| f.layers.iter().any(|l| l.visible && l.id.display().contains("ES.GAMEMAIN."))) { break; }
        steps(&mut e, 2, &mut blend_census, &mut examples);
        e.set_input("MOUSE_L", true); steps(&mut e, 1, &mut blend_census, &mut examples);
        e.set_input("MOUSE_L", false); steps(&mut e, 7, &mut blend_census, &mut examples);
    }
    for i in 0..350u32 {
        click(&mut e, 820, 405, 10, &mut blend_census, &mut examples);
        if i % 20 == 19 {
            click(&mut e, 512, 280 + (i % 4) as i64 * 40, 20, &mut blend_census, &mut examples);
        }
    }

    // System menu, save/load, config, cgmode
    call(&mut e, "es.IDBtnTask", b"ES.GAMEMAIN.BTN.MENU.ON", 90, &mut blend_census, &mut examples);
    for lbl in [
        b"ES.MENU.BTN.SAVE.ON".as_slice(), b"ES.SAVE.BTN.BACK.ON",
        b"ES.MENU.BTN.LOAD.ON", b"ES.LOAD.BTN.BACK.ON",
        b"ES.MENU.BTN.CONFIG.ON",
    ] {
        call(&mut e, "es.IDBtnTask", lbl, 90, &mut blend_census, &mut examples);
        for (x, y) in [(240i64,45i64),(392,45),(548,45),(724,45)] {
            click(&mut e, x, y, 60, &mut blend_census, &mut examples);
        }
        call(&mut e, "es.IDBtnTask", b"ES.CONFIG.BTN.BACK.ON", 60, &mut blend_census, &mut examples);
    }
    call(&mut e, "es.IDBtnTask", b"ES.MENU.BTN.CGMODE.ON", 120, &mut blend_census, &mut examples);
    if !e.last_frame().is_some_and(|f| f.layers.iter().any(|l| l.visible && l.id.display().contains("ES.CGMODE."))) {
        call(&mut e, "es.IDBtnTask", b"ES.GAMEMAIN.BTN.CGMODE.ON", 120, &mut blend_census, &mut examples);
    }
    for y in [120i64, 170, 220, 320, 450, 600, 690, 730] {
        for x in [120i64, 300, 500, 700, 880] {
            e.set_cursor(x, y);
            steps(&mut e, 10, &mut blend_census, &mut examples);
            click(&mut e, x, y, 20, &mut blend_census, &mut examples);
        }
    }
    e.set_input("MOUSE_R", true); steps(&mut e, 2, &mut blend_census, &mut examples);
    e.set_input("MOUSE_R", false); steps(&mut e, 60, &mut blend_census, &mut examples);
    call(&mut e, "es.IDBtnTask", b"ES.CGMODE.BTN.BACK.ON", 90, &mut blend_census, &mut examples);
    call(&mut e, "es.IDBtnTask", b"ES.MENU.BTN.BACK.ON", 90, &mut blend_census, &mut examples);

    for key in ["KEY_BS", "KEY_H"] {
        e.pulse_input(key); steps(&mut e, 60, &mut blend_census, &mut examples);
        e.pulse_input(key); steps(&mut e, 60, &mut blend_census, &mut examples);
    }

    // Direct effect / snow / rain label invocations
    for lbl in [
        b"es.SNOWMODE.CGLOAD".as_slice(), b"es.RAINMODE", b"es.EF.TASK",
        b"es.EF.COM.CG", b"es.EF.COM.CLBL", b"es.EF.CC.COM.CLBL",
    ] {
        call(&mut e, "es.IDSubTask", lbl, 120, &mut blend_census, &mut examples);
    }

    yu_gfx::state::dump_mode_probe(&out.join("mode_probe.tsv"));
    println!("=== BLEND CENSUS ===");
    for (k, v) in &blend_census {
        println!("  {k}: {v}");
    }

    let project = Project::discover(root, None).unwrap();
    println!("=== REAL-LAYER ISOLATED PIXEL COMPARISON ===");
    let mut total_compared = 0usize;
    for (k, layer) in &examples {
        if layer.blend == BlendMode::Normal { continue; }
        let (w, h) = (1024u32, 768u32);
        for bg_kind in [0u8, 1] {
            let mut l = layer.clone();
            l.visible = true;
            let mut frame = yu_gfx::CompositorFrame::new(1, yu_gfx::Viewport::new(w, h));
            let clear = if bg_kind == 0 { yu_gfx::Clear::explicit([80, 90, 110, 255]) } else { yu_gfx::Clear::explicit([20, 20, 20, 255]) };
            frame.filter.min = yu_gfx::FilterMode::Linear;
            frame.filter.mag = yu_gfx::FilterMode::Linear;
            let lrc = std::rc::Rc::new(l);
            frame.passes.push(yu_gfx::Pass {
                target: yu_gfx::PassTarget::Screen,
                ops: vec![yu_gfx::Op::Layer(lrc.clone())],
                clear: Some(clear),
            });
            frame.layers = vec![lrc];

            let mk_store = || TextureStore::new_with_tuning(
                project.open_source().unwrap(),
                yu_gfx::probe_order_from_codes(&[0; 8]),
                RenderTuning::default(),
            );
            let soft = SoftRenderer::new(mk_store()).render_frame(&frame);
            let tq = RenderTuning { exact_compute: false, text_gpu: false, pipeline_prewarm: false, ..Default::default() };
            let te = RenderTuning { exact_compute: true, text_gpu: false, pipeline_prewarm: false, ..Default::default() };
            let mut rq = WgpuRenderer::new_with_context_and_tuning(mk_store(), ctx.clone(), tq).unwrap();
            let mut re = WgpuRenderer::new_with_context_and_tuning(mk_store(), ctx.clone(), te).unwrap();
            let qout = rq.render_frame(&frame).unwrap();
            let eout = re.render_frame(&frame).unwrap();
            let mut q_gt8 = 0usize; let mut q_gt32 = 0usize; let mut q_max = 0u32; let mut q_sum = 0u64;
            let mut e_gt8 = 0usize; let mut e_max = 0u32;
            let n = (w * h) as usize;
            for i in 0..n {
                let ps = &soft.surface.rgba[i*4..i*4+4];
                let pq = &qout.surface.rgba[i*4..i*4+4];
                let pe = &eout.surface.rgba[i*4..i*4+4];
                let mut mq = 0u32; let mut me = 0u32;
                for c in 0..3 {
                    let dq = (i32::from(ps[c]) - i32::from(pq[c])).unsigned_abs();
                    let de = (i32::from(ps[c]) - i32::from(pe[c])).unsigned_abs();
                    mq = mq.max(dq); me = me.max(de);
                    q_sum += u64::from(dq);
                }
                if mq > 8 { q_gt8 += 1; }
                if mq > 32 { q_gt32 += 1; }
                q_max = q_max.max(mq);
                if me > 8 { e_gt8 += 1; }
                e_max = e_max.max(me);
            }
            total_compared += 1;
            println!(
                "  [{k} bg={bg_kind}] pos=({:.0},{:.0}) size={:?} alpha={} aa={} tex={:?}: quad_vs_cpu(gt8={q_gt8} gt32={q_gt32} max={q_max} mean={:.2}) | exact_vs_cpu(gt8={e_gt8} max={e_max})",
                layer.transform.x, layer.transform.y, layer.image_size(), layer.alpha, layer.alpha_aware,
                std::mem::discriminant(&layer.texture), q_sum as f64 / (n * 3) as f64
            );
            if q_gt32 > 5000 {
                yu_render::core::png::write_png(&out.join(format!("{k}_bg{bg_kind}_soft.png")), &soft.surface).ok();
                yu_render::core::png::write_png(&out.join(format!("{k}_bg{bg_kind}_quad.png")), &qout.surface).ok();
                yu_render::core::png::write_png(&out.join(format!("{k}_bg{bg_kind}_exact.png")), &eout.surface).ok();
            }
        }
    }
    println!("total isolated comparisons: {total_compared}");
}
