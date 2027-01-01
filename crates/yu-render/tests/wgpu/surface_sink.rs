#![cfg(feature = "backend-wgpu")]

use std::rc::Rc;

use yu_gfx::SurfaceCommandKind as CommandKind;
use yu_gfx::frame::Viewport;
use yu_gfx::path::normalize;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::surface::ResidentAssets;
use yu_gfx::surface::Texture;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_render::core::TextureStore;
use yu_vfs::MemSource;

use crate::support::try_test_renderer;
use crate::support::try_test_renderer_with;

const SET: i64 = 0xff00_00ff;

pub(crate) fn table() -> ParamTable {
    let command = |name: &str, args: &[&str]| yu_format::script::yscm::Command {
        name: name.into(),
        argc: args.len() as u8,
        args: args
            .iter()
            .map(|n| yu_format::script::yscm::Arg {
                name: (*n).into(),
                flag: u8::from(matches!(*n, "ID" | "FILE")),
                kind: 0,
            })
            .collect(),
    };
    ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![
                command("CG", &["ID", "FILE", "Z", "SX", "SY", "E", "X", "Y", "FBX", "FBY"]),
                command("CGEND", &["ID"]),
                command("CGINFO", &["ID", "ONMOUSE", "COLOR"]),
                command(
                    "CGACT",
                    &[
                        "ID",
                        "ID2",
                        "SET",
                        "SET2",
                        "X",
                        "Y",
                        "ID3",
                        "ID4",
                        "TRANSITION",
                        "TRANSITION2",
                        "X2",
                        "Y2",
                        "SX",
                        "SY",
                        "RECTPAINT2",
                        "RECTPAINT3",
                        "COPY2",
                        "SIZE",
                        "SIZE2",
                        "MERGE",
                        "MERGE2",
                        "SET2",
                        "SEPIA",
                        "MONO",
                        "SAIDO",
                        "AKARUSA",
                        "MOSAIC",
                        "HORIZONTAL",
                        "VERTICAL",
                        "REVERSE",
                        "RASTER",
                        "RASTER2",
                        "RASTER3",
                        "BLUR",
                        "BLUR2",
                        "BLUR3",
                        "RESIZE",
                        "ROTATION",
                        "TEXT",
                        "SETSTR",
                        "SIZE4",
                    ],
                ),
            ],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    )
}

fn pattern() -> Vec<u8> {
    (0..16)
        .flat_map(|i| [(i * 15) as u8, (255 - i * 15) as u8, (i * 7) as u8, 255])
        .collect()
}

fn scene() -> (Rc<std::cell::RefCell<GfxState>>, ResidentAssets, Vec<Rc<Texture>>) {
    let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(4, 4)));
    let assets = ResidentAssets::default();
    let texture = Rc::new(Texture {
        width: 4,
        height: 4,
        rgba: pattern(),
    });
    let upper = Rc::new(Texture {
        width: 4,
        height: 4,
        rgba: (0..16).flat_map(|i| [255 - i * 7, i * 11, 255 - i * 13, 255]).collect(),
    });
    assets.publish(Rc::from(&b"t.png"[..]), &texture);
    assets.publish(Rc::from(&b"u.png"[..]), &upper);
    state.set_resident_assets(assets.clone());
    let arg = |cmd: &str, name: &str, v: Value| {
        ArgValue::new(
            table()
                .params(cmd)
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    state.on_event(&VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CG".into(),
        args: vec![
            arg("CG", "ID", Value::Str(b"T".to_vec())),
            arg("CG", "FILE", Value::Str(b"t.png".to_vec())),
            arg("CG", "Z", Value::Int(1)),
        ],
        script: None,
        pc: None,
    });
    for (name, file) in [("U", "u.png"), ("V", "u.png")] {
        state.on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CG".into(),
            args: vec![
                arg("CG", "ID", Value::Str(name.as_bytes().to_vec())),
                arg("CG", "FILE", Value::Str(file.as_bytes().to_vec())),
                arg("CG", "Z", Value::Int(2)),
            ],
            script: None,
            pc: None,
        });
    }
    (Rc::new(std::cell::RefCell::new(state)), assets, vec![texture, upper])
}

fn paint(state: &Rc<std::cell::RefCell<GfxState>>) {
    let arg = |name: &str, v: Value| {
        ArgValue::new(
            table()
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    state.borrow_mut().on_event(&VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args: vec![
            arg("ID", Value::Str(b"T".to_vec())),
            arg("RECTPAINT3", Value::Int(1)),
            arg("SET", Value::Int(SET)),
            arg("X", Value::Int(1)),
            arg("Y", Value::Int(1)),
            arg("X2", Value::Int(2)),
            arg("Y2", Value::Int(2)),
        ],
        script: None,
        pc: None,
    });
}

#[test]
fn gpu_sink_paint_matches_the_cpu_kernel_and_present_adopts_the_texture() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let (cpu_state, cpu_assets, cpu_keep) = scene();
    let (gpu_state, gpu_assets, gpu_keep) = scene();
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &gpu_state),
        "the wgpu renderer installs its command sink"
    );
    paint(&cpu_state);
    paint(&gpu_state);
    let cpu_version = cpu_state.borrow().surface_version(&normalize(b"T", None, false).path);
    let gpu_version = gpu_state.borrow().surface_version(&normalize(b"T", None, false).path);
    assert_eq!(cpu_version.map(|v| v.kind), Some(CommandKind::Filter));
    assert_eq!(gpu_version.map(|v| v.kind), Some(CommandKind::Filter));
    assert_eq!(renderer.surface_sink_stats().map(|s| s.readbacks), Some(0));
    assert_eq!(
        renderer.surface_sink_stats().map(|s| s.executed),
        Some(1),
        "the region paint executed on the gpu"
    );

    let t = normalize(b"T", None, false).path;
    let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture().rgba;
    let cpu_pixels = cpu_state.borrow().layer_surface(&t).unwrap().to_texture().rgba;
    assert_eq!(
        gpu_pixels, cpu_pixels,
        "the gpu paint equals the cpu kernel byte for byte"
    );
    let mut expected = pattern();
    for y in 1..=2 {
        for x in 1..=2 {
            expected[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4].copy_from_slice(&[0, 0, 255, 255]);
        }
    }
    assert_eq!(gpu_pixels, expected);
    assert_eq!(
        renderer.surface_sink_stats().map(|s| s.readbacks),
        Some(1),
        "the first pixel read flushed and read back once"
    );
    gpu_state.borrow().layer_surface(&t).unwrap().to_texture();
    assert_eq!(renderer.surface_sink_stats().map(|s| s.readbacks), Some(1), "memoized");

    let mut cpu_renderer =
        crate::support::try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())).unwrap();
    cpu_renderer.textures_mut().set_resident_assets(cpu_assets);
    let cpu_frame = cpu_renderer.render_frame(&cpu_state.borrow().frame()).unwrap();
    let cpu_upload = cpu_renderer.render_phases().transfer.upload_bytes;
    assert_eq!(
        cpu_upload,
        2 * 64,
        "the cpu path uploads the painted pixels beside the shared plain asset"
    );

    renderer.textures_mut().set_resident_assets(gpu_assets);
    let gpu_frame = renderer.render_frame(&gpu_state.borrow().frame()).unwrap();
    assert_eq!(
        renderer.render_phases().transfer.upload_bytes + 64,
        cpu_upload,
        "present adopted the gpu texture instead of uploading it"
    );
    let surface = renderer.render_phases().surface;
    assert_eq!(surface.executed, 1, "the paint executed on the sink this frame");
    assert_eq!(surface.versions_created, 1);
    assert!(surface.command_apply_us > 0, "command apply time is recorded");
    assert!(
        surface.readback_bytes > 0 && surface.readback_us > 0,
        "the readback is timed"
    );
    assert!(surface.readback_p50_us > 0 && surface.readback_p95_us >= surface.readback_p50_us);
    assert_eq!(surface.flush_count, 0, "the readback submitted the tick itself");
    assert_eq!(
        gpu_frame.surface.rgba, cpu_frame.surface.rgba,
        "present is pixel-identical"
    );
    drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
}

#[test]
fn gpu_sink_alpha_paint_matches_the_cpu_kernel_and_its_alpha_flag() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let (cpu_state, _cpu_assets, _cpu_keep) = scene();
    let (gpu_state, _gpu_assets, _gpu_keep) = scene();
    assert!(yu_render::driver::FrameRenderer::install_surface_sink(
        &mut renderer,
        &gpu_state
    ));
    let arg = |name: &str, v: Value| {
        ArgValue::new(
            table()
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    for state in [&cpu_state, &gpu_state] {
        state.borrow_mut().on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: vec![
                arg("ID", Value::Str(b"T".to_vec())),
                arg("RECTPAINT2", Value::Int(1)),
                arg("SET", Value::Int(0x80)),
                arg("X", Value::Int(0)),
                arg("Y", Value::Int(0)),
                arg("X2", Value::Int(3)),
                arg("Y2", Value::Int(3)),
            ],
            script: None,
            pc: None,
        });
        state.borrow_mut().on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: vec![
                arg("ID", Value::Str(b"T".to_vec())),
                arg("RECTPAINT3", Value::Int(1)),
                arg("SET", Value::Int(0x8000_0080)),
                arg("X", Value::Int(1)),
                arg("Y", Value::Int(1)),
                arg("X2", Value::Int(2)),
                arg("Y2", Value::Int(2)),
            ],
            script: None,
            pc: None,
        });
    }
    let t = normalize(b"T", None, false).path;
    let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture().rgba;
    let cpu_pixels = cpu_state.borrow().layer_surface(&t).unwrap().to_texture().rgba;
    assert_eq!(
        gpu_pixels, cpu_pixels,
        "the half-transparent paint equals the cpu kernel"
    );
    let mut expected = pattern();
    for i in 0..16 {
        expected[i * 4 + 3] = 0x80;
    }
    for y in 1..=2 {
        for x in 1..=2 {
            expected[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4].copy_from_slice(&[0, 0, 128, 0x80]);
        }
    }
    assert_eq!(gpu_pixels, expected);
    assert_eq!(
        gpu_state.borrow().layer(&t).map(|l| l.alpha_aware),
        cpu_state.borrow().layer(&t).map(|l| l.alpha_aware),
        "the alpha-aware flag follows the cpu kernel rule"
    );
    assert_eq!(cpu_state.borrow().layer(&t).map(|l| l.alpha_aware), Some(true));
    assert_eq!(
        renderer.surface_sink_stats().map(|s| (s.executed, s.readbacks)),
        Some((2, 1)),
        "the second paint reads the first gpu texture in place; only the final version reads back"
    );
}

