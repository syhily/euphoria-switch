use yu_gfx::surface::engine_row::MaskedRowParams;
use yu_gfx::surface::engine_row::MaskedRowStream;
use yu_gfx::surface::engine_row::UnmaskedRowParams;
use yu_gfx::surface::engine_row::UnmaskedRowStream;
use yu_gfx::surface::kernels::KernelBuild;
use yu_render::core::exact::ExactGpuParams;

pub const WIDTH: u32 = 98;
pub const HEIGHT: u32 = 9;
pub const PIXELS: usize = (WIDTH * HEIGHT) as usize;

pub struct ProbeVector {
    pub name: &'static str,
    pub params: ExactGpuParams,
    pub src: Vec<u8>,
    pub dst: Vec<u8>,
    pub mask: Vec<u8>,
    pub expected: Vec<u8>,
}

pub fn vectors() -> impl Iterator<Item = ProbeVector> {
    [
        ("copy", 0, 0, 256),
        ("lookup", 9, 0, 160),
        ("mask", 0, 2, 128),
        ("mask-carry", 0, 2, 256),
        ("alpha-carry", 0, 1, 256),
        ("screen", 5, 0, 256),
    ]
    .into_iter()
    .map(|(name, mode_code, flags, layer_a)| {
        let params = ExactGpuParams {
            dst_w: WIDTH,
            dst_h: HEIGHT,
            src_tex_w: WIDTH,
            src_tex_h: HEIGHT,
            mask_tex_w: WIDTH,
            mask_tex_h: HEIGHT,
            clip_w: WIDTH,
            clip_h: HEIGHT,
            dest_w: WIDTH as f32,
            dest_h: HEIGHT as f32,
            uv2: 1.0,
            uv3: 1.0,
            layer_a,
            mode_code,
            flags: 512 | flags,
            t: 128,
            ta: 2,
            ..Default::default()
        };
        let mut src = Vec::with_capacity(PIXELS * 4);
        let mut dst = Vec::with_capacity(PIXELS * 4);
        let mut mask = Vec::with_capacity(PIXELS * 4);
        for i in 0..PIXELS {
            let x = i as u8;
            src.extend_from_slice(&[85, x.wrapping_mul(17), x, x.wrapping_mul(41)]);
            dst.extend_from_slice(&[if i == 0 { 87 } else { 85 }, 255 - x, x.wrapping_mul(73), 255]);
            mask.extend_from_slice(&[2, x, 255 - x, 255]);
        }
        let mut expected = dst.clone();
        let mut plain = UnmaskedRowStream::new(UnmaskedRowParams {
            mode_code: mode_code as u8,
            job67: flags & 1 != 0,
            layer_a,
            build: KernelBuild::Game,
        });
        let mut masked = MaskedRowStream::new(MaskedRowParams::new(
            params.t,
            params.ta,
            layer_a,
            false,
            mode_code as u8,
        ));
        let pitch = WIDTH as usize * 4;
        for (y, row) in expected.chunks_exact_mut(pitch).enumerate() {
            let region = y * pitch..(y + 1) * pitch;
            if flags & 2 != 0 {
                masked.blend_row(row, &src[region.clone()], &mask[region]);
            } else {
                plain.blend_row(row, &src[region], y * pitch);
            }
        }
        ProbeVector {
            name,
            params,
            src,
            dst,
            mask,
            expected,
        }
    })
}
