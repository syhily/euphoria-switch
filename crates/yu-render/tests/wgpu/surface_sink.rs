mod budget;
mod copy;
mod filter;
mod lifecycle;
mod paint;
mod readback;
mod scale;
mod text;
mod transition;

use std::rc::Rc;

use yu_gfx::Pixels;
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

fn scene() -> (Rc<std::cell::RefCell<GfxState>>, ResidentAssets, Vec<Pixels>) {
    let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(4, 4)));
    let assets = ResidentAssets::default();
    let texture = Pixels::new_as(
        Texture {
            width: 4,
            height: 4,
            rgba: pattern(),
        },
        yu_gfx::HoldKind::LiveSurface,
    );
    let upper = Pixels::new_as(
        Texture {
            width: 4,
            height: 4,
            rgba: (0..16).flat_map(|i| [255 - i * 7, i * 11, 255 - i * 13, 255]).collect(),
        },
        yu_gfx::HoldKind::LiveSurface,
    );
    assets.publish(Rc::from(&b"t.png"[..]), &texture);
    assets.publish(Rc::from(&b"u.png"[..]), &upper);
    state.assets.set_resident_assets(assets.clone());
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

fn add_misans(mut composer: yu_render::driver::TextComposerRef<'_>) {
    let font = std::sync::Arc::new(yu_test_support::repo_bytes!("/localization/fonts/MiSans.ttf").to_vec());
    let source = yu_font::FontSource::from_bytes((*font).clone()).unwrap();
    let family = source.catalog()[0].name.clone();
    composer.add_font_bytes(&[font]);
    composer.set_default_font(Some(family));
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

fn wide_scene(layers: usize) -> (Rc<std::cell::RefCell<GfxState>>, Vec<Pixels>) {
    let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(1280, 720)));
    let assets = ResidentAssets::default();
    let mut keepalive = Vec::new();
    for index in 0..layers {
        let mut rgba = vec![0u8; 1280 * 720 * 4];
        rgba[..4].copy_from_slice(&[index as u8, 1, 2, 255]);
        let texture = Pixels::new_as(
            Texture {
                width: 1280,
                height: 720,
                rgba,
            },
            yu_gfx::HoldKind::LiveSurface,
        );
        assets.publish(Rc::from(format!("a{index}.png").as_bytes()), &texture);
        keepalive.push(texture);
    }
    state.assets.set_resident_assets(assets);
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

fn transition_scene() -> (Rc<std::cell::RefCell<GfxState>>, ResidentAssets, Vec<Pixels>) {
    let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(8, 8)));
    let assets = ResidentAssets::default();
    let from = Pixels::new(Texture {
        width: 5,
        height: 3,
        rgba: (0..15)
            .flat_map(|i| [(i * 17) as u8, (255 - i * 9) as u8, (i * 5) as u8, (200 + i) as u8])
            .collect(),
    });
    let to = Pixels::new(Texture {
        width: 4,
        height: 3,
        rgba: (0..12)
            .flat_map(|i| [(255 - i * 13) as u8, (i * 19) as u8, (128 + i * 3) as u8, 255])
            .collect(),
    });
    let mask = Pixels::new(Texture {
        width: 5,
        height: 3,
        rgba: (0..15).flat_map(|i| [0, 0, (i * 18) as u8, 255]).collect(),
    });
    assets.publish(Rc::from(&b"from.png"[..]), &from);
    assets.publish(Rc::from(&b"to.png"[..]), &to);
    assets.publish(Rc::from(&b"mask.png"[..]), &mask);
    state.assets.set_resident_assets(assets.clone());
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
    Rc::make_mut(&mut state.tree.nodes.get_mut(&out).expect("OUT").layer).fill = Some([10, 20, 30, 200]);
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

fn max_channel_delta(a: &[u8], b: &[u8]) -> u8 {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .map(|(p, q)| p.iter().zip(q).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0))
        .max()
        .unwrap_or(0)
}

fn fractional_scene() -> (Rc<std::cell::RefCell<GfxState>>, ResidentAssets, Vec<Pixels>) {
    let (state, assets, keep) = scene();
    let g = normalize(b"G", None, false).path;
    let u = normalize(b"G/U", None, false).path;
    let t = normalize(b"T", None, false).path;
    {
        let mut state = state.borrow_mut();
        state.create_group(&g);
        Rc::make_mut(&mut state.tree.nodes.get_mut(&g).expect("G").layer).kind = yu_gfx::LayerKind::Group {
            size: Some(yu_gfx::SizeU32 { width: 4, height: 4 }),
        };
        state.tree.invalidate_order(&g);
        state.create_image(&u, yu_gfx::TextureRef::Asset(std::sync::Arc::from(&b"u.png"[..])), None);
        let layer = Rc::make_mut(&mut state.tree.nodes.get_mut(&u).expect("G/U").layer);
        layer.z = 2;
        layer.transform.x = 2.0;
        layer.transform.y = 1.0;
        layer.transform.affine.bx = 20000.0;
        layer.transform.affine.by = 20000.0;
        state.tree.invalidate_order(&u);
        let layer = Rc::make_mut(&mut state.tree.nodes.get_mut(&t).expect("T").layer);
        layer.transform.x = 1.5;
        layer.transform.y = 0.25;
        state.tree.invalidate_order(&t);
    }
    (state, assets, keep)
}