#[test]
fn gpu_sink_copies_a_gpu_painted_source_without_touching_the_cpu() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let (cpu_state, cpu_assets, cpu_keep) = scene();
    let (gpu_state, gpu_assets, gpu_keep) = scene();
    assert!(yu_render::driver::FrameRenderer::install_surface_sink(
        &mut renderer,
        &gpu_state
    ));
    paint(&cpu_state);
    paint(&gpu_state);
    let (t, c) = (normalize(b"T", None, false).path, normalize(b"C", None, false).path);
    for state in [&cpu_state, &gpu_state] {
        state.borrow_mut().cgact_copy(
            yu_gfx::op::CopyKind::Copy2,
            &t,
            &c,
            yu_gfx::state::CopyOffsetPair {
                x: Some(1.0),
                y: Some(0.0),
                x2: Some(3.0),
                y2: Some(1.0),
            },
        );
    }
    let gpu_pixels = gpu_state.borrow().layer_surface(&c).unwrap().to_texture().rgba;
    let cpu_pixels = cpu_state.borrow().layer_surface(&c).unwrap().to_texture().rgba;
    assert_eq!(gpu_pixels, cpu_pixels, "the gpu crop equals the cpu copy kernel");
    let mut expected = Vec::new();
    for y in 0..=1 {
        for x in 1..=3 {
            let px = if (1..=2).contains(&x) && y == 1 {
                [0, 0, 255, 255]
            } else {
                let i = (y * 4 + x) * 4;
                pattern()[i..i + 4].try_into().unwrap()
            };
            expected.extend_from_slice(&px);
        }
    }
    assert_eq!(gpu_pixels, expected);
    assert_eq!(
        renderer
            .surface_sink_stats()
            .map(|s| (s.executed, s.upload_bytes, s.readbacks)),
        Some((2, 64, 1)),
        "the copy reads the painted texture in place; one upload for the asset and one readback for the result"
    );

    let mut cpu_renderer =
        crate::support::try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())).unwrap();
    cpu_renderer.textures_mut().set_resident_assets(cpu_assets);
    let cpu_frame = cpu_renderer.render_frame(&cpu_state.borrow().frame()).unwrap();
    let cpu_upload = cpu_renderer.render_phases().transfer.upload_bytes;
    renderer.textures_mut().set_resident_assets(gpu_assets);
    let gpu_frame = renderer.render_frame(&gpu_state.borrow().frame()).unwrap();
    assert_eq!(
        renderer.render_phases().transfer.upload_bytes + 64,
        cpu_upload,
        "present adopts both gpu textures"
    );
    assert_eq!(gpu_frame.surface.rgba, cpu_frame.surface.rgba);
    drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
}

fn scale(state: &Rc<std::cell::RefCell<GfxState>>, action: &str, sx: i64, sy: i64, region: Option<[i64; 4]>) {
    let arg = |name: &str, v: Value| {
        ArgValue::new(
            table()
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    let mut args = vec![
        arg("ID", Value::Str(b"T".to_vec())),
        arg(action, Value::Int(1)),
        arg("SX", Value::Int(sx)),
        arg("SY", Value::Int(sy)),
    ];
    if let Some([x, y, x2, y2]) = region {
        args.extend([
            arg("X", Value::Int(x)),
            arg("Y", Value::Int(y)),
            arg("X2", Value::Int(x2)),
            arg("Y2", Value::Int(y2)),
        ]);
    }
    state.borrow_mut().on_event(&VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args,
        script: None,
        pc: None,
    });
}

fn gpu_vs_cpu(renderer: &mut yu_render::wgpu::WgpuRenderer, action: &str, sx: i64, sy: i64, region: Option<[i64; 4]>) {
    let (cpu_state, _cpu_assets, cpu_keep) = scene();
    let (gpu_state, _gpu_assets, gpu_keep) = scene();
    assert!(yu_render::driver::FrameRenderer::install_surface_sink(
        renderer, &gpu_state
    ));
    paint(&cpu_state);
    paint(&gpu_state);
    scale(&cpu_state, action, sx, sy, region);
    scale(&gpu_state, action, sx, sy, region);
    let t = normalize(b"T", None, false).path;
    let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture();
    let cpu_pixels = cpu_state.borrow().layer_surface(&t).unwrap().to_texture();
    assert_eq!(
        (gpu_pixels.width, gpu_pixels.height),
        (cpu_pixels.width, cpu_pixels.height),
        "{action}"
    );
    assert_eq!(
        gpu_pixels.rgba, cpu_pixels.rgba,
        "{action} {sx}x{sy} {region:?} matches the cpu kernel"
    );
    assert_eq!(
        gpu_state.borrow().layer_surface_size(&t),
        cpu_state.borrow().layer_surface_size(&t),
        "{action} display size"
    );
    drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
}

#[test]
fn repeated_scales_and_transforms_keep_the_latest_background() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, assets, _gpu_keep) = scene();
    let (cpu, _, _cpu_keep) = scene();
    renderer.textures_mut().set_resident_assets(assets);
    renderer.install_surface_sink(&gpu).unwrap();
    let t = normalize(b"T", None, false).path;
    let mut first_mismatch = None;
    for frame in 1..=48 {
        let scope = renderer
            .context()
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        for state in [&cpu, &gpu] {
            state.borrow_mut().on_event(&VmEvent::FrameStart { frame });
            scale(state, "SIZE", 8, 8, None);
            filter(state, "HORIZONTAL", None, None);
            scale(state, "SIZE", 4, 4, None);
            state.borrow_mut().on_event(&VmEvent::FrameEnd { frame });
        }
        renderer.render_frame(&gpu.borrow().frame()).unwrap();
        let actual = gpu.borrow().surface_version(&t).unwrap().read_pixels().unwrap();
        let expected = cpu.borrow().surface_version(&t).unwrap().read_pixels().unwrap();
        if let Some(error) = pollster::block_on(scope.pop()) {
            panic!("frame {frame}: {error}");
        }
        if actual.rgba != expected.rgba {
            first_mismatch.get_or_insert(frame);
        }
    }
    assert_eq!(first_mismatch, None, "first frame with a stale background");
    assert!(renderer.surface_sink_stats().unwrap().retired > 0);
}

#[test]
fn gpu_sink_scale_matches_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    gpu_vs_cpu(&mut renderer, "SIZE2", 8, 8, None);
    gpu_vs_cpu(&mut renderer, "SIZE2", 3, 5, None);
    gpu_vs_cpu(&mut renderer, "SIZE2", 6, 4, Some([1, 1, 3, 3]));
    gpu_vs_cpu(&mut renderer, "SIZE", 8, 8, None);
    gpu_vs_cpu(&mut renderer, "SIZE", 3, 5, None);
    gpu_vs_cpu(&mut renderer, "SIZE", 6, 4, Some([0, 1, 2, 3]));
}

fn merge(state: &Rc<std::cell::RefCell<GfxState>>, action: &str, upper: &str, lower: &str, offset: Option<(i64, i64)>) {
    let arg = |name: &str, v: Value| {
        ArgValue::new(
            table()
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    let mut args = vec![
        arg("ID", Value::Str(upper.as_bytes().to_vec())),
        arg("ID2", Value::Str(lower.as_bytes().to_vec())),
        arg(action, Value::Int(1)),
    ];
    if let Some((x, y)) = offset {
        args.extend([arg("X", Value::Int(x)), arg("Y", Value::Int(y))]);
    }
    state.borrow_mut().on_event(&VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args,
        script: None,
        pc: None,
    });
}

#[test]
fn gpu_sink_merge_matches_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    for (action, offset) in [
        ("MERGE", None),
        ("MERGE2", None),
        ("MERGE", Some((1, 2))),
        ("MERGE2", Some((-1, 1))),
    ] {
        let (cpu_state, _cpu_assets, cpu_keep) = scene();
        let (gpu_state, _gpu_assets, gpu_keep) = scene();
        assert!(yu_render::driver::FrameRenderer::install_surface_sink(
            &mut renderer,
            &gpu_state
        ));
        paint(&cpu_state);
        paint(&gpu_state);
        merge(&cpu_state, action, "T", "U", offset);
        merge(&gpu_state, action, "T", "U", offset);
        let u = normalize(b"U", None, false).path;
        let gpu_pixels = gpu_state.borrow().layer_surface(&u).unwrap().to_texture();
        let cpu_pixels = cpu_state.borrow().layer_surface(&u).unwrap().to_texture();
        assert_eq!(
            gpu_pixels.rgba, cpu_pixels.rgba,
            "{action} {offset:?} matches the cpu kernel"
        );
        assert_eq!(
            gpu_state.borrow().layer(&u).map(|l| l.alpha_aware),
            cpu_state.borrow().layer(&u).map(|l| l.alpha_aware)
        );
        drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    }
}

fn filter(state: &Rc<std::cell::RefCell<GfxState>>, action: &str, set: Option<i64>, set2: Option<i64>) {
    let arg = |name: &str, v: Value| {
        ArgValue::new(
            table()
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    let mut args = vec![arg("ID", Value::Str(b"T".to_vec())), arg(action, Value::Int(1))];
    if let Some(set) = set {
        args.push(arg("SET", Value::Int(set)));
    }
    if let Some(set2) = set2 {
        args.push(arg("SET2", Value::Int(set2)));
    }
    state.borrow_mut().on_event(&VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args,
        script: None,
        pc: None,
    });
}

#[test]
fn gpu_sink_filters_match_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let cases: [(&str, Option<i64>, Option<i64>); 14] = [
        ("SEPIA", Some(128), None),
        ("MONO", Some(128), None),
        ("SAIDO", Some(200), None),
        ("AKARUSA", Some(128), None),
        ("MOSAIC", Some(4), None),
        ("HORIZONTAL", None, None),
        ("VERTICAL", None, None),
        ("REVERSE", None, None),
        ("RASTER", Some(8), Some(2)),
        ("RASTER2", Some(8), Some(2)),
        ("RASTER3", Some(6), Some(1)),
        ("BLUR", Some(2), None),
        ("BLUR2", Some(3), None),
        ("BLUR3", Some(3), None),
    ];
    for (action, set, set2) in cases {
        let (cpu_state, _cpu_assets, cpu_keep) = scene();
        let (gpu_state, _gpu_assets, gpu_keep) = scene();
        assert!(yu_render::driver::FrameRenderer::install_surface_sink(
            &mut renderer,
            &gpu_state
        ));
        paint(&cpu_state);
        paint(&gpu_state);
        filter(&cpu_state, action, set, set2);
        filter(&gpu_state, action, set, set2);
        let t = normalize(b"T", None, false).path;
        assert_eq!(
            renderer.surface_sink_stats().map(|s| s.executed),
            Some(2),
            "{action} executes on the gpu beside the paint"
        );
        let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture().rgba;
        let cpu_pixels = {
            let mut state = cpu_state.borrow_mut();
            state
                .layer_surface(&t)
                .map(|surface| surface.to_texture().rgba)
                .or_else(|| state.processed_layer_pixels(&t).map(|pixels| pixels.rgba.clone()))
                .unwrap_or_else(|| panic!("{action} keeps a cpu reference"))
        };
        assert_eq!(
            gpu_pixels, cpu_pixels,
            "{action} {set:?} {set2:?} matches the cpu kernel"
        );
        drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    }
}

