use yu_gfx::BlendMode;
pub fn stage_reduce(src: [u8; 4], _layer: f64, a: f64, mode: BlendMode) -> (f64, f64, f64) {
    let tex = |i: usize| f64::from(src[i]) / 255.0;

    match mode.engine_effective() {
        BlendMode::Normal | BlendMode::Add => (tex(0), tex(1), tex(2)),
        BlendMode::Multiply | BlendMode::Darken => {
            (tex(0) * a + (1.0 - a), tex(1) * a + (1.0 - a), tex(2) * a + (1.0 - a))
        }
        _ => (tex(0) * a, tex(1) * a, tex(2) * a),
    }
}
