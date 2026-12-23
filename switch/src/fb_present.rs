use yu_render::core::Surface;

pub const OUT_WIDTH: u32 = 1280;
pub const OUT_HEIGHT: u32 = 720;

pub struct CursorSprite<'a> {
    pub rgba: &'a [u8],
    pub width: u32,
    pub height: u32,
    pub row_bytes: usize,
}

pub struct CursorDraw<'a> {
    pub sprite: CursorSprite<'a>,
    pub x: i64,
    pub y: i64,
    pub height_px: f32,
    pub hotspot: (f32, f32),
}

pub fn letterbox_rect(out_w: u32, out_h: u32, game_w: u32, game_h: u32) -> (u32, u32, u32, u32) {
    if out_w == 0 || out_h == 0 || game_w == 0 || game_h == 0 {
        return (0, 0, 0, 0);
    }
    let (w, h) = if u64::from(out_w) * u64::from(game_h) > u64::from(out_h) * u64::from(game_w) {
        (
            ((u64::from(out_h) * u64::from(game_w)) / u64::from(game_h)) as u32,
            out_h,
        )
    } else {
        (
            out_w,
            ((u64::from(out_w) * u64::from(game_h)) / u64::from(game_w)) as u32,
        )
    };
    ((out_w - w) / 2, (out_h - h) / 2, w, h)
}

pub fn blit_scene_and_cursor(
    buf: &mut [u8],
    stride: usize,
    out_w: u32,
    out_h: u32,
    surface: &Surface,
    cursor: Option<CursorDraw<'_>>,
) {
    if out_w == 0 || out_h == 0 || stride < out_w as usize * 4 {
        return;
    }
    let need = stride.saturating_mul(out_h as usize);
    if buf.len() < need {
        return;
    }
    for row in buf[..need].chunks_exact_mut(stride) {
        for px in row[..out_w as usize * 4].chunks_exact_mut(4) {
            px.copy_from_slice(&[0, 0, 0, 255]);
        }
    }
    let (vx, vy, vw, vh) = letterbox_rect(out_w, out_h, surface.width, surface.height);
    if vw > 0 && vh > 0 && surface.width > 0 && surface.height > 0 {
        let src_w = surface.width as usize;
        let src_h = surface.height as usize;
        let col_offsets: Vec<usize> = (0..vw as usize)
            .map(|dx| ((dx * src_w) / vw as usize).min(src_w - 1) * 4)
            .collect();
        for dy in 0..vh as usize {
            let sy = ((dy * src_h) / vh as usize).min(src_h - 1);
            let src_row = sy * src_w * 4;
            let dst_start = (vy as usize + dy) * stride + vx as usize * 4;
            let dst_row = &mut buf[dst_start..dst_start + vw as usize * 4];
            if src_w == vw as usize {
                dst_row.copy_from_slice(&surface.rgba[src_row..src_row + vw as usize * 4]);
            } else {
                for (dst_px, &col_off) in dst_row.chunks_exact_mut(4).zip(col_offsets.iter()) {
                    let si = src_row + col_off;
                    dst_px[0] = surface.rgba[si];
                    dst_px[1] = surface.rgba[si + 1];
                    dst_px[2] = surface.rgba[si + 2];
                    dst_px[3] = 255;
                }
            }
        }
    }
    if let Some(c) = cursor {
        let sprite = c.sprite;
        let height_px = c.height_px;
        let hotspot = c.hotspot;
        let scale = if sprite.height == 0 {
            1.0
        } else {
            height_px / sprite.height as f32
        };
        let (vx, vy, vw, vh) = letterbox_rect(out_w, out_h, surface.width, surface.height);
        let sx = if surface.width == 0 {
            c.x as f32
        } else {
            vx as f32 + c.x as f32 * vw as f32 / surface.width as f32
        };
        let sy = if surface.height == 0 {
            c.y as f32
        } else {
            vy as f32 + c.y as f32 * vh as f32 / surface.height as f32
        };
        let x0 = (sx - hotspot.0 * scale).round() as i64;
        let y0 = (sy - hotspot.1 * scale).round() as i64;
        let draw_w = (sprite.width as f32 * scale).max(1.0).round() as u32;
        let draw_h = height_px.max(1.0).round() as u32;
        for dy in 0..draw_h {
            let py = y0 + i64::from(dy);
            if py < 0 || py >= i64::from(out_h) || sprite.height == 0 {
                continue;
            }
            let src_y = (dy * sprite.height / draw_h).min(sprite.height - 1);
            for dx in 0..draw_w {
                let px = x0 + i64::from(dx);
                if px < 0 || px >= i64::from(out_w) || sprite.width == 0 {
                    continue;
                }
                let src_x = (dx * sprite.width / draw_w).min(sprite.width - 1);
                let si = (src_y as usize) * sprite.row_bytes + (src_x as usize) * 4;
                if si + 3 >= sprite.rgba.len() {
                    continue;
                }
                let sa = u32::from(sprite.rgba[si + 3]);
                if sa == 0 {
                    continue;
                }
                let di = (py as usize) * stride + (px as usize) * 4;
                let inv = 255 - sa;
                for c in 0..3 {
                    let sv = u32::from(sprite.rgba[si + c]);
                    let dv = u32::from(buf[di + c]);
                    buf[di + c] = ((sv * sa + dv * inv + 127) / 255) as u8;
                }
                buf[di + 3] = 255;
            }
        }
    }
}