fn resize(state: &Rc<std::cell::RefCell<GfxState>>, x: i64, y: i64, x2: i64, y2: i64) {
    let arg = |name: &str, v: Value| {
        ArgValue::new(
            table()
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    state.borrow_mut().on_event(&VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args: vec![
            arg("ID", Value::Str(b"T".to_vec())),
            arg("RESIZE", Value::Int(1)),
            arg("X", Value::Int(x)),
            arg("Y", Value::Int(y)),
            arg("X2", Value::Int(x2)),
            arg("Y2", Value::Int(y2)),
        ],
        script: None,
        pc: None,
    });
}

#[test]
fn gpu_sink_resize_matches_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    for (x, y, x2, y2) in [
        (1, 2, 3, 4),
        (-1, -1, 0, 0),
        (0, 0, -1, -1),
        (0, -3, 2, 0),
        (-3, -3, 0, 0),
    ] {
        let (cpu_state, _cpu_assets, cpu_keep) = scene();
        let (gpu_state, _gpu_assets, gpu_keep) = scene();
        assert!(yu_render::driver::FrameRenderer::install_surface_sink(
            &mut renderer,
            &gpu_state
        ));
        paint(&cpu_state);
        paint(&gpu_state);
        resize(&cpu_state, x, y, x2, y2);
        resize(&gpu_state, x, y, x2, y2);
        let t = normalize(b"T", None, false).path;
        let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture();
        let cpu_pixels = cpu_state.borrow().layer_surface(&t).unwrap().to_texture();
        assert_eq!(
            (gpu_pixels.width, gpu_pixels.height),
            (cpu_pixels.width, cpu_pixels.height),
            "{x} {y} {x2} {y2}"
        );
        assert_eq!(
            gpu_pixels.rgba, cpu_pixels.rgba,
            "resize {x} {y} {x2} {y2} matches the cpu kernel"
        );
        assert_eq!(
            gpu_state.borrow().layer_surface_size(&t),
            cpu_state.borrow().layer_surface_size(&t)
        );
        assert_eq!(
            gpu_state.borrow().layer(&t).map(|l| l.alpha_aware),
            cpu_state.borrow().layer(&t).map(|l| l.alpha_aware)
        );
        drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    }
    assert_eq!(renderer.surface_sink_stats().map(|s| s.executed), Some(2));
}

#[test]
fn gpu_sink_transforms_and_rotation_match_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let cases: [(&str, Option<i64>); 8] = [
        ("HORIZONTAL", None),
        ("VERTICAL", None),
        ("REVERSE", None),
        ("ROTATION", Some(90)),
        ("ROTATION", Some(180)),
        ("ROTATION", Some(270)),
        ("ROTATION", Some(45)),
        ("ROTATION", Some(-90)),
    ];
    for (action, set) in cases {
        let (cpu_state, _cpu_assets, cpu_keep) = scene();
        let (gpu_state, _gpu_assets, gpu_keep) = scene();
        assert!(yu_render::driver::FrameRenderer::install_surface_sink(
            &mut renderer,
            &gpu_state
        ));
        paint(&cpu_state);
        paint(&gpu_state);
        filter(&cpu_state, action, set, None);
        filter(&gpu_state, action, set, None);
        let t = normalize(b"T", None, false).path;
        let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture().rgba;
        let cpu_pixels = {
            let mut state = cpu_state.borrow_mut();
            state
                .layer_surface(&t)
                .map(|surface| surface.to_texture().rgba)
                .or_else(|| state.processed_layer_pixels(&t).map(|pixels| pixels.rgba.clone()))
                .unwrap_or_else(|| panic!("{action} keeps a cpu reference"))
        };
        assert_eq!(
            renderer.surface_sink_stats().map(|s| s.executed),
            Some(2),
            "{action} {set:?} runs on the gpu and matches the cpu kernel byte for byte"
        );
        assert_eq!(gpu_pixels, cpu_pixels, "{action} {set:?} matches the cpu kernel");
        drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    }
}

fn add_misans(mut composer: yu_render::driver::TextComposerRef<'_>) {
    let font = std::sync::Arc::new(yu_test_support::repo_bytes!("/localization/fonts/MiSans.ttf").to_vec());
    let source = yu_font::FontSource::from_bytes((*font).clone()).unwrap();
    let family = source.catalog()[0].name.clone();
    composer.add_font_bytes(&[font]);
    composer.set_default_font(Some(family));
}

#[test]
fn replacing_dialogue_text_preserves_the_previous_scaled_background() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    let draw = |file: &[u8]| {
        gpu.borrow_mut().on_event(&call(
            1,
            "CG",
            vec![
                arg("CG", "ID", Value::Str(b"T".to_vec())),
                arg("CG", "FILE", Value::Str(file.to_vec())),
                arg("CG", "Z", Value::Int(1)),
            ],
        ));
        scale(&gpu, "SIZE", 64, 64, None);
        gpu.borrow_mut().on_event(&call(
            1,
            "CGACT",
            vec![
                arg("CGACT", "ID", Value::Str(b"T".to_vec())),
                arg("CGACT", "TEXT", Value::Int(1)),
                arg("CGACT", "SETSTR", Value::Str(b"A".to_vec())),
                arg("CGACT", "X", Value::Int(4)),
                arg("CGACT", "Y", Value::Int(4)),
            ],
        ));
        gpu.borrow().surface_version(&t).unwrap()
    };
    let first = draw(b"t.png");
    let second = draw(b"u.png");
    assert_eq!(renderer.surface_sink_stats().unwrap().executed, 4);
    assert_eq!(&first.read_pixels().unwrap().rgba[..4], &[0, 255, 0, 255]);
    assert_eq!(&second.read_pixels().unwrap().rgba[..4], &[255, 0, 255, 255]);
}

#[test]
fn dialogue_burst_materializes_only_observed_text_versions() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 256, 64, None);
    let draw = |x| {
        gpu.borrow_mut().on_event(&call(
            1,
            "CGACT",
            vec![
                arg("CGACT", "ID", Value::Str(b"T".to_vec())),
                arg("CGACT", "TEXT", Value::Int(1)),
                arg("CGACT", "SETSTR", Value::Str(b"A".to_vec())),
                arg("CGACT", "X", Value::Int(x)),
                arg("CGACT", "Y", Value::Int(4)),
            ],
        ));
    };
    draw(4);
    let first = gpu.borrow().surface_version(&t).unwrap();
    for index in 0..79 {
        draw(64 + index % 5 * 32);
    }
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(
        (stats.executed, stats.readbacks, stats.submits),
        (81, 0, 0),
        "the flush hands the encoder to the next submit instead of submitting on its own"
    );
    assert_eq!(stats.flushes, 1);
    assert!(stats.resident_bytes <= 3 * 256 * 64 * 4, "{stats:?}");
    let last = gpu.borrow().surface_version(&t).unwrap().read_pixels().unwrap();
    let first = first.read_pixels().unwrap();
    assert_eq!(
        renderer.surface_sink_stats().unwrap().submits,
        1,
        "the read point submitted the pending encoder"
    );
    let white = |pixels: &Texture, start, end| {
        pixels
            .rgba
            .chunks_exact(4)
            .enumerate()
            .filter(|(i, px)| (start..end).contains(&(i % 256)) && px[..3] == [255, 255, 255])
            .count()
    };
    assert!(white(&first, 0, 64) > 0);
    assert_eq!(white(&first, 64, 256), 0);
    assert!(white(&last, 64, 256) > 0);

    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 2 });
    draw(4);
    let mid = gpu.borrow().surface_version(&t).unwrap().read_pixels().unwrap();
    draw(220);
    filter(&gpu, "HORIZONTAL", None, None);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 2 });
    assert_eq!(renderer.surface_sink_stats().unwrap().readbacks, 3);
    let mirrored = gpu.borrow().surface_version(&t).unwrap().read_pixels().unwrap();
    assert_eq!(white(&mid, 220, 256), 0);
    assert!(white(&mirrored, 0, 36) > 0);

    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 3 });
    renderer.set_surface_budget(Some(1));
    draw(112);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 3 });
    let fallback = gpu.borrow().surface_version(&t).unwrap().read_pixels().unwrap();
    assert_ne!(fallback.rgba, mirrored.rgba);
    assert_eq!(renderer.surface_sink_stats().unwrap().readback_failures, 0);
}

#[test]
fn bind_groups_never_outlive_retired_textures() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, assets, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().set_text_rasterizer(|_| None);
    let mut peak = 0;
    let mut created = 0;
    for frame in 1..=4 {
        gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame });
        scale(&gpu, "SIZE", 256, 64, None);
        for index in 0..80 {
            gfx_text(&gpu, 4 + index % 8 * 28);
        }
        gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame });
        renderer.textures_mut().set_resident_assets(assets.clone());
        let out = renderer.render_frame(&gpu.borrow().frame()).unwrap();
        created = out.stats.bind_groups_created;
        let stats = renderer.surface_sink_stats().unwrap();
        assert_eq!(
            stats.submits, frame,
            "the frame submit carries the sink encoder: one submit per frame"
        );
        assert_eq!(stats.readpoint_submits, 0);
        peak = peak.max(stats.peak_live_textures);
        let memory = renderer.gpu_memory();
        assert_eq!(memory.unaccounted_groups, 0, "frame {frame}: {memory:?}");
    }
    assert!(created > 4, "the text passes created bind groups ({created})");
    assert!(
        peak <= 6,
        "a burst holds only its base, its materialized prefix, two pooled and two in flight: {peak}"
    );
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(stats.text_deferred, 4 * 80);
    assert!(stats.text_materialized <= 8, "{stats:?}");
    assert_eq!(stats.readbacks, 0, "{stats:?}");
}

