pub use yu_gfx::surface::noise::apply_diffusion;
pub use yu_gfx::surface::noise::apply_whirlpool;
use yu_render::core::Texture;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RasterAxis {
    Horizontal,
    Vertical,
    Both,
}

pub fn apply_raster(texture: &mut Texture, amplitude: i64, phase: i64, axis: RasterAxis) {
    let (sin_amp, cos_amp) = match axis {
        RasterAxis::Horizontal => (amplitude, 0),
        RasterAxis::Vertical => (0, amplitude),
        RasterAxis::Both => (amplitude, amplitude),
    };
    let out = yu_gfx::surface::cgact_filter::apply_cgact_filter_rgba(
        &texture.rgba,
        i64::from(texture.width),
        i64::from(texture.height),
        None,
        yu_gfx::surface::cgact_filter::CgactFilterOp::Raster {
            sin_amp,
            cos_amp,
            phase,
        },
    );
    texture.rgba = out.rgba;
}