#[cfg(target_os = "horizon")]
mod horizon {
    use core::ffi::c_void;

    use crate::fb_present::CursorDraw;
    use crate::fb_present::CursorSprite;
    use crate::fb_present::OUT_HEIGHT;
    use crate::fb_present::OUT_WIDTH;
    use crate::fb_present::Surface;
    use crate::fb_present::blit_scene_and_cursor;

    #[repr(C, align(8))]
    struct FbStorage([u8; 80]);

    const _: () = assert!(core::mem::size_of::<FbStorage>() == 80);

    unsafe extern "C" {
        fn nwindowGetDefault() -> *mut c_void;
        fn nwindowGetDimensions(win: *mut c_void, w: *mut u32, h: *mut u32) -> i32;
        fn framebufferCreate(fb: *mut c_void, win: *mut c_void, w: u32, h: u32, format: u32, num_fbs: u32) -> u32;
        fn framebufferMakeLinear(fb: *mut c_void) -> u32;
        fn framebufferClose(fb: *mut c_void);
        fn framebufferBegin(fb: *mut c_void, out_stride: *mut u32) -> *mut u8;
        fn framebufferEnd(fb: *mut c_void);
    }

    const PIXEL_FORMAT_RGBA_8888: u32 = 1;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum CursorKind {
        Arrow,
        Hand,
    }

    #[derive(Debug, Clone, Copy)]
    pub struct CursorOverlayArgs {
        pub kind: CursorKind,
        pub x: i64,
        pub y: i64,
        pub height_px: f32,
        pub hotspot: (f32, f32),
    }

    impl PartialEq for CursorOverlayArgs {
        fn eq(&self, other: &Self) -> bool {
            self.kind == other.kind
                && self.x == other.x
                && self.y == other.y
                && self.height_px.to_bits() == other.height_px.to_bits()
                && self.hotspot.0.to_bits() == other.hotspot.0.to_bits()
                && self.hotspot.1.to_bits() == other.hotspot.1.to_bits()
        }
    }

    fn load_cursor_bytes(raw: &[u8], w: u32, h: u32, padded: usize) -> BakedCursor {
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for row in raw.chunks(padded).take(h as usize) {
            out.extend_from_slice(&row[..(w as usize) * 4]);
        }
        BakedCursor {
            rgba: out,
            width: w,
            height: h,
            row_bytes: (w as usize) * 4,
        }
    }

    struct BakedCursor {
        pub rgba: Vec<u8>,
        pub width: u32,
        pub height: u32,
        pub row_bytes: usize,
    }

    pub struct FbPresenter {
        fb: FbStorage,
        arrow: BakedCursor,
        hand: BakedCursor,
        last_cursor: Option<Option<CursorOverlayArgs>>,
    }

    pub fn window_size() -> (u32, u32) {
        let mut w = OUT_WIDTH;
        let mut h = OUT_HEIGHT;
        // SAFETY: win from nwindowGetDefault is the live process singleton; w/h point to valid stack u32s.
        let rc = unsafe { nwindowGetDimensions(nwindowGetDefault(), &mut w, &mut h) };
        if rc == 0 && w > 0 && h > 0 {
            (w, h)
        } else {
            (OUT_WIDTH, OUT_HEIGHT)
        }
    }