#[test]
fn empty_text_draw_publishes_alias_without_readback() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 64, 64, None);
    let before = gpu.borrow().surface_version(&t).unwrap();
    gfx_text(&gpu, 1000);
    let after = gpu.borrow().surface_version(&t).unwrap();
    assert_ne!(before.id, after.id, "the empty draw still publishes a version");
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!((stats.executed, stats.readbacks), (2, 0), "{stats:?}");
    assert_eq!(before.read_pixels().unwrap().rgba, after.read_pixels().unwrap().rgba);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    assert_eq!(
        renderer.surface_sink_stats().unwrap().readbacks,
        1,
        "only the two explicit reads"
    );
}

#[test]
fn renderer_pipelines_prune_on_retirement() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, assets, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().set_text_rasterizer(|_| None);
    scale(&gpu, "SIZE", 64, 64, None);
    let mut created = 0;
    for frame in 1..=8 {
        gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame });
        paint(&gpu);
        gpu.borrow_mut().on_event(&VmEvent::Text {
            frame,
            id: b"T".to_vec(),
            bytes: b"A".to_vec(),
        });
        gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame });
        renderer.textures_mut().set_resident_assets(assets.clone());
        let out = renderer.render_frame(&gpu.borrow().frame()).unwrap();
        created = out.stats.bind_groups_created;
    }
    assert!(
        created >= 8,
        "the frame-time text stage binds each new base ({created})"
    );
    let memory = renderer.gpu_memory();
    assert_eq!(memory.unaccounted_groups, 0, "{memory:?}");
}

#[test]
fn observed_text_prefixes_stay_independent() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 256, 64, None);
    gfx_text(&gpu, 4);
    let first = gpu.borrow().surface_version(&t).unwrap();
    let first_pixels = first.read_pixels().unwrap();
    for index in 0..79 {
        gfx_text(&gpu, 64 + index % 5 * 32);
    }
    let last = gpu.borrow().surface_version(&t).unwrap();
    let last_pixels = last.read_pixels().unwrap();
    let white = |pixels: &Texture, start, end| {
        pixels
            .rgba
            .chunks_exact(4)
            .enumerate()
            .filter(|(i, px)| (start..=end).contains(&(i % 256)) && px[..3] == [255, 255, 255])
            .count()
    };
    assert!(white(&first_pixels, 0, 63) > 0, "the first prefix holds its glyph");
    assert_eq!(
        white(&first_pixels, 64, 256),
        0,
        "the first prefix holds nothing of the later draws"
    );
    assert!(
        white(&last_pixels, 64, 256) > 0,
        "the last prefix holds the later glyphs"
    );
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    let current = gpu.borrow().surface_version(&t).unwrap().read_pixels().unwrap();
    assert_eq!(current.rgba, last_pixels.rgba, "the layer keeps the last prefix");
    assert_eq!(first.read_pixels().unwrap().rgba, first_pixels.rgba);
}

#[test]
fn frame_end_materializes_only_live_text_prefixes() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 256, 64, None);
    for index in 0..80 {
        gfx_text(&gpu, 4 + index % 8 * 28);
    }
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(
        (stats.text_deferred, stats.text_materialized),
        (80, 1),
        "only the current prefix survives FrameEnd: {stats:?}"
    );

    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 2 });
    scale(&gpu, "SIZE", 256, 64, None);
    gfx_text(&gpu, 4);
    let held = gpu.borrow().surface_version(&t).unwrap();
    for index in 0..79 {
        gfx_text(&gpu, 12 + index % 8 * 28);
    }
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 2 });
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(
        (stats.text_deferred, stats.text_materialized),
        (160, 3),
        "an externally held prefix materializes beside the current one: {stats:?}"
    );
    drop(held);
}

#[test]
fn pixel_queries_read_a_block_of_gpu_versions() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    let u = normalize(b"U", None, false).path;
    let source_pixel =
        |x: usize, y: usize| -> [u8; 4] { pattern()[((y / 32 * 4 + x / 64) * 4)..][..4].try_into().unwrap() };
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 256, 128, None);
    let scaled = gpu.borrow().surface_version(&t).unwrap();
    assert_eq!(scaled.content.read_pixel(20, 20), Some(Ok(source_pixel(20, 20))));
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!((stats.readbacks, stats.readback_bytes), (1, 32 * 32 * 4), "{stats:?}");
    assert_eq!(scaled.content.read_pixel(31, 31), Some(Ok(source_pixel(31, 31))));
    assert_eq!(
        renderer.surface_sink_stats().unwrap().readbacks,
        1,
        "the same block is memoized"
    );
    assert_eq!(
        scaled.content.read_pixel(40, 40),
        None,
        "a second block on the same version falls back to one full read"
    );
    assert_eq!(scaled.content.pixel(40, 40), Some(source_pixel(40, 40)));
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(stats.readbacks, 2, "{stats:?}");
    assert!(
        stats.readback_bytes > 256 * 128 * 4,
        "the full read replaced per-block syncs"
    );
    assert_eq!(
        scaled.content.read_pixel(90, 70),
        None,
        "a fully read version answers from cpu pixels"
    );
    assert_eq!(scaled.content.pixel(90, 70), Some(source_pixel(90, 70)));
    assert_eq!(renderer.surface_sink_stats().unwrap().readbacks, 2);
    let full = scaled.read_pixels().unwrap();
    assert_eq!(full.pixel(20, 20), Some(source_pixel(20, 20)));
    assert_eq!(
        renderer.surface_sink_stats().unwrap().readbacks,
        2,
        "the full read is memoized"
    );

    let before = renderer.surface_sink_stats().unwrap();
    gpu.borrow_mut().on_event(&call(
        1,
        "CGACT",
        vec![
            arg("CGACT", "ID", Value::Str(b"U".to_vec())),
            arg("CGACT", "SIZE", Value::Int(1)),
            arg("CGACT", "SX", Value::Int(64)),
            arg("CGACT", "SY", Value::Int(64)),
        ],
    ));
    let small = gpu.borrow().surface_version(&u).unwrap();
    assert_eq!(
        small.content.read_pixel(5, 5),
        None,
        "a small texture reads once in full instead of by block"
    );
    assert_eq!(small.content.pixel(5, 5), Some([255, 0, 255, 255]));
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(
        (stats.readbacks, stats.readback_bytes),
        (before.readbacks + 1, before.readback_bytes + 64 * 64 * 4),
        "{stats:?}"
    );

    gfx_text(&gpu, 4);
    let text = gpu.borrow().surface_version(&t).unwrap();
    let block = text
        .content
        .read_pixel(6, 6)
        .expect("a text prefix reads blocks too")
        .unwrap();
    assert_eq!(
        Some(block),
        text.read_pixels().unwrap().pixel(6, 6),
        "the block matches the full read"
    );
}

#[test]
fn a_skipped_render_settles_the_sink_encoder() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, assets, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 256, 64, None);
    for index in 0..80 {
        gfx_text(&gpu, 4 + index % 8 * 28);
    }
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    let held = gpu.borrow().surface_version(&t).unwrap();
    assert_eq!(renderer.surface_sink_stats().unwrap().submits, 0);
    yu_render::driver::FrameRenderer::settle_surface_sink(&mut renderer);
    assert_eq!(
        renderer.surface_sink_stats().unwrap().submits,
        1,
        "the skipped frame submitted the encoder"
    );

    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 2 });
    paint(&gpu);
    gfx_text(&gpu, 4);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 2 });
    renderer.textures_mut().set_resident_assets(assets);
    renderer.render_frame(&gpu.borrow().frame()).unwrap();
    assert_eq!(renderer.surface_sink_stats().unwrap().submits, 2);

    let white = |pixels: &Texture, start, end| {
        pixels
            .rgba
            .chunks_exact(4)
            .enumerate()
            .filter(|(i, px)| (start..=end).contains(&(i % 256)) && px[..3] == [255, 255, 255])
            .count()
    };
    let held_pixels = held.read_pixels().unwrap();
    assert!(
        white(&held_pixels, 0, 255) > 40,
        "the settled frame kept its glyph vertices"
    );
    assert_eq!(white(&held_pixels, 0, 11), white(&held_pixels, 0, 11));
}

#[test]
fn gpu_budgets_apply_to_every_holder() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    let defaults = renderer.gpu_budgets();
    let cap = renderer.gpu_memory_cap();
    assert!(
        defaults.total() > 0 && cap >= defaults.total(),
        "{defaults:?} cap {cap}"
    );
    let fixed = cap - defaults.total();
    let budgets = yu_render::wgpu::GpuBudgets {
        targets: 8 * 1024 * 1024,
        renderer_surfaces: 4 * 1024 * 1024,
        sink_surfaces: 4 * 1024 * 1024,
        texture_store: 2 * 1024 * 1024,
        sink_inputs: 1024 * 1024,
        text_layers: 512 * 1024,
        glyph_atlas: 512 * 1024,
        idle_textures: 256 * 1024,
    };
    renderer.set_gpu_budgets(&budgets);
    assert_eq!(
        renderer.gpu_budgets(),
        budgets,
        "every holder reports the applied budget"
    );
    assert_eq!(
        renderer.gpu_memory_cap(),
        budgets.total() + fixed,
        "the cap follows the applied budgets"
    );
    assert_eq!(renderer.target_bytes().1, budgets.targets);
    assert_eq!(renderer.textures().budget_bytes(), budgets.texture_store);
    renderer.set_gpu_budget(0);
}

