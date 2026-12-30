#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ExactGpuParams {
    pub dst_w: u32,
    pub dst_h: u32,
    pub src_tex_w: u32,
    pub src_tex_h: u32,
    pub mask_tex_w: u32,
    pub mask_tex_h: u32,
    pub clip_x0: i32,
    pub clip_y0: i32,
    pub clip_w: u32,
    pub clip_h: u32,
    pub layer_a: i32,
    pub mode_code: u32,
    pub flags: u32,
    pub t: i32,
    pub ta: i32,
    pub pad0: u32,
    pub left: f32,
    pub top: f32,
    pub dest_w: f32,
    pub dest_h: f32,
    pub uv0: f32,
    pub uv1: f32,
    pub uv2: f32,
    pub uv3: f32,
}

const _: () = assert!(size_of::<ExactGpuParams>() == 96);
const TILE_WIDTH: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum ExactKernel {
    Pixels,
    Mask,
    Tiles,
    Rows,
    Seeds,
    Resolve,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExactCarry {
    Emulate,
    PerPixel,
}

impl ExactKernel {
    pub const ALL: [Self; 6] = [
        Self::Pixels,
        Self::Mask,
        Self::Tiles,
        Self::Rows,
        Self::Seeds,
        Self::Resolve,
    ];

    pub const fn entry(self) -> &'static str {
        match self {
            Self::Pixels => "exact_compose_main",
            Self::Mask => "exact_mask_main",
            Self::Tiles => "exact_tiles",
            Self::Rows => "exact_rows",
            Self::Seeds => "exact_seeds",
            Self::Resolve => "exact_resolve",
        }
    }
}

impl ExactGpuParams {
    pub fn as_bytes(&self) -> &[u8] {
        bytemuck::bytes_of(self)
    }

    pub fn prefix_bytes(width: u32, height: u32) -> u64 {
        (u64::from(width.div_ceil(TILE_WIDTH)) + 1) * u64::from(height) * 16
    }

    pub fn dispatch(&self, carry: ExactCarry, mut launch: impl FnMut(ExactKernel, u32, u32)) -> u64 {
        let pixel_alpha = self.flags & 1 != 0;
        let masked = self.flags & 2 != 0;
        let screen = !masked && !pixel_alpha && self.mode_code == 5 && self.layer_a >= 256;
        let normal_carry = self.mode_code == 0
            && if masked {
                !pixel_alpha && self.layer_a >> 8 == 1 && self.ta != 256
            } else {
                pixel_alpha && self.layer_a >= 256
            };
        let rows = self.clip_h.div_ceil(8);
        if (carry == ExactCarry::PerPixel && !masked) || (!screen && !normal_carry) {
            launch(
                if masked { ExactKernel::Mask } else { ExactKernel::Pixels },
                self.clip_w.div_ceil(8),
                rows,
            );
            return 1;
        }
        let tiles = self.clip_w.div_ceil(TILE_WIDTH).div_ceil(8);
        launch(ExactKernel::Tiles, tiles, rows);
        launch(ExactKernel::Rows, self.clip_h.div_ceil(64), 1);
        if !screen {
            launch(ExactKernel::Seeds, 1, 1);
        }
        launch(ExactKernel::Resolve, tiles, rows);
        if screen { 3 } else { 4 }
    }
}
