#![cfg(feature = "backend-wgpu")]

use std::cell::RefCell;
use std::rc::Rc;

use yu_gfx::Pixels;
use yu_gfx::SurfaceCommandKind as CommandKind;
use yu_gfx::SurfaceOpClass as OpClass;
use yu_gfx::frame::Viewport;
use yu_gfx::path::normalize;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::surface::ResidentAssets;
use yu_gfx::surface::Texture;
use yu_model::event::ArgValue;
use yu_model::value::Value;
use yu_render::core::TextureStore;
use yu_render::driver::FrameRenderer;
use yu_render::wgpu::WgpuRenderer;
use yu_vfs::MemSource;

use crate::support::try_test_renderer_with;
use crate::surface_sink::arg;
use crate::surface_sink::call;
use crate::surface_sink::table;

const WIDTH: u32 = 5;
const HEIGHT: u32 = 3;

fn pattern(width: u32, height: u32, alpha_base: u8) -> Vec<u8> {
    (0..width * height)
        .flat_map(|i| {
            let i = i as u8;
            [
                i.wrapping_mul(7),
                255 - i.wrapping_mul(3),
                i.wrapping_mul(11),
                alpha_base + i % 48,
            ]
        })
        .collect()
}

fn sized_scene(upper: (u32, u32)) -> (Rc<RefCell<GfxState>>, Vec<Pixels>) {
    let mut state = GfxState::new(table(), GfxConfig::new(Viewport::new(WIDTH, HEIGHT)));
    let assets = ResidentAssets::default();
    let lower = Pixels::new(Texture {
        width: WIDTH,
        height: HEIGHT,
        rgba: pattern(WIDTH, HEIGHT, 160),
    });
    let top = Pixels::new(Texture {
        width: upper.0,
        height: upper.1,
        rgba: pattern(upper.0, upper.1, 200),
    });
    assets.publish(Rc::from(&b"parity-t.png"[..]), &lower);
    assets.publish(Rc::from(&b"parity-u.png"[..]), &top);
    state.assets.set_resident_assets(assets);
    for (id, file, z) in [("PT", "parity-t.png", 1), ("PU", "parity-u.png", 2)] {
        state.on_event(&call(
            1,
            "CG",
            vec![
                arg("CG", "ID", Value::Str(id.as_bytes().to_vec())),
                arg("CG", "FILE", Value::Str(file.as_bytes().to_vec())),
                arg("CG", "Z", Value::Int(z)),
            ],
        ));
    }
    (Rc::new(RefCell::new(state)), vec![lower, top])
}

fn args(pairs: &[(&str, Value)]) -> Vec<ArgValue> {
    pairs
        .iter()
        .map(|(name, value)| arg("CGACT", name, value.clone()))
        .collect()
}

fn s(text: &str) -> Value {
    Value::Str(text.as_bytes().to_vec())
}

fn i(value: i64) -> Value {
    Value::Int(value)
}

#[derive(Clone, Copy)]
struct Probe {
    kind: CommandKind,

    op: OpClass,
}

const REGION_PAINT: Probe = Probe {
    kind: CommandKind::Filter,
    op: OpClass::Filter,
};

const WHOLE_REPAINT: Probe = Probe {
    kind: CommandKind::Paint,
    op: OpClass::Repaint,
};

const MERGE: Probe = Probe {
    kind: CommandKind::Merge,
    op: OpClass::Merge,
};

const SCALE: Probe = Probe {
    kind: CommandKind::Scale,
    op: OpClass::Scale,
};

const SIZE4: Probe = Probe {
    kind: CommandKind::Scale,
    op: OpClass::Size4,
};

const ROTATION: Probe = Probe {
    kind: CommandKind::Rotation,
    op: OpClass::Rotation,
};

const TRANSFORM: Probe = Probe {
    kind: CommandKind::Transform,
    op: OpClass::Transform,
};

fn parity(renderer: &mut WgpuRenderer, label: &str, observed: &str, probe: Probe, pairs: &[(&str, Value)]) {
    let Probe { kind, op } = probe;
    let (cpu, _cpu_keep) = sized_scene((4, 2));
    let (gpu, _gpu_keep) = sized_scene((4, 2));
    assert!(FrameRenderer::install_surface_sink(renderer, &gpu), "{label}");
    let event = call(1, "CGACT", args(pairs));
    let before = gpu.borrow().surfaces.surface_stats();
    let sink_before = renderer.surface_sink_stats().unwrap();
    cpu.borrow_mut().on_event(&event);
    gpu.borrow_mut().on_event(&event);
    let after = gpu.borrow().surfaces.surface_stats();
    let sink_after = renderer.surface_sink_stats().unwrap();
    assert_eq!(
        after.kind_calls[kind.index()] - before.kind_calls[kind.index()],
        1,
        "{label}: the command published one version"
    );
    assert_eq!(
        after.kind_gpu[kind.index()] - before.kind_gpu[kind.index()],
        1,
        "{label}: the sink executed the command"
    );
    assert_eq!(
        after.kind_kernel_ns[kind.index()],
        0,
        "{label}: the cpu kernel never ran"
    );
    assert_eq!(after.op_calls[op.index()] - before.op_calls[op.index()], 1, "{label}");
    assert_eq!(after.op_gpu[op.index()] - before.op_gpu[op.index()], 1, "{label}");
    assert_eq!(sink_after.executed - sink_before.executed, 1, "{label}");
    assert_eq!(
        sink_after.cpu_fallbacks, sink_before.cpu_fallbacks,
        "{label}: no cpu fallback"
    );
    assert_eq!(
        sink_after.readbacks, sink_before.readbacks,
        "{label}: executing the command read nothing back"
    );
    let path = normalize(observed.as_bytes(), None, false).path;
    let gpu_pixels = gpu.borrow().layer_surface(&path).unwrap().to_texture();
    let cpu_pixels = cpu.borrow().layer_surface(&path).unwrap().to_texture();
    assert_eq!(
        (gpu_pixels.width, gpu_pixels.height),
        (cpu_pixels.width, cpu_pixels.height),
        "{label}"
    );
    assert_eq!(
        gpu_pixels.rgba, cpu_pixels.rgba,
        "{label}: gpu matches the cpu kernel byte for byte"
    );
    assert_eq!(
        renderer.surface_sink_stats().unwrap().readbacks,
        sink_before.readbacks + 1,
        "{label}: the compared pixels came from one gpu readback"
    );
}