#[test]
fn atlas_retirement_releases_the_sink_bind_groups() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (gpu, assets, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().set_text_rasterizer(|_| None);
    let t = normalize(b"T", None, false).path;
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 64, 64, None);
    gfx_text(&gpu, 4);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    let held = gpu.borrow().surface_version(&t).unwrap();
    assert_eq!(held.read_pixels().unwrap().width, 64);
    renderer.textures_mut().set_resident_assets(assets);
    let registry = renderer.texture_registry();
    assert!(
        registry.values().any(|holders| holders.contains(&"text_gpu.atlas")),
        "the glyph atlas is live: {registry:?}"
    );
    assert!(
        registry
            .values()
            .any(|holders| holders.iter().any(|holder| holder.starts_with("sink."))),
        "{registry:?}"
    );
    assert_eq!(renderer.gpu_memory().unaccounted_groups, 0);
    let mut retired_at = None;
    for frame in 2..140 {
        gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame });
        gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame });
        renderer.render_frame(&gpu.borrow().frame()).unwrap();
        let atlas_live = renderer
            .texture_registry()
            .values()
            .any(|holders| holders.contains(&"text_gpu.atlas"));
        if !atlas_live {
            retired_at = Some(frame);
            break;
        }
    }
    let retired_at = retired_at.expect("idle atlas pages retire");
    assert!(
        !renderer
            .texture_registry()
            .values()
            .any(|holders| holders.contains(&"text_gpu.atlas")),
        "idle atlas pages retired"
    );
    assert_eq!(
        renderer.pinned_groups(),
        0,
        "the frame submit forgot the sink groups of the retired pages: {:?}",
        renderer.audit_bind_groups()
    );
    gfx_text(&gpu, 4);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: retired_at });
    assert_eq!(
        renderer.gpu_memory().unaccounted_groups,
        0,
        "the sink submit forgot them"
    );
    assert!(renderer.audit_bind_groups().is_empty());
}

#[test]
fn cginfo_over_a_released_sink_answers_minus_one_with_a_diag() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, _, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    scale(&gpu, "SIZE", 128, 128, None);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    gpu.borrow_mut().set_surface_sink(Box::new(NoSink));
    drop(renderer);
    let args = vec![
        arg("CGINFO", "ID", Value::Str(b"T".to_vec())),
        arg("CGINFO", "ONMOUSE", Value::Int(1)),
    ];
    let mut sampler = VersionSampler;
    let diag = gpu
        .borrow_mut()
        .query_info_with("CGINFO", &args, Some(&mut sampler))
        .expect_err("a failed block read answers the diag");
    assert_eq!(diag.code, "gpu.surface_sink.released");
}

struct NoSink;

impl yu_gfx::SurfaceSink for NoSink {
    fn execute(
        &mut self,
        _: &yu_gfx::SurfaceCommand,
        _: &[yu_gfx::surface::session::SurfaceInput],
    ) -> yu_gfx::surface::session::SurfaceOutcome {
        yu_gfx::surface::session::SurfaceOutcome::Cpu
    }

    fn published(&mut self, _: &yu_gfx::SurfaceCommand) {}

    fn flush(&mut self) -> bool {
        false
    }
}

struct VersionSampler;

impl yu_gfx::TextureSampler for VersionSampler {
    fn size(&mut self, _: &yu_gfx::TextureRef) -> Option<yu_gfx::SizeU32> {
        None
    }

    fn sample(&mut self, _: &yu_gfx::TextureRef, _: i64, _: i64) -> Option<[u8; 4]> {
        None
    }
}

#[test]
fn cgend_retires_the_layer_textures_and_leaves_no_holder() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, assets, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
    paint(&gpu);
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
    renderer.textures_mut().set_resident_assets(assets);
    renderer.render_frame(&gpu.borrow().frame()).unwrap();
    let before = renderer.texture_registry();
    let layer_textures: Vec<u64> = before
        .iter()
        .filter(|(_, holders)| holders.contains(&"sink.surfaces.checked_out"))
        .map(|(id, _)| *id)
        .collect();
    assert!(!layer_textures.is_empty(), "{before:?}");
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 2 });
    gpu.borrow_mut()
        .on_event(&call(2, "CGEND", vec![arg("CGEND", "ID", Value::Str(b"T".to_vec()))]));
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 2 });
    renderer.render_frame(&gpu.borrow().frame()).unwrap();
    for frame in 3..6 {
        gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame });
        gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame });
        renderer.render_frame(&gpu.borrow().frame()).unwrap();
    }
    let memory = renderer.gpu_memory();
    assert_eq!(memory.unaccounted_groups, 0, "{memory:?}");
    assert!(renderer.audit_bind_groups().is_empty());
    let after = renderer.texture_registry();
    for id in &layer_textures {
        let holders = after.get(id).map_or(&[][..], |holders| holders.as_slice());
        assert!(
            holders
                .iter()
                .all(|holder| holder.contains("pool") || holder.contains("pending")),
            "texture {id} left the live set after CGEND: {holders:?}"
        );
    }
    assert!(after.values().all(|holders| !holders.is_empty()));
}

#[test]
fn a_destroyed_device_turns_the_next_frame_into_a_diag_and_a_new_device_recovers() {
    if !crate::support::gpu_adapter_available() {
        return;
    }
    let fresh = || yu_render::wgpu::GpuContext::new(&yu_render::wgpu::DeviceOptions::default()).ok();
    let build = |ctx: yu_render::wgpu::GpuContext| {
        let mut renderer = yu_render::wgpu::WgpuRenderer::new_with_context(
            TextureStore::new(Box::new(MemSource::new()), Vec::new()),
            ctx,
        )
        .unwrap();
        let (gpu, assets, _keep) = scene();
        renderer.install_surface_sink(&gpu).unwrap();
        gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 1 });
        paint(&gpu);
        gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 1 });
        renderer.textures_mut().set_resident_assets(assets);
        (renderer, gpu, _keep)
    };
    let Some(ctx) = fresh() else {
        return;
    };
    let (mut renderer, gpu, _keep) = build(ctx.clone());
    renderer.render_frame(&gpu.borrow().frame()).unwrap();
    let registry = renderer.texture_registry();
    assert!(
        registry
            .values()
            .any(|holders| holders.contains(&"sink.surfaces.checked_out")),
        "{registry:?}"
    );

    ctx.device.destroy();
    gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame: 2 });
    gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame: 2 });
    let failed = renderer.render_frame(&gpu.borrow().frame());
    assert!(failed.is_err(), "a destroyed device must not render");
    drop(renderer);
    drop(ctx);

    let Some(ctx) = fresh() else {
        return;
    };
    let (mut renderer, gpu, _keep) = build(ctx);
    let recovered = renderer.render_frame(&gpu.borrow().frame());
    assert!(recovered.is_ok(), "a new device renders again: {:?}", recovered.err());
}

fn gfx_text(state: &Rc<std::cell::RefCell<GfxState>>, x: i64) {
    state.borrow_mut().on_event(&call(
        1,
        "CGACT",
        vec![
            arg("CGACT", "ID", Value::Str(b"T".to_vec())),
            arg("CGACT", "TEXT", Value::Int(1)),
            arg("CGACT", "SETSTR", Value::Str(b"A".to_vec())),
            arg("CGACT", "X", Value::Int(x)),
            arg("CGACT", "Y", Value::Int(4)),
        ],
    ));
}

#[test]
fn gpu_sink_paints_text_into_the_layer_version() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    add_misans(yu_render::driver::FrameRenderer::text_composer(&mut renderer));
    let (cpu_state, _cpu_assets, cpu_keep) = scene();
    let (gpu_state, gpu_assets, gpu_keep) = scene();
    assert!(yu_render::driver::FrameRenderer::install_surface_sink(
        &mut renderer,
        &gpu_state
    ));
    let arg = |name: &str, v: Value| {
        ArgValue::new(
            table()
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    for (name, state) in [("cpu", &cpu_state), ("gpu", &gpu_state)] {
        let assets = state.borrow().resident_assets();
        let texture = Rc::new(Texture {
            width: 64,
            height: 64,
            rgba: vec![0; 64 * 64 * 4],
        });
        assets.publish(Rc::from(&b"big.png"[..]), &texture);
        state.borrow_mut().set_resident_assets(assets);
        let cg_arg = |n: &str, v: Value| {
            ArgValue::new(
                table().params("CG").unwrap().iter().position(|p| p.name == n).unwrap() as u8,
                v,
            )
        };
        state.borrow_mut().on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CG".into(),
            args: vec![
                cg_arg("ID", Value::Str(format!("{name}big").into_bytes())),
                cg_arg("FILE", Value::Str(b"big.png".to_vec())),
                cg_arg("Z", Value::Int(3)),
            ],
            script: None,
            pc: None,
        });
        state.borrow_mut().set_text_rasterizer(|_| None);
        state.borrow_mut().on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: vec![
                arg("ID", Value::Str(format!("{name}big").into_bytes())),
                arg("TEXT", Value::Int(1)),
                arg("SETSTR", Value::Str("A".as_bytes().to_vec())),
                arg("X", Value::Int(4)),
                arg("Y", Value::Int(4)),
            ],
            script: None,
            pc: None,
        });
    }
    let u = normalize(b"gpubig", None, false).path;
    assert_eq!(
        cpu_state.borrow().frame().text_draws.len(),
        1,
        "without a sink the draw waits for the frame-time text stage"
    );
    let _ = &cpu_keep;
    let version = gpu_state.borrow().surface_version(&u).expect("gpu text version");
    assert_eq!(version.kind, CommandKind::Paint);
    assert!(
        gpu_state.borrow().frame().text_draws.is_empty(),
        "the gpu draw leaves nothing for the frame-time stage"
    );
    let pixels = version.pixels();
    let text_pixels = pixels
        .rgba
        .chunks_exact(4)
        .filter(|px| px[1] > 200 && px[2] > 200)
        .count();
    assert!(
        text_pixels > 20,
        "the glyph coverage lands in the version: {text_pixels} text pixels"
    );
    assert_eq!(
        renderer.surface_sink_stats().map(|s| (s.executed, s.readbacks)),
        Some((1, 1))
    );

    renderer.textures_mut().set_resident_assets(gpu_assets);
    renderer.render_frame(&gpu_state.borrow().frame()).unwrap();
    assert_eq!(
        renderer.render_phases().transfer.upload_bytes,
        2 * 64,
        "present adopts the text version; only the two plain 4x4 assets upload"
    );
    drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
}

