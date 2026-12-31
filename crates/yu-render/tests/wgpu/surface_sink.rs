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

use crate::support::try_test_renderer_with;

const SET: i64 = 0xff00_00ff;

fn table() -> ParamTable {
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
                command("CG", &["ID", "FILE", "Z"]),
                command(
                    "CGACT",
                    &["ID", "SET", "X", "Y", "X2", "Y2", "RECTPAINT2", "RECTPAINT3"],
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
    assets.publish(Rc::from(&b"t.png"[..]), &texture);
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
    (Rc::new(std::cell::RefCell::new(state)), assets, vec![texture])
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
    assert!(
        cpu_renderer.render_phases().transfer.upload_bytes >= 64,
        "the cpu path uploads the painted pixels"
    );

    renderer.textures_mut().set_resident_assets(gpu_assets);
    let gpu_frame = renderer.render_frame(&gpu_state.borrow().frame()).unwrap();
    assert_eq!(
        renderer.render_phases().transfer.upload_bytes,
        0,
        "present adopted the gpu texture instead of uploading"
    );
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