#[test]
fn command_time_programs_execute_on_the_gpu_and_match_the_cpu_kernels() {
    let Some(mut renderer) = try_test_renderer_with(TextureStore::new(Box::new(MemSource::new()), Vec::new())) else {
        return;
    };

    parity(
        &mut renderer,
        "rectpaint3 in-canvas half-transparent region",
        "PT",
        REGION_PAINT,
        &[
            ("ID", s("PT")),
            ("RECTPAINT3", i(1)),
            ("SET", i(0x8000_0080)),
            ("X", i(1)),
            ("Y", i(1)),
            ("X2", i(3)),
            ("Y2", i(2)),
        ],
    );
    parity(
        &mut renderer,
        "rectpaint3 whole-surface color repaint",
        "PT",
        WHOLE_REPAINT,
        &[("ID", s("PT")), ("RECTPAINT3", i(1)), ("SET", i(0x8040_20ff))],
    );
    parity(
        &mut renderer,
        "rectpaint2 whole-surface alpha-only repaint",
        "PT",
        WHOLE_REPAINT,
        &[("ID", s("PT")), ("RECTPAINT2", i(1)), ("SET", i(0x80))],
    );

    parity(
        &mut renderer,
        "merge upper 4x2 at a negative offset",
        "PU",
        MERGE,
        &[
            ("ID", s("PT")),
            ("ID2", s("PU")),
            ("MERGE", i(1)),
            ("X", i(-1)),
            ("Y", i(1)),
        ],
    );
    parity(
        &mut renderer,
        "merge2 upper 4x2 at a negative offset",
        "PU",
        MERGE,
        &[
            ("ID", s("PT")),
            ("ID2", s("PU")),
            ("MERGE2", i(1)),
            ("X", i(-2)),
            ("Y", i(-1)),
        ],
    );
    parity(
        &mut renderer,
        "merge2 without offset",
        "PU",
        MERGE,
        &[("ID", s("PT")), ("ID2", s("PU")), ("MERGE2", i(1))],
    );

    parity(
        &mut renderer,
        "size nearest with a negative out-of-bounds region",
        "PT",
        SCALE,
        &[
            ("ID", s("PT")),
            ("SIZE", i(1)),
            ("SX", i(3)),
            ("SY", i(5)),
            ("X", i(-1)),
            ("Y", i(-1)),
            ("X2", i(6)),
            ("Y2", i(4)),
        ],
    );
    parity(
        &mut renderer,
        "size2 bilinear into an odd width",
        "PT",
        SCALE,
        &[("ID", s("PT")), ("SIZE2", i(1)), ("SX", i(7)), ("SY", i(2))],
    );
    parity(
        &mut renderer,
        "size2 bilinear with a cropped region",
        "PT",
        SCALE,
        &[
            ("ID", s("PT")),
            ("SIZE2", i(1)),
            ("SX", i(6)),
            ("SY", i(4)),
            ("X", i(0)),
            ("Y", i(1)),
            ("X2", i(2)),
            ("Y2", i(3)),
        ],
    );

    parity(
        &mut renderer,
        "size4 ratio-2 from 5x3",
        "PT",
        SIZE4,
        &[("ID", s("PT")), ("SIZE4", i(4)), ("SX", i(1)), ("SY", i(2))],
    );
    parity(
        &mut renderer,
        "size4 general with a negative region",
        "PT",
        SIZE4,
        &[
            ("ID", s("PT")),
            ("SIZE4", i(1)),
            ("SX", i(3)),
            ("SY", i(3)),
            ("X", i(-1)),
            ("Y", i(0)),
            ("X2", i(2)),
            ("Y2", i(2)),
        ],
    );
    parity(
        &mut renderer,
        "size4 general into an odd width",
        "PT",
        SIZE4,
        &[("ID", s("PT")), ("SIZE4", i(4)), ("SX", i(3)), ("SY", i(1))],
    );

    for degrees in [90, 45, 200, 1] {
        parity(
            &mut renderer,
            &format!("rotation {degrees} of a non-square surface"),
            "PT",
            ROTATION,
            &[("ID", s("PT")), ("ROTATION", i(1)), ("SET", i(degrees))],
        );
    }

    for action in ["HORIZONTAL", "VERTICAL", "REVERSE"] {
        parity(
            &mut renderer,
            &format!("{action} of an odd-width surface"),
            "PT",
            TRANSFORM,
            &[("ID", s("PT")), (action, i(1))],
        );
    }
}