fn size4(state: &Rc<std::cell::RefCell<GfxState>>, set: i64, sx: i64, sy: i64, region: Option<[i64; 4]>) {
    let arg = |name: &str, v: Value| {
        ArgValue::new(
            table()
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    let mut args = vec![
        arg("ID", Value::Str(b"T".to_vec())),
        arg("SIZE4", Value::Int(set)),
        arg("SX", Value::Int(sx)),
        arg("SY", Value::Int(sy)),
    ];
    if let Some([x, y, x2, y2]) = region {
        args.extend([
            arg("X", Value::Int(x)),
            arg("Y", Value::Int(y)),
            arg("X2", Value::Int(x2)),
            arg("Y2", Value::Int(y2)),
        ]);
    }
    state.borrow_mut().on_event(&VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args,
        script: None,
        pc: None,
    });
}

fn rotation(state: &Rc<std::cell::RefCell<GfxState>>, set: i64) {
    let arg = |name: &str, v: Value| {
        ArgValue::new(
            table()
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    state.borrow_mut().on_event(&VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args: vec![
            arg("ID", Value::Str(b"T".to_vec())),
            arg("ROTATION", Value::Int(1)),
            arg("SET", Value::Int(set)),
        ],
        script: None,
        pc: None,
    });
}

fn geometry_parity(renderer: &mut yu_render::wgpu::WgpuRenderer, apply: impl Fn(&Rc<std::cell::RefCell<GfxState>>)) {
    let (cpu_state, _cpu_assets, cpu_keep) = scene();
    let (gpu_state, _gpu_assets, gpu_keep) = scene();
    assert!(yu_render::driver::FrameRenderer::install_surface_sink(
        renderer, &gpu_state
    ));
    paint(&cpu_state);
    paint(&gpu_state);
    apply(&cpu_state);
    apply(&gpu_state);
    let t = normalize(b"T", None, false).path;
    let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture();
    let cpu_pixels = cpu_state.borrow().layer_surface(&t).unwrap().to_texture();
    assert_eq!(
        (gpu_pixels.width, gpu_pixels.height),
        (cpu_pixels.width, cpu_pixels.height)
    );
    let mismatched = gpu_pixels
        .rgba
        .chunks_exact(4)
        .zip(cpu_pixels.rgba.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        mismatched, 0,
        "gpu geometry matches the cpu kernel byte for byte: gpu={:?} cpu={:?}",
        gpu_pixels.rgba, cpu_pixels.rgba
    );
    assert_eq!(renderer.surface_sink_stats().map(|s| s.executed), Some(2));
    drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
}

#[test]
fn gpu_sink_size4_matches_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    geometry_parity(&mut renderer, |state| size4(state, 4, 2, 2, None));
    geometry_parity(&mut renderer, |state| size4(state, 4, 1, 2, None));
    geometry_parity(&mut renderer, |state| size4(state, 1, 4, 4, Some([0, 0, 3, 3])));
    geometry_parity(&mut renderer, |state| size4(state, 1, 3, 3, Some([1, 1, 3, 3])));
    geometry_parity(&mut renderer, |state| size4(state, 4, 4, 4, None));
}

#[test]
fn gpu_sink_rotation_matches_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    for degrees in [0, 90, 180, 270, 45, 30, 200, 1] {
        geometry_parity(&mut renderer, |state| rotation(state, degrees));
    }
}

pub(crate) fn arg(cmd: &str, name: &str, value: Value) -> ArgValue {
    ArgValue::new(
        table()
            .params(cmd)
            .unwrap()
            .iter()
            .position(|p| p.name == name)
            .unwrap() as u8,
        value,
    )
}

pub(crate) fn call(frame: u64, name: &str, args: Vec<ArgValue>) -> VmEvent {
    VmEvent::DomainCall {
        frame,
        domain: Domain::Graphics,
        name: name.into(),
        args,
        script: None,
        pc: None,
    }
}

fn hd_scene(layers: usize) -> Rc<std::cell::RefCell<GfxState>> {
    let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(1280, 720)));
    for index in 0..layers {
        state.on_event(&call(
            1,
            "CG",
            vec![
                arg("CG", "ID", Value::Str(format!("L{index}").into_bytes())),
                arg("CG", "FILE", Value::Str(Vec::new())),
                arg("CG", "Z", Value::Int(index as i64)),
                arg("CG", "SX", Value::Int(1280)),
                arg("CG", "SY", Value::Int(720)),
                arg("CG", "E", Value::Int(1)),
            ],
        ));
    }
    Rc::new(std::cell::RefCell::new(state))
}

fn hd_paint(state: &Rc<std::cell::RefCell<GfxState>>, index: usize) {
    let mut gfx = state.borrow_mut();
    let id = || arg("CGACT", "ID", Value::Str(format!("L{index}").into_bytes()));
    for (set, inset) in [(0xff00_0000 | index as i64, 0), (0xff00_ff00, 10 + index as i64 * 10)] {
        gfx.on_event(&call(
            1,
            "CGACT",
            vec![
                id(),
                arg("CGACT", "RECTPAINT3", Value::Int(1)),
                arg("CGACT", "SET", Value::Int(set)),
                arg("CGACT", "X", Value::Int(inset)),
                arg("CGACT", "Y", Value::Int(inset)),
                arg("CGACT", "X2", Value::Int(1279 - inset)),
                arg("CGACT", "Y2", Value::Int(719 - inset)),
            ],
        ));
    }
}

#[test]
fn sink_resident_bytes_stay_under_the_surface_budget() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let layers = 24usize;
    let one = 1280 * 720 * 4;
    renderer.set_surface_budget(Some(one * 4));
    let cpu = hd_scene(layers);
    let gpu = hd_scene(layers);
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &gpu),
        "the wgpu renderer installs its command sink"
    );
    for index in 0..layers {
        hd_paint(&cpu, index);
        hd_paint(&gpu, index);
    }
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(
        stats.executed, 4,
        "four 720p versions fit the budget and the rest keep the cpu kernel"
    );
    assert!(
        stats.resident_bytes <= one * 4,
        "{} resident bytes",
        stats.resident_bytes
    );
    assert_eq!(stats.readback_failures, 0);
    for index in 0..layers {
        let path = normalize(format!("L{index}").as_bytes(), None, false).path;
        let cpu_pixels = cpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
        let gpu_pixels = gpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
        assert_eq!(cpu_pixels, gpu_pixels, "L{index}");
    }
}

#[test]
fn renderer_reset_releases_the_sink_command_textures() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu_state, _assets, keep) = scene();
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &gpu_state),
        "the wgpu renderer installs its command sink"
    );
    paint(&gpu_state);
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(stats.executed, 1);
    assert!(
        stats.resident_bytes > 0,
        "the painted version holds a command-time texture"
    );
    yu_render::driver::FrameRenderer::reset(&mut renderer);
    assert_eq!(
        renderer.surface_sink_stats().unwrap().resident_bytes,
        0,
        "reset releases the sink's command-time textures"
    );
    let (fresh_state, _fresh_assets, fresh_keep) = scene();
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &fresh_state),
        "the sink reinstalls after a reset"
    );
    paint(&fresh_state);
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(stats.executed, 1, "the reinstalled sink executes again");
    assert!(stats.resident_bytes > 0);
    drop((keep, fresh_keep, gpu_state, fresh_state));
}

#[test]
fn a_released_sink_reports_readbacks_instead_of_caching_transparent_pixels() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu_state, _assets, keep) = scene();
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &gpu_state),
        "the wgpu renderer installs its command sink"
    );
    paint(&gpu_state);
    let path = normalize(b"T", None, false).path;
    let surface = gpu_state.borrow().layer_surface(&path).expect("gpu version");
    drop((gpu_state, keep, renderer));
    let diag = surface.read_pixels().expect_err("the sink died with the renderer");
    assert_eq!(diag.code, "gpu.surface_sink.released");
    assert_eq!(
        surface.to_texture().rgba,
        vec![0; 4 * 4 * 4],
        "the infallible read falls back once"
    );
    assert!(surface.read_pixels().is_err(), "nothing cached the fallback");
}

fn wide_scene(layers: usize) -> (Rc<std::cell::RefCell<GfxState>>, Vec<Rc<Texture>>) {
    let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(1280, 720)));
    let assets = ResidentAssets::default();
    let mut keepalive = Vec::new();
    for index in 0..layers {
        let mut rgba = vec![0u8; 1280 * 720 * 4];
        rgba[..4].copy_from_slice(&[index as u8, 1, 2, 255]);
        let texture = Rc::new(Texture {
            width: 1280,
            height: 720,
            rgba,
        });
        assets.publish(Rc::from(format!("a{index}.png").as_bytes()), &texture);
        keepalive.push(texture);
    }
    state.set_resident_assets(assets);
    let gfx = Rc::new(std::cell::RefCell::new(state));
    for index in 0..layers {
        gfx.borrow_mut().on_event(&call(
            1,
            "CG",
            vec![
                arg("CG", "ID", Value::Str(format!("L{index}").into_bytes())),
                arg("CG", "FILE", Value::Str(format!("a{index}.png").into_bytes())),
                arg("CG", "Z", Value::Int(index as i64)),
            ],
        ));
    }
    (gfx, keepalive)
}

fn wide_paint(state: &Rc<std::cell::RefCell<GfxState>>, index: usize) {
    state.borrow_mut().on_event(&call(
        1,
        "CGACT",
        vec![
            arg("CGACT", "ID", Value::Str(format!("L{index}").into_bytes())),
            arg("CGACT", "RECTPAINT3", Value::Int(1)),
            arg("CGACT", "SET", Value::Int(0xff00_0000 | index as i64)),
            arg("CGACT", "X", Value::Int(10)),
            arg("CGACT", "Y", Value::Int(10)),
            arg("CGACT", "X2", Value::Int(1269)),
            arg("CGACT", "Y2", Value::Int(709)),
        ],
    ));
}

#[test]
fn sink_input_uploads_stay_within_budget() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, _gpu_keep) = wide_scene(40);
    let (cpu, _cpu_keep) = wide_scene(40);
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &gpu),
        "the wgpu renderer installs its command sink"
    );
    for index in 0..40 {
        wide_paint(&cpu, index);
        wide_paint(&gpu, index);
    }
    let stats = renderer.surface_sink_stats().unwrap();
    let one = 1280 * 720 * 4;
    let budget = 128 * 1024 * 1024;
    assert_eq!(stats.executed, 40, "every paint ran on the gpu sink");
    assert!(
        stats.input_bytes <= budget && stats.input_bytes >= budget - one,
        "uploads trim to the budget: {}",
        stats.input_bytes
    );
    assert!(
        stats.submits > 0,
        "trimming submits the pending encoder before it frees uploads"
    );
    for index in [0, 20, 39] {
        let path = normalize(format!("L{index}").as_bytes(), None, false).path;
        let cpu_pixels = cpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
        let gpu_pixels = gpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
        assert_eq!(cpu_pixels, gpu_pixels, "L{index}");
    }
    wide_paint(&gpu, 0);
    let path = normalize(b"L0", None, false).path;
    let gpu_pixels = gpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
    wide_paint(&cpu, 0);
    let cpu_pixels = cpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
    assert_eq!(cpu_pixels, gpu_pixels, "an evicted upload is read again on demand");
    assert_eq!(renderer.surface_sink_stats().unwrap().readback_failures, 0);
}

