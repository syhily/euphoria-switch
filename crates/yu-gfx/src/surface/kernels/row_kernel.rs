use crate::BlendMode;
use crate::surface::kernels::BlendParams;
use crate::surface::kernels::KernelBuild;
use crate::surface::kernels::KernelPath;
use crate::surface::kernels::Stage;
use crate::surface::kernels::blend;
use crate::surface::kernels::cpu_kernel_mode;
use crate::surface::kernels::normal_opaque;
use crate::surface::kernels::normal_pixel_mmx_full;
use crate::surface::kernels::normal_pixel_mmx_part;
use crate::surface::kernels::normal_pixel_scalar;

#[derive(Clone, Debug)]
pub struct RowKernel {
    pub(super) mode: BlendMode,
    pub(super) layer_a: i32,
    pub(super) pixel_alpha: bool,
    pub(super) head: bool,
    pub(super) granularity: usize,
    pub(super) offset: usize,
    pub(super) remaining: usize,
    pub(super) stage: Stage,
    pub(super) pair_pixels_left: u8,
    pub(super) slot: usize,
    pub(super) carry: [[u32; 4]; 2],
    pub(super) build: KernelBuild,
    pub(super) mm3: [u32; 4],
}

impl RowKernel {
    pub fn new(mode: BlendMode, layer_a: i16, pixel_alpha: bool, dst_offset: usize, width: usize) -> Self {
        Self {
            mode,
            layer_a: i32::from(layer_a),
            pixel_alpha,
            head: cpu_kernel_mode(mode) == BlendMode::Normal,
            granularity: if cpu_kernel_mode(mode) == BlendMode::Multiply {
                4
            } else {
                8
            },
            offset: dst_offset,
            remaining: width * 4,
            stage: Stage::Head,
            pair_pixels_left: 0,
            slot: 0,
            carry: [[0; 4]; 2],
            build: KernelBuild::Game,
            mm3: [0; 4],
        }
    }

    pub fn with_build(mut self, build: KernelBuild) -> Self {
        self.build = build;
        self
    }

    pub fn with_mm3(mut self, mm3: [u32; 4]) -> Self {
        self.mm3 = mm3;
        self
    }

    pub fn mm3(&self) -> [u32; 4] {
        self.mm3
    }

    pub(super) fn uses_mm3(&self) -> bool {
        self.build == KernelBuild::Game
            && cpu_kernel_mode(self.mode) == BlendMode::Normal
            && self.pixel_alpha
            && self.layer_a >= 256
    }

    pub fn path(&self) -> KernelPath {
        match self.stage {
            Stage::Head => {
                if self.head && self.offset % 8 != 0 && self.remaining > 0 {
                    KernelPath::Scalar
                } else {
                    Stage::Pairs.path(self.remaining, self.pair_pixels_left, self.granularity)
                }
            }
            stage => stage.path(self.remaining, self.pair_pixels_left, self.granularity),
        }
    }

    pub(super) fn step(&mut self) -> KernelPath {
        let path = self.path();
        self.offset += 4;
        self.remaining = self.remaining.saturating_sub(4);
        let mut slot = 0;
        match (self.stage, path) {
            (Stage::Head, KernelPath::Scalar) => {}
            (Stage::Head, _) => self.stage = Stage::Pairs,
            _ => {}
        }
        match (self.stage, path) {
            (Stage::Pairs, KernelPath::Mmx) if self.granularity == 8 => {
                if self.pair_pixels_left == 0 {
                    self.pair_pixels_left = 1;
                } else {
                    self.pair_pixels_left = 0;
                    slot = 1;
                }
            }
            (Stage::Pairs, KernelPath::Scalar) => self.stage = Stage::Tail,
            _ => {}
        }
        self.slot = slot;
        path
    }

    pub fn blend(&mut self, dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
        let path = self.step();
        let slot = self.slot;
        let carry = if self.uses_mm3() && path == KernelPath::Mmx {
            &mut self.mm3
        } else {
            &mut self.carry[slot]
        };
        blend(BlendParams {
            dst,
            src,
            mode: self.mode,
            layer_a: self.layer_a,
            pixel_alpha: self.pixel_alpha,
            path,
            carry,
            build: self.build,
        })
    }

    pub fn blend_row(&mut self, dst: &mut [u8], src: &[u8]) {
        if self.layer_a <= 0 {
            return;
        }
        if cpu_kernel_mode(self.mode) != BlendMode::Normal || self.build != KernelBuild::Game {
            for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0.iter()) {
                let out = self.blend(*d, *s);
                d.copy_from_slice(&out);
            }
            return;
        }
        let a = self.layer_a;
        let full = a >= 256;
        if self.pixel_alpha && full {
            let pixels = dst.len() / 4;
            let head = usize::from(self.head && self.offset % 8 != 0) & usize::from(pixels > 0);
            let pairs = (pixels - head) & !1;
            let (dst, src) = (&mut *dst, src);
            if head == 1 {
                let out = normal_pixel_scalar(
                    [dst[0], dst[1], dst[2], dst[3]],
                    [src[0], src[1], src[2], src[3]],
                    full,
                    a,
                );
                dst[..4].copy_from_slice(&out);
            }
            let body = &mut dst[head * 4..(head + pairs) * 4];
            let body_src = &src[head * 4..(head + pairs) * 4];
            for (d, s) in body
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(body_src.as_chunks::<4>().0.iter())
            {
                let out = normal_pixel_mmx_full(*d, *s, &mut self.mm3);
                d.copy_from_slice(&out);
            }
            if pairs != pixels - head {
                let at = (head + pairs) * 4;
                let out = normal_pixel_scalar(
                    [dst[at], dst[at + 1], dst[at + 2], dst[at + 3]],
                    [src[at], src[at + 1], src[at + 2], src[at + 3]],
                    full,
                    a,
                );
                dst[at..at + 4].copy_from_slice(&out);
            }
            self.offset += 4 * pixels;
            self.remaining = 0;
            self.stage = Stage::Tail;
            return;
        }
        for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0.iter()) {
            let path = self.step();
            let dst: [u8; 4] = *d;
            let src: [u8; 4] = *s;
            let out = match (self.pixel_alpha, path) {
                (true, KernelPath::Mmx) => normal_pixel_mmx_part(dst, src, a),
                (true, KernelPath::Scalar) => normal_pixel_scalar(dst, src, full, a),
                (false, _) if full => src,
                (false, mmx) => normal_opaque(dst, src, a, mmx == KernelPath::Mmx),
            };
            d.copy_from_slice(&out);
        }
    }
}