    impl FbPresenter {
        pub fn new() -> Result<Self, String> {
            let mut fb = FbStorage([0u8; 80]);
            // SAFETY: returns libnx process singleton NWindow pointer or null.
            let win = unsafe { nwindowGetDefault() };
            if win.is_null() {
                return Err("nwindowGetDefault returned null".into());
            }
            // SAFETY: fb is 80-byte 8-aligned opaque storage matching C Framebuffer; fields are read/written only by
            // libnx.
            let rc = unsafe {
                framebufferCreate(
                    std::ptr::from_mut(&mut fb).cast::<c_void>(),
                    win,
                    OUT_WIDTH,
                    OUT_HEIGHT,
                    PIXEL_FORMAT_RGBA_8888,
                    2,
                )
            };
            if rc != 0 {
                return Err(format!("framebufferCreate failed: 0x{rc:08x}"));
            }
            // SAFETY: framebufferCreate initialized fb.
            let rc = unsafe { framebufferMakeLinear(std::ptr::from_mut(&mut fb).cast::<c_void>()) };
            if rc != 0 {
                // SAFETY: releases partially allocated Framebuffer resources.
                unsafe { framebufferClose(std::ptr::from_mut(&mut fb).cast::<c_void>()) };
                return Err(format!("framebufferMakeLinear failed: 0x{rc:08x}"));
            }
            Ok(Self {
                fb,
                last_cursor: None,
                arrow: load_cursor_bytes(
                    include_bytes!(concat!(env!("OUT_DIR"), "/arrow.rgba")),
                    crate::cursor_baked::ARROW_SRC_W,
                    crate::cursor_baked::ARROW_SRC_H,
                    crate::cursor_baked::ARROW_ROW_BYTES as usize,
                ),
                hand: load_cursor_bytes(
                    include_bytes!(concat!(env!("OUT_DIR"), "/hand.rgba")),
                    crate::cursor_baked::HAND_SRC_W,
                    crate::cursor_baked::HAND_SRC_H,
                    crate::cursor_baked::HAND_ROW_BYTES as usize,
                ),
            })
        }

        pub fn present(
            &mut self,
            surface: &Surface,
            cursor: Option<CursorOverlayArgs>,
            scene_changed: bool,
        ) -> Result<bool, String> {
            if !scene_changed && self.last_cursor.is_some() && self.last_cursor == Some(cursor) {
                return Ok(false);
            }
            let mut stride = 0u32;
            // SAFETY: self.fb is initialized; framebufferBegin returns a valid writable linear buffer of out_stride *
            // height bytes.
            let ptr = unsafe { framebufferBegin(std::ptr::from_mut(&mut self.fb).cast::<c_void>(), &mut stride) };
            if ptr.is_null() || stride == 0 {
                return Err(format!("framebufferBegin failed (ptr={ptr:p}, stride={stride})"));
            }
            // SAFETY: linear framebuffer has stride*height valid bytes.
            let buf = unsafe { core::slice::from_raw_parts_mut(ptr, (stride as usize) * OUT_HEIGHT as usize) };
            let cursor_arg = cursor.map(|c| {
                let p = if c.kind == CursorKind::Hand {
                    &self.hand
                } else {
                    &self.arrow
                };
                CursorDraw {
                    sprite: CursorSprite {
                        rgba: &p.rgba,
                        width: p.width,
                        height: p.height,
                        row_bytes: p.row_bytes,
                    },
                    x: c.x,
                    y: c.y,
                    height_px: c.height_px,
                    hotspot: c.hotspot,
                }
            });
            blit_scene_and_cursor(buf, stride as usize, OUT_WIDTH, OUT_HEIGHT, surface, cursor_arg);
            // SAFETY: pairs with framebufferBegin to flush and queue the image to the default NWindow.
            unsafe { framebufferEnd(std::ptr::from_mut(&mut self.fb).cast::<c_void>()) };
            self.last_cursor = Some(cursor);
            Ok(true)
        }
    }

    impl Drop for FbPresenter {
        fn drop(&mut self) {
            // SAFETY: self.fb was initialized by framebufferCreate and is closed exactly once here.
            unsafe { framebufferClose(std::ptr::from_mut(&mut self.fb).cast::<c_void>()) };
        }
    }
}

#[cfg(target_os = "horizon")]
pub use horizon::CursorKind;
#[cfg(target_os = "horizon")]
pub use horizon::CursorOverlayArgs;
#[cfg(target_os = "horizon")]
pub use horizon::FbPresenter;
#[cfg(target_os = "horizon")]
pub use horizon::window_size;