fn wide_merge(state: &Rc<std::cell::RefCell<GfxState>>) {
    state.borrow_mut().on_event(&call(
        1,
        "CGACT",
        vec![
            arg("CGACT", "ID", Value::Str(b"L0".to_vec())),
            arg("CGACT", "ID2", Value::Str(b"L1".to_vec())),
            arg("CGACT", "MERGE", Value::Int(1)),
        ],
    ));
}

#[test]
fn sink_input_uploads_live_for_one_tick_and_hot_sources_stay_cached() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, _gpu_keep) = wide_scene(2);
    let (cpu, _cpu_keep) = wide_scene(2);
    assert!(
        yu_render::driver::FrameRenderer::install_surface_sink(&mut renderer, &gpu),
        "the wgpu renderer installs its command sink"
    );
    let one = 1280 * 720 * 4;
    let frame = |start: bool, frame: u64| {
        let event = if start {
            VmEvent::FrameStart { frame }
        } else {
            VmEvent::FrameEnd { frame }
        };
        gpu.borrow_mut().on_event(&event);
        cpu.borrow_mut().on_event(&event);
    };
    let stats = |renderer: &yu_render::wgpu::WgpuRenderer| renderer.surface_sink_stats().unwrap();

    frame(true, 1);
    wide_merge(&gpu);
    wide_merge(&cpu);
    assert_eq!(
        stats(&renderer).input_bytes,
        2 * one,
        "both cpu-pixel sources are uploaded for the tick"
    );
    frame(false, 1);
    assert_eq!(
        stats(&renderer).input_bytes,
        2 * one,
        "sources used this tick stay for reuse"
    );

    frame(true, 2);
    wide_merge(&gpu);
    wide_merge(&cpu);
    assert_eq!(
        stats(&renderer).upload_bytes,
        (2 * one) as u64,
        "the hot upper source is not uploaded again; the gpu destination is resident"
    );
    frame(false, 2);
    assert_eq!(
        stats(&renderer).input_bytes,
        one,
        "the source this tick did not use is released at flush"
    );

    frame(true, 3);
    wide_paint(&gpu, 1);
    wide_paint(&cpu, 1);
    frame(false, 3);
    assert_eq!(
        stats(&renderer).input_bytes,
        0,
        "an upload lives until the end of the tick that last used it"
    );

    frame(true, 4);
    wide_merge(&gpu);
    wide_merge(&cpu);
    assert_eq!(
        stats(&renderer).upload_bytes,
        (3 * one) as u64,
        "a released source is uploaded again on demand"
    );
    frame(false, 4);
    let path = normalize(b"L1", None, false).path;
    let cpu_pixels = cpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
    let gpu_pixels = gpu.borrow().layer_surface(&path).unwrap().to_texture().rgba;
    assert_eq!(cpu_pixels, gpu_pixels, "the merged destination matches the cpu twin");
    assert_eq!(stats(&renderer).readback_failures, 0);
}

#[test]
fn resample_tables_are_per_axis() {
    let Some(mut renderer) = try_test_renderer() else {
        return;
    };
    let (gpu, assets, _keep) = scene();
    renderer.install_surface_sink(&gpu).unwrap();
    renderer.textures_mut().set_resident_assets(assets);
    let size = |frame: u64, layer: &str, sx: i64, sy: i64| {
        gpu.borrow_mut().on_event(&VmEvent::FrameStart { frame });
        gpu.borrow_mut().on_event(&call(
            frame,
            "CGACT",
            vec![
                arg("CGACT", "ID", Value::Str(layer.as_bytes().to_vec())),
                arg("CGACT", "SIZE", Value::Int(1)),
                arg("CGACT", "SX", Value::Int(sx)),
                arg("CGACT", "SY", Value::Int(sy)),
            ],
        ));
        gpu.borrow_mut().on_event(&VmEvent::FrameEnd { frame });
        let path = normalize(layer.as_bytes(), None, false).path;
        let held = gpu.borrow().surface_version(&path).unwrap();
        assert_eq!(held.read_pixels().unwrap().width as i64, sx);
    };
    let stats = |renderer: &mut yu_render::wgpu::WgpuRenderer| renderer.surface_sink_stats().unwrap();
    size(1, "T", 64, 64);
    let first = stats(&mut renderer);
    assert_eq!(first.resample_map_bytes, (64 + 64) * 8, "{first:?}");
    size(2, "T", 64, 64);
    let again = stats(&mut renderer);
    assert_eq!((again.pool_created, again.pool_reused), (2, 0), "{again:?}");
    size(5, "T", 128, 48);
    let wide = stats(&mut renderer);
    assert_eq!(wide.resample_map_bytes, (128 + 48) * 8, "{wide:?}");
    assert_eq!(wide.readback_failures, 0);
    assert_eq!(wide.cpu_fallbacks, 0, "no scale falls back: {wide:?}");
    assert_eq!(wide.cpu_fallbacks_by, [0; 5], "{wide:?}");
}

fn transition_scene() -> (Rc<std::cell::RefCell<GfxState>>, ResidentAssets, Vec<Rc<Texture>>) {
    let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(8, 8)));
    let assets = ResidentAssets::default();
    let from = Rc::new(Texture {
        width: 5,
        height: 3,
        rgba: (0..15)
            .flat_map(|i| [(i * 17) as u8, (255 - i * 9) as u8, (i * 5) as u8, (200 + i) as u8])
            .collect(),
    });
    let to = Rc::new(Texture {
        width: 4,
        height: 3,
        rgba: (0..12)
            .flat_map(|i| [(255 - i * 13) as u8, (i * 19) as u8, (128 + i * 3) as u8, 255])
            .collect(),
    });
    let mask = Rc::new(Texture {
        width: 5,
        height: 3,
        rgba: (0..15).flat_map(|i| [0, 0, (i * 18) as u8, 255]).collect(),
    });
    assets.publish(Rc::from(&b"from.png"[..]), &from);
    assets.publish(Rc::from(&b"to.png"[..]), &to);
    assets.publish(Rc::from(&b"mask.png"[..]), &mask);
    state.set_resident_assets(assets.clone());
    let arg = |cmd: &str, name: &str, v: Value| {
        ArgValue::new(
            table()
                .params(cmd)
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    let cg = |state: &mut GfxState, id: &str, file: &str, z: i64, sx: i64, sy: i64| {
        let mut args = vec![
            arg("CG", "ID", Value::Str(id.as_bytes().to_vec())),
            arg("CG", "FILE", Value::Str(file.as_bytes().to_vec())),
            arg("CG", "Z", Value::Int(z)),
        ];
        if sx > 0 {
            args.extend([arg("CG", "SX", Value::Int(sx)), arg("CG", "SY", Value::Int(sy))]);
        }
        state.on_event(&VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CG".into(),
            args,
            script: None,
            pc: None,
        });
    };
    cg(&mut state, "FROM", "from.png", 1, 0, 0);
    cg(&mut state, "TO", "to.png", 2, 0, 0);
    cg(&mut state, "MASK", "mask.png", 3, 0, 0);
    cg(&mut state, "OUT", "", 4, 5, 3);
    let out = normalize(b"OUT", None, false).path;
    Rc::make_mut(&mut state.nodes.get_mut(&out).expect("OUT").layer).fill = Some([10, 20, 30, 200]);
    (Rc::new(std::cell::RefCell::new(state)), assets, vec![from, to, mask])
}

fn transition(state: &Rc<std::cell::RefCell<GfxState>>, t2: bool, set: i64, set2: i64, xy: Option<(i64, i64)>) {
    let arg = |name: &str, v: Value| {
        ArgValue::new(
            table()
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    let mut args = vec![
        arg("ID", Value::Str(b"FROM".to_vec())),
        arg("ID2", Value::Str(b"TO".to_vec())),
    ];
    if t2 {
        args.push(arg("ID3", Value::Str(b"MASK".to_vec())));
        args.push(arg("ID4", Value::Str(b"OUT".to_vec())));
    } else {
        args.push(arg("ID3", Value::Str(b"OUT".to_vec())));
    }
    args.push(arg("SET", Value::Int(set)));
    if t2 {
        args.push(arg("SET2", Value::Int(set2)));
    }
    if let Some((x, y)) = xy {
        args.extend([arg("X", Value::Int(x)), arg("Y", Value::Int(y))]);
    }
    args.push(arg(if t2 { "TRANSITION2" } else { "TRANSITION" }, Value::Int(1)));
    state.borrow_mut().on_event(&VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args,
        script: None,
        pc: None,
    });
}

#[test]
fn gpu_sink_transitions_match_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    for (t2, set, set2, xy) in [
        (false, 0, 0, None),
        (false, 128, 0, None),
        (false, 200, 0, None),
        (false, 255, 0, None),
        (false, 128, 0, Some((1, 1))),
        (false, 77, 0, Some((-2, 0))),
        (true, 128, 256, Some((0, 0))),
        (true, 100, 200, Some((1, -1))),
        (true, 0, 200, Some((0, 0))),
        (true, 255, 200, Some((0, 0))),
    ] {
        let (cpu_state, _cpu_assets, cpu_keep) = transition_scene();
        let (gpu_state, _gpu_assets, gpu_keep) = transition_scene();
        assert!(yu_render::driver::FrameRenderer::install_surface_sink(
            &mut renderer,
            &gpu_state
        ));
        transition(&cpu_state, t2, set, set2, xy);
        transition(&gpu_state, t2, set, set2, xy);
        let out = normalize(b"OUT", None, false).path;
        let gpu_pixels = gpu_state.borrow().layer_surface(&out).unwrap().to_texture();
        let cpu_pixels = cpu_state.borrow().layer_surface(&out).unwrap().to_texture();
        assert_eq!(
            gpu_pixels.width, cpu_pixels.width,
            "t2={t2} set={set} set2={set2} xy={xy:?}"
        );
        assert_eq!(
            gpu_pixels.height, cpu_pixels.height,
            "t2={t2} set={set} set2={set2} xy={xy:?}"
        );
        assert_eq!(
            gpu_pixels.rgba, cpu_pixels.rgba,
            "t2={t2} set={set} set2={set2} xy={xy:?} matches the cpu kernel"
        );
        assert_eq!(
            gpu_state.borrow().layer(&out).map(|l| l.alpha_aware),
            cpu_state.borrow().layer(&out).map(|l| l.alpha_aware)
        );
        let stats = gpu_state.borrow().surface_stats();
        let transition = yu_gfx::SurfaceCommandKind::Transition.index();
        assert_eq!(
            stats.kind_gpu[transition], 1,
            "t2={t2} set={set} set2={set2} xy={xy:?} ran on the sink"
        );
        assert_eq!(
            stats.kind_kernel_ns[transition], 0,
            "t2={t2} set={set} set2={set2} xy={xy:?} skipped the kernel"
        );
        drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    }
}

