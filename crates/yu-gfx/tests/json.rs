use yu_gfx::frame::CompositorFrame;
use yu_gfx::frame::Viewport;
use yu_gfx::json::*;
use yu_gfx::layer::BlendMode;
use yu_gfx::layer::Layer;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::LayerKind;
use yu_gfx::layer::LayerStatus;
use yu_gfx::layer::TextureRef;
use yu_gfx::layer::Transform;

fn sample() -> CompositorFrame {
    let mut f = CompositorFrame::new(3, Viewport::new(800, 600));
    f.layers.push(std::sync::Arc::new(Layer {
        id: LayerId::new(b":/W0/ABC".to_vec()),
        seq: 1,
        z: 10,
        alpha: 256,
        pending_alpha: 0,
        pending_alpha_dirty: false,
        blend: BlendMode::Normal,
        visible: true,
        pending_visible: false,
        pending_visible_dirty: false,
        kind: LayerKind::Image { size: None },
        texture: TextureRef::Asset(b"cg/bg".to_vec()),
        display_rect: None,
        fill: None,
        parts: Vec::new(),
        transform: Transform::default(),
        mask: None,
        transition: None,
        clip: None,
        tex: 0,
        alpha_aware: false,
        movie: None,
        status: LayerStatus::Executable,
        texture_status: LayerStatus::Executable,
        param_status: LayerStatus::Executable,
        extra: Default::default(),
    }));
    f
}

#[test]
fn deterministic_two_runs() {
    let a = to_json(&sample());
    let b = to_json(&sample());
    assert_eq!(a, b);
    let c = to_display_json(&sample());
    let d = to_display_json(&sample());
    assert_eq!(c, d);
}

#[test]
fn blend_table_is_stable_and_has_19_modes() {
    let s = blend_table_json();
    assert_eq!(s, blend_table_json());
    assert!(s.matches("\"code\":").count() >= 19);
}

#[test]
fn float_format_is_valid_json_and_keeps_integer_values() {
    assert_eq!(fmt_f64(128.0), "128.0");
    assert_eq!(fmt_f64(0.0), "0.0");
    assert_eq!(fmt_f64(-0.0), "-0.0");
    assert_eq!(fmt_f64(1.5), "1.5");

    assert_eq!(fmt_f64(f64::NAN), "null");
    assert_eq!(fmt_f64(f64::INFINITY), "null");
    assert_eq!(fmt_f64(f64::NEG_INFINITY), "null");
    assert_eq!(fmt_f64(1e20), "1e20");
}