fn copy_screen(state: &Rc<std::cell::RefCell<GfxState>>) {
    let arg = |name: &str, v: Value| {
        ArgValue::new(
            table()
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    state.borrow_mut().on_event(&VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args: vec![
            arg("ID", Value::Str(b":/W0/".to_vec())),
            arg("ID2", Value::Str(b"S".to_vec())),
            arg("COPY2", Value::Int(1)),
        ],
        script: None,
        pc: None,
    });
}

#[test]
fn gpu_sink_composes_a_frozen_screen_on_the_gpu() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let (cpu_state, _cpu_assets, cpu_keep) = scene();
    let (gpu_state, _gpu_assets, gpu_keep) = scene();
    assert!(yu_render::driver::FrameRenderer::install_surface_sink(
        &mut renderer,
        &gpu_state
    ));
    paint(&cpu_state);
    paint(&gpu_state);
    copy_screen(&cpu_state);
    let before = renderer.surface_sink_stats().expect("sink stats");
    copy_screen(&gpu_state);
    let after = renderer.surface_sink_stats().expect("sink stats");
    let s = normalize(b"S", None, false).path;
    let gpu_pixels = gpu_state.borrow().layer_surface(&s).unwrap().to_texture();
    let cpu_pixels = cpu_state.borrow().layer_surface(&s).unwrap().to_texture();
    assert_eq!((gpu_pixels.width, gpu_pixels.height), (4, 4));
    assert_eq!(
        gpu_pixels.rgba, cpu_pixels.rgba,
        "the frozen screen matches the cpu composite"
    );
    assert_eq!(
        after.composites.saturating_sub(before.composites),
        1,
        "the screen was composed on the sink"
    );
    assert_eq!(
        after.readbacks.saturating_sub(before.readbacks),
        0,
        "nothing was read back to compose it"
    );
    assert_eq!(renderer.pinned_groups(), 0, "no bind group outlives its texture");
    drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    assert_eq!(
        renderer.pinned_groups(),
        0,
        "the composite's groups retire with the scene"
    );
}

fn whole_repaint(state: &Rc<std::cell::RefCell<GfxState>>, set: i64) {
    let arg = |name: &str, v: Value| {
        ArgValue::new(
            table()
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8,
            v,
        )
    };
    state.borrow_mut().on_event(&VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args: vec![
            arg("ID", Value::Str(b"T".to_vec())),
            arg("RECTPAINT3", Value::Int(1)),
            arg("SET", Value::Int(set)),
        ],
        script: None,
        pc: None,
    });
}

#[test]
fn gpu_sink_whole_surface_repaint_matches_the_cpu_kernel() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    for set in [0x4080_1020u64 as i64, 0x7f80_40c0u64 as i64] {
        let (cpu_state, _cpu_assets, cpu_keep) = scene();
        let (gpu_state, _gpu_assets, gpu_keep) = scene();
        assert!(yu_render::driver::FrameRenderer::install_surface_sink(
            &mut renderer,
            &gpu_state
        ));
        whole_repaint(&cpu_state, set);
        whole_repaint(&gpu_state, set);
        let t = normalize(b"T", None, false).path;
        let gpu_pixels = gpu_state.borrow().layer_surface(&t).unwrap().to_texture();
        let cpu_pixels = cpu_state.borrow().layer_surface(&t).unwrap().to_texture();
        assert_eq!(gpu_pixels.rgba, cpu_pixels.rgba, "whole-surface RECTPAINT3 SET={set:x}");
        let stats = gpu_state.borrow().surface_stats();
        assert_eq!(
            stats.kind_gpu[yu_gfx::SurfaceCommandKind::Paint.index()],
            1,
            "SET={set:x} ran on the sink"
        );
        drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
    }
}

fn max_channel_delta(a: &[u8], b: &[u8]) -> u8 {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .map(|(p, q)| p.iter().zip(q).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0))
        .max()
        .unwrap_or(0)
}

fn fractional_scene() -> (Rc<std::cell::RefCell<GfxState>>, ResidentAssets, Vec<Rc<Texture>>) {
    let (state, assets, keep) = scene();
    let g = normalize(b"G", None, false).path;
    let u = normalize(b"G/U", None, false).path;
    let t = normalize(b"T", None, false).path;
    {
        let mut state = state.borrow_mut();
        state.create_group(&g);
        Rc::make_mut(&mut state.nodes.get_mut(&g).expect("G").layer).kind = yu_gfx::LayerKind::Group {
            size: Some(yu_gfx::SizeU32 { width: 4, height: 4 }),
        };
        state.invalidate_order(&g);
        state.create_image(&u, yu_gfx::TextureRef::Asset(std::sync::Arc::from(&b"u.png"[..])), None);
        let layer = Rc::make_mut(&mut state.nodes.get_mut(&u).expect("G/U").layer);
        layer.z = 2;
        layer.transform.x = 2.0;
        layer.transform.y = 1.0;
        layer.transform.affine.bx = 20000.0;
        layer.transform.affine.by = 20000.0;
        state.invalidate_order(&u);
        let layer = Rc::make_mut(&mut state.nodes.get_mut(&t).expect("T").layer);
        layer.transform.x = 1.5;
        layer.transform.y = 0.25;
        state.invalidate_order(&t);
    }
    (state, assets, keep)
}

#[test]
fn frozen_screen_matches_the_presented_frame_with_fractional_scaled_and_nested_layers() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let (gpu_state, _gpu_assets, gpu_keep) = fractional_scene();
    let (cpu_state, _cpu_assets, cpu_keep) = fractional_scene();

    copy_screen(&cpu_state);
    assert!(
        cpu_state
            .borrow()
            .diagnostics()
            .iter()
            .any(|diag| diag.detail.contains("was not frozen: child_not_executable")),
        "without a sink the cpu composite still refuses fractional positions: {:?}",
        cpu_state.borrow().diagnostics()
    );

    assert!(yu_render::driver::FrameRenderer::install_surface_sink(
        &mut renderer,
        &gpu_state
    ));
    let before = renderer.surface_sink_stats().expect("sink stats");
    copy_screen(&gpu_state);
    let after = renderer.surface_sink_stats().expect("sink stats");
    assert!(
        gpu_state.borrow().diagnostics().is_empty(),
        "the frame path froze the same screen: {:?}",
        gpu_state.borrow().diagnostics()
    );
    assert_eq!(after.composites.saturating_sub(before.composites), 1);
    assert_eq!(after.readbacks.saturating_sub(before.readbacks), 0);
    assert_eq!(
        after.cpu_fallbacks.saturating_sub(before.cpu_fallbacks),
        0,
        "the whole copy stayed on the sink"
    );
    let s = normalize(b"S", None, false).path;
    let frozen = gpu_state.borrow().layer_surface(&s).unwrap().to_texture();
    assert_eq!((frozen.width, frozen.height), (4, 4));

    let frame = gpu_state.borrow().frame();
    renderer
        .render_frame_streaming(&frame)
        .expect("presenting the same frame");
    let presented = renderer.read_screen_now().expect("screen read");
    assert_eq!((presented.width, presented.height), (4, 4));
    assert!(
        max_channel_delta(&frozen.rgba, &presented.rgba) <= 2,
        "frozen {:02x?} presented {:02x?}",
        frozen.rgba,
        presented.rgba
    );
    assert_eq!(renderer.pinned_groups(), 0);
    drop((cpu_keep, gpu_keep, cpu_state, gpu_state));
}

#[test]
fn painting_a_fill_layer_runs_on_the_gpu() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };
    let (cpu_state, _cpu_assets, cpu_keep) = scene();
    let (gpu_state, gpu_assets, gpu_keep) = scene();
    assert!(yu_render::driver::FrameRenderer::install_surface_sink(
        &mut renderer,
        &gpu_state
    ));
    renderer.textures_mut().set_resident_assets(gpu_assets);
    let fill = normalize(b"N", None, false).path;
    let empty_file = |state: &Rc<std::cell::RefCell<GfxState>>| {
        state.borrow_mut().on_event(&call(
            1,
            "CG",
            vec![
                arg("CG", "ID", Value::Str(b"N".to_vec())),
                arg("CG", "FILE", Value::Str(b"".to_vec())),
                arg("CG", "Z", Value::Int(1)),
            ],
        ));
    };
    let paint_fill = |state: &Rc<std::cell::RefCell<GfxState>>| {
        state.borrow_mut().on_event(&call(
            1,
            "CGACT",
            vec![
                arg("CGACT", "ID", Value::Str(b"N".to_vec())),
                arg("CGACT", "RECTPAINT3", Value::Int(1)),
                arg("CGACT", "SET", Value::Int(SET)),
                arg("CGACT", "X", Value::Int(1)),
                arg("CGACT", "Y", Value::Int(1)),
                arg("CGACT", "X2", Value::Int(2)),
                arg("CGACT", "Y2", Value::Int(2)),
            ],
        ));
    };
    for state in [&cpu_state, &gpu_state] {
        empty_file(state);
    }
    for state in [&cpu_state, &gpu_state] {
        paint_fill(state);
    }
    let held = gpu_state.borrow().surface_version(&fill).unwrap();
    let gpu_pixels = held.read_pixels().unwrap();
    let cpu_pixels = cpu_state.borrow().layer_surface(&fill).unwrap().to_texture();
    assert_eq!(
        (gpu_pixels.width, gpu_pixels.height),
        (cpu_pixels.width, cpu_pixels.height)
    );
    assert_eq!(
        gpu_pixels.rgba, cpu_pixels.rgba,
        "the gpu paint over the fill equals the cpu kernel"
    );
    eprintln!(
        "DBG audit after fill paint: {:?} memory={:?}",
        renderer.audit_bind_groups(),
        renderer.gpu_memory()
    );
    let stats = renderer.surface_sink_stats().unwrap();
    assert_eq!(stats.executed, 1, "{stats:?}");
    assert_eq!(
        stats.upload_bytes, 0,
        "a fill base is cleared, never uploaded: {stats:?}"
    );
    assert_eq!(stats.cpu_fallbacks, 0, "{stats:?}");
    assert_eq!(stats.readback_failures, 0, "{stats:?}");
    drop((cpu_keep, gpu_keep));
}
