mod affine;
mod blend;
mod campaign;
mod exhaustive;
mod merge;
mod region;
mod soak;
mod text;
mod transition;
mod vm_text;

use super::*;
use yu_render::core::RenderReport;
use yu_render::wgpu::WgpuRenderer;

const SIZES: [(usize, usize); 3] = [(3, 3), (4, 4), (7, 5)];
const NAMES: [&[u8]; 4] = [b"A", b"B", b"C", b"D"];
type Rect = [i64; 4];

#[derive(Clone, Copy, Debug)]
enum Change {
    H,
    V,
    Invert,
    Paint(u8, u32, Option<Rect>),
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Create(usize),
    Canvas(usize, (usize, usize)),
    Text(usize, u8, i64, i64),
    PageClear(usize),
    GroupText(u8),
    GroupBitmap,
    TransitionMask(u32),
    Transition(bool, i64, i64),
    GroupTransition(bool, i64, i64),
    BitmapAtlas(u32),
    ColdBitmapAtlas(u32),
    ColdCellCopy(usize, bool, Rect),
    ColdFullCopy(usize, bool),
    BitmapTint(u32),
    CellTint(usize, u32),
    CellDraw(usize, usize, bool, i64, i64),
    BitmapDraw(usize, i64, i64, bool),
    BitmapEnd,
    Child(usize, i64, i64, i64, bool),
    Tint(usize, u32),
    GroupCopy(usize, bool, Option<Rect>),
    Picture {
        screen: bool,
        rgb: u32,
        x: i64,
        y: i64,
        z: i64,
    },
    NestedImage(bool, u32, i64, i64),
    PlaceGroup(bool, i64, i64, i64, bool),
    AffinePicture(bool, i64, i64),
    GroupAlpha(bool, i64),
    Mode(bool, i64),
    DropNested,
    FreezePicture(bool, Option<Rect>),
    ShowPicture(bool, bool),
    TintPicture(bool, u32),
    ScreenTile(i64, i64),
    ScreenCopy(bool),
    ScreenCopyRegion(bool, Rect),
    DropGroup,
    End(usize),
    Show(usize, bool),
    Alpha(usize, i64),
    Merge(usize, usize, bool, i64, i64),
    Mask(usize, usize),
    Copy(usize, usize, bool, Option<Rect>),
    Modify(usize, Change),
    Priority(usize, u8),
    Rotate(usize, i64),
    Scale(usize, (usize, usize), bool, Option<Rect>),
    Scale4(usize, (usize, usize), Option<Rect>),
    ScaleTo(usize, usize, (usize, usize), bool, Option<Rect>),
    Swap(usize, usize),
    Render,
}

use Change::*;
use Step::*;

fn fixture(w: usize, h: usize, seed: u64, index: usize) -> Vec<u8> {
    let salt = (seed as u8).wrapping_add(index as u8 * 53);
    (0..w * h)
        .flat_map(|i| {
            let n = i as u8;
            [
                n.wrapping_mul(31) ^ salt,
                n.wrapping_mul(17) ^ 0xb5,
                n.wrapping_mul(77) ^ 0x38,
                n.wrapping_mul(13),
            ]
        })
        .collect()
}

fn bitmap_fixture(rgb: u32) -> [[u8; 4]; 4] {
    let [_, r, g, b] = rgb.to_be_bytes();
    [
        [r, g, b, 255],
        [b, r, g, 0],
        [g, b, r, 128],
        [!r, !g, !b, 255],
    ]
}

fn decoded_bitmap_fixture(rgb: u32) -> [[u8; 4]; 4] {
    let mut pixels = bitmap_fixture(rgb);
    for pixel in &mut pixels {
        if pixel[3] == 0 {
            pixel[..3].copy_from_slice(&[128; 3]);
        }
    }
    pixels
}

fn clamp_region([x, y, x2, y2]: Rect, w: usize, h: usize) -> Rect {
    let max_x = w as i64 - 1;
    let max_y = h as i64 - 1;
    [
        x.clamp(0, max_x),
        y.clamp(0, max_y),
        x2.clamp(0, max_x),
        y2.clamp(0, max_y),
    ]
}

fn reference_tint(pixels: &mut [u8], gain: u32) {
    for pixel in pixels.chunks_exact_mut(4) {
        for c in 0..3 {
            let v = ((gain >> (16 - 8 * c)) & 255) as i32;
            let x = i32::from(pixel[c]);
            let hi = (v - 128).max(0);
            let lo = (128 - v).max(0);
            let delta = (((255 - x) * hi) >> 7) - ((x * lo) >> 7);
            pixel[c] = ((x + delta) & 0xff) as u8;
        }
    }
}

fn reference_size4(
    input: &[u8],
    (w, h): (usize, usize),
    (dw, dh): (usize, usize),
    region: Option<Rect>,
) -> Option<Vec<u8>> {
    if dw > w {
        return None;
    }
    let ratio = w / dw;
    let [left, top, _, _] = region.unwrap_or([0, 0, w as i64 - 1, h as i64 - 1]);
    let texel = |x: i64, y: i64| -> [u8; 4] {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return [0; 4];
        }
        let at = (y as usize * w + x as usize) * 4;
        [input[at], input[at + 1], input[at + 2], input[at + 3]]
    };
    let mut out = Vec::with_capacity(dw * dh * 4);
    for y in 0..dh {
        for x in 0..dw {
            let (sx, sy) = (
                left + x as i64 * ratio as i64,
                top + y as i64 * ratio as i64,
            );
            let mut pixel = [0; 4];
            if ratio == 1 {
                pixel = texel(sx, sy);
            } else if ratio == 2 {
                let a = texel(sx, sy);
                let b = texel(sx, sy + 1);
                let c = texel(sx + 1, sy);
                let d = texel(sx + 1, sy + 1);
                for channel in 0..4 {
                    let left = (u32::from(a[channel]) + u32::from(b[channel]) + 1) / 2;
                    let right = (u32::from(c[channel]) + u32::from(d[channel]) + 1) / 2;
                    pixel[channel] = ((left + right + 1) / 2) as u8;
                }
            } else {
                for channel in 0..4 {
                    let mut sum = 0i16;
                    for row in 0..ratio {
                        for column in 0..ratio {
                            let p = texel(sx + column as i64, sy + row as i64);
                            sum = sum.wrapping_add(i16::from(p[channel]));
                        }
                    }
                    pixel[channel] = (sum as i32 / (ratio * ratio) as i32) as u8;
                }
            }
            out.extend_from_slice(&pixel);
        }
    }
    Some(out)
}

fn reference_scale(
    input: &[u8],
    (w, h): (usize, usize),
    (dw, dh): (usize, usize),
    linear: bool,
    region: Option<Rect>,
) -> Vec<u8> {
    let [x, y, x2, y2] = region.unwrap_or([0, 0, w as i64 - 1, h as i64 - 1]);
    if linear {
        let axis = |start: i64, end: i64, dst: usize, pos: usize| {
            let rx = (end - start) * 100;
            let output = dst as i64 * 100;
            let den = if output == 100 { 100 } else { output - 100 };
            let fraction = (start * 100 % 100) * 256 / 100;
            let (a, b) = if output < rx {
                (fraction, 0)
            } else {
                (0, fraction)
            };
            let mapped = rx * (pos as i64 * 256 + a) / den + b;
            (start + (mapped >> 8), mapped & 255)
        };
        let texel = |x: i64, y: i64| -> [u64; 4] {
            if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                return [0; 4];
            }
            let at = (y as usize * w + x as usize) * 4;
            std::array::from_fn(|c| u64::from(input[at + c]))
        };
        let mut out = Vec::with_capacity(dw * dh * 4);
        for dy in 0..dh {
            let (iy, fy) = axis(y, y2, dh, dy);
            for dx in 0..dw {
                let (ix, fx) = axis(x, x2, dw, dx);
                let a = texel(ix, iy);
                let b = texel(ix + 1, iy);
                let c = texel(ix, iy + 1);
                let d = texel(ix + 1, iy + 1);
                for channel in 0..4 {
                    let top =
                        a[channel] * u64::from(256 - fx as u32) + b[channel] * u64::from(fx as u32);
                    let bottom =
                        c[channel] * u64::from(256 - fx as u32) + d[channel] * u64::from(fx as u32);
                    out.push(
                        (top * u64::from(256 - fy as u32) / 65536
                            + bottom * u64::from(fy as u32) / 65536) as u8,
                    );
                }
            }
        }
        return out;
    }
    let step_x = (((x2 - x + 1).max(1)) << 16) / dw as i64;
    let step_y = (((y2 - y + 1).max(1)) << 16) / dh as i64;
    let texel = |x: i64, y: i64| -> [u8; 4] {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return [0; 4];
        }
        let at = (y as usize * w + x as usize) * 4;
        [input[at], input[at + 1], input[at + 2], input[at + 3]]
    };
    let mut out = Vec::with_capacity(dw * dh * 4);
    for dy in 0..dh {
        let sy = y + ((dy as i64 * step_y) >> 16);
        for dx in 0..dw {
            let sx = x + ((dx as i64 * step_x) >> 16);
            out.extend_from_slice(&texel(sx, sy));
        }
    }
    out
}

#[derive(Clone, Copy, Debug)]
struct PanelChild {
    x: i64,
    y: i64,
    z: i64,
    nested: bool,
    alpha_aware: bool,
    visible: bool,
    size: (usize, usize),
    pixels: Option<[[u8; 4]; 4]>,
}

// This model owns flat byte arrays. It never reads engine frame, texture or operation types.
#[derive(Clone)]
struct Model {
    w: usize,
    h: usize,
    asset_seeds: [u64; 4],
    layers: [Option<Vec<u8>>; 4],
    sizes: [(usize, usize); 4],
    scale_bases: [Option<(Vec<u8>, (usize, usize))>; 4],
    visible: [bool; 4],
    pending_visible: [bool; 4],
    pending_visible_dirty: [bool; 4],
    alpha: [i64; 4],
    pending_alpha: [i64; 4],
    pending_alpha_dirty: [bool; 4],
    children: [Option<PanelChild>; 2],
    tile: Option<(i64, i64)>,
    nested: Option<(bool, [[u8; 4]; 4])>,
    scale: (i64, i64),
    linear: bool,
    group_alpha: i64,
    mode: i64,
    cropped: bool,
    transition: Option<(i64, i64)>,
    mask: Option<[[u8; 4]; 4]>,
    screen_group: Option<PanelChild>,
    /// Screen-layer facts a screen COPY's composition needs, mirroring the layer fields the
    /// command path keeps: Z, creation order (same-Z layers draw in it), position, the
    /// transparency flag (`img+0x7e`) and the loaded file's alpha channel (None once the
    /// layer shows a frozen snapshot).
    z: [i64; 4],
    created: [u64; 4],
    pos: [(i64, i64); 4],
    alpha_aware: [bool; 4],
    asset_alpha: [Option<bool>; 4],
    clock: u64,
    group_created: u64,
    bitmap: Option<[[u8; 4]; 4]>,
    pending_bitmap: Option<u32>,
    tinted: bool,
}

impl Model {
    fn new((w, h): (usize, usize), seed: u64) -> Self {
        Self {
            w,
            h,
            asset_seeds: [seed; 4],
            layers: Default::default(),
            sizes: [(w, h); 4],
            scale_bases: Default::default(),
            visible: [true; 4],
            pending_visible: [false; 4],
            pending_visible_dirty: [false; 4],
            alpha: [256; 4],
            pending_alpha: [0; 4],
            pending_alpha_dirty: [false; 4],
            children: [None; 2],
            tile: None,
            nested: None,
            scale: (1, 1),
            linear: false,
            group_alpha: 256,
            mode: 0,
            cropped: false,
            transition: None,
            mask: None,
            screen_group: None,
            z: [0; 4],
            created: [0; 4],
            pos: [(0, 0); 4],
            alpha_aware: [false; 4],
            asset_alpha: [None; 4],
            clock: 0,
            group_created: 0,
            bitmap: None,
            pending_bitmap: None,
            tinted: false,
        }
    }

    fn flush_ea(&mut self) {
        for i in 0..4 {
            if self.pending_visible_dirty[i] {
                self.visible[i] = self.pending_visible[i];
                self.pending_visible_dirty[i] = false;
            }
            if self.pending_alpha_dirty[i] {
                self.alpha[i] = self.pending_alpha[i];
                self.pending_alpha_dirty[i] = false;
            }
        }
    }

    fn execute(&mut self, step: Step) -> Option<()> {
        let (w, h) = (self.w, self.h);
        if matches!(step, GroupCopy(..) | ScreenCopy(_) | ScreenCopyRegion(..)) {
            self.flush_ea();
        }
        match step {
            ColdBitmapAtlas(rgb) => {
                self.pending_bitmap = Some(rgb);
                self.bitmap = None;
                self.tinted = false;
            }
            ColdFullCopy(i, attrs) => self.execute(ColdCellCopy(i, attrs, [0, 0, 1, 1]))?,
            ColdCellCopy(i, attrs, rect) => {
                self.born(i);
                self.alpha_aware[i] = true;
                let sheet = decoded_bitmap_fixture(self.pending_bitmap.take()?);
                let [left, top, right, bottom] = clamp_region(rect, 2, 2);
                let size = (
                    (right - left + 1).max(0) as usize,
                    (bottom - top + 1).max(0) as usize,
                );
                let mut out = vec![[0; 4]; size.0 * size.1];
                for (index, pixel) in sheet.into_iter().enumerate() {
                    let (x, y) = ((index % 2) as i64, (index / 2) as i64);
                    if (left..=right).contains(&x) && (top..=bottom).contains(&y) {
                        out[(y - top) as usize * size.0 + (x - left) as usize] = pixel;
                    }
                }
                self.bitmap = Some(sheet);
                if attrs || self.layers[i].is_none() {
                    self.alpha[i] = 256;
                    self.visible[i] = true;
                }
                self.layers[i] = Some(out.concat());
                self.sizes[i] = size;
            }
            BitmapAtlas(rgb) => {
                self.pending_bitmap = None;
                self.bitmap = Some(bitmap_fixture(rgb));
                self.tinted = false;
            }
            BitmapTint(gain) => {
                if self.tinted {
                    return None;
                }
                if let Some(rgb) = self.pending_bitmap.take() {
                    self.bitmap = Some(decoded_bitmap_fixture(rgb));
                }
                reference_tint(self.bitmap.as_mut()?.as_flattened_mut(), gain);
                self.tinted = true;
            }
            CellTint(i, gain) => {
                if self.layers[0].is_none() {
                    self.asset_seeds[0] = !u64::from(gain);
                }
                reference_tint(self.layers[i].as_mut()?, gain);
            }
            CellDraw(src, dst, second, x, y) if self.alpha[src] < 256 || self.alpha[dst] < 256 => {
                self.merge(src, dst, second, x, y)?;
            }
            BitmapDraw(i, x, y, _) | CellDraw(_, i, _, x, y) => {
                if self.alpha[i] != 256 {
                    return None;
                }
                let (pixels, stride, dst) = match step {
                    CellDraw(src, ..) if src != i && self.alpha[src] == 256 => {
                        let [input, output] = self.layers.get_disjoint_mut([src, i]).ok()?;
                        (input.as_deref()?, self.sizes[src].0, output.as_mut()?)
                    }
                    BitmapDraw(..) if self.tinted => (
                        self.bitmap.as_ref()?.as_flattened(),
                        2,
                        self.layers[i].as_mut()?,
                    ),
                    _ => return None,
                };
                let (width, height) = self.sizes[i];
                let source_height = pixels.len() / (stride * 4);
                if x + stride as i64 <= width as i64 && y + source_height as i64 <= height as i64 {
                    for (n, pixel) in pixels.chunks_exact(4).enumerate() {
                        let (dx, dy) = (x + (n % stride) as i64, y + (n / stride) as i64);
                        if !(0..width as i64).contains(&dx) || !(0..height as i64).contains(&dy) {
                            continue;
                        }
                        let offset = (dy as usize * width + dx as usize) * 4;
                        let alpha = f64::from(pixel[3]) / 255.0;
                        for c in 0..3 {
                            let old = f64::from(dst[offset + c]);
                            dst[offset + c] =
                                (old + (f64::from(pixel[c]) - old) * alpha).round() as u8;
                        }
                        dst[offset + 3] = pixel[3]
                            + (u16::from(dst[offset + 3]) * u16::from(255 - pixel[3]) / 255) as u8;
                    }
                }
            }
            BitmapEnd => {
                if self.pending_bitmap.take().is_none() {
                    self.bitmap.take()?;
                }
                self.tinted = false;
            }
            Picture {
                screen,
                rgb,
                x,
                y,
                z,
            } => {
                self.cropped = false;
                let pixels = bitmap_fixture(rgb);
                if screen {
                    self.born(1);
                    self.z[1] = z;
                    self.pos[1] = (x, y);
                    self.alpha_aware[1] = true;
                    self.asset_alpha[1] = Some(true);
                    self.tile = Some((x, y));
                    self.layers[1] = Some(pixels.concat());
                    self.sizes[1] = (2, 2);
                    self.visible[1] = true;
                    self.alpha[1] = 256;
                } else {
                    self.children[1] = Some(PanelChild {
                        x,
                        y,
                        z,
                        nested: false,
                        alpha_aware: true,
                        visible: true,
                        size: (2, 2),
                        pixels: Some(pixels),
                    });
                }
            }
            FreezePicture(screen, rect) => {
                if screen {
                    self.cropped = true;
                    self.execute(Copy(1, 1, false, rect))?;
                } else {
                    let child = self.children[1].as_mut()?;
                    let input = child.pixels?;
                    let old_size = child.size;
                    let [left, top, right, bottom] = clamp_region(
                        rect.unwrap_or([0, 0, old_size.0 as i64 - 1, old_size.1 as i64 - 1]),
                        old_size.0,
                        old_size.1,
                    );
                    let size = (
                        (right - left + 1).max(0) as usize,
                        (bottom - top + 1).max(0) as usize,
                    );
                    let mut pixels = [[0; 4]; 4];
                    for y in top..=bottom {
                        for x in left..=right {
                            let source = (y as usize * old_size.0 + x as usize) as usize;
                            let dest = (y - top) as usize * size.0 + (x - left) as usize;
                            pixels[dest] = input[source];
                        }
                    }
                    child.size = size;
                    child.pixels = Some(pixels);
                }
            }
            ShowPicture(screen, show) => {
                if screen {
                    self.execute(Show(1, show))?;
                } else {
                    self.children[1].as_mut()?.visible = show;
                }
            }
            TintPicture(screen, gain) => {
                if screen {
                    self.execute(CellTint(1, gain))?;
                } else {
                    let child = self.children[1].as_mut()?;
                    reference_tint(child.pixels.as_mut()?.as_flattened_mut(), gain);
                }
            }
            NestedImage(screen, rgb, x, y) => {
                // The nested group's own buffer: zeroed, then the image composited job by job
                // (one row call per image row that falls inside the 2x2 buffer).
                let mut pixels = [[0; 4]; 4];
                let image = bitmap_fixture(rgb);
                let mut mm3 = [0; 4];
                for j in 0..2i64 {
                    let row = y + j;
                    if !(0..2).contains(&row) {
                        continue;
                    }
                    let columns: Vec<usize> = (0..2i64)
                        .filter(|i| (0..2).contains(&(x + *i)))
                        .map(|i| i as usize)
                        .collect();
                    let Some(&first) = columns.first() else {
                        continue;
                    };
                    let left = (x + first as i64) as usize;
                    let mut job =
                        blend::Job::new(0, 256, true, (row as usize * 2 + left) * 4, columns.len())
                            .with_mm3(mm3);
                    for (n, &i) in columns.iter().enumerate() {
                        let at = row as usize * 2 + left + n;
                        pixels[at] = job.blend(pixels[at], image[(j * 2 + i as i64) as usize]);
                    }
                    mm3 = job.mm3();
                }
                self.nested = Some((screen, pixels));
            }
            Mode(screen, mode) => {
                if screen {
                    self.layers[1].as_ref()?;
                } else if self.nested?.0 {
                    return None;
                }
                self.mode = mode;
            }
            AffinePicture(screen, x, y) => {
                self.scale = (x, y);
                if screen {
                    self.layers[1].as_ref()?;
                } else if self.nested?.0 {
                    return None;
                }
            }
            GroupAlpha(screen, alpha) => {
                if self.nested?.0 != screen {
                    return None;
                }
                self.group_alpha = alpha;
            }
            PlaceGroup(screen, x, y, z, visible) => {
                if screen && self.screen_group.is_none() {
                    self.group_created = self.clock;
                    self.clock += 1;
                }
                self.group_alpha = 256;
                let (target, pixels) = self.nested?;
                if target != screen {
                    return None;
                }
                let child = Some(PanelChild {
                    x,
                    y,
                    z,
                    nested: true,
                    alpha_aware: false,
                    visible,
                    size: (2, 2),
                    pixels: Some(pixels),
                });
                if screen {
                    self.screen_group = child;
                } else {
                    self.children[1] = child;
                }
            }
            DropNested => {
                self.screen_group.take()?;
                self.nested = None;
            }
            TransitionMask(rgb) => {
                self.born(2);
                self.asset_alpha[2] = Some(false);
                self.layers[2] = Some(bitmap_fixture(rgb).concat());
                self.sizes[2] = (2, 2);
                self.visible[2] = true;
                self.pending_visible[2] = false;
                self.pending_visible_dirty[2] = true;
                self.alpha[2] = 256;
                self.mask = Some(bitmap_fixture(rgb));
            }
            Transition(_, t, ta) | GroupTransition(_, t, ta) => self.transition = Some((t, ta)),
            ScreenTile(x, y) => {
                self.born(1);
                self.z[1] = 1;
                self.pos[1] = (x, y);
                // a FILE='' canvas keeps the transparency flag clear in the engine
                // (empty_canvas_flag_vectors.json): job 0x65 blends all four bytes by the layer alpha
                self.alpha_aware[1] = false;
                self.cropped = false;
                self.tile = Some((x, y));
                let mut pixels = [0, 0, 0, 255].repeat(4);
                pixels[..4].copy_from_slice(&[128, 128, 128, 0]);
                self.layers[1] = Some(pixels);
                self.sizes[1] = (2, 2);
                self.visible[1] = true;
                self.alpha[1] = 256;
            }
            ScreenCopy(_) | ScreenCopyRegion(..) => {
                self.born_by_cgact(3);
                self.alpha_aware[3] = false;
                self.asset_alpha[3] = None;
                // The layer-set CGACT flushes pending E/A and composes the set before COPY2
                // runs (`screen_copy_timing_vectors.json`): the copy is the screen as the
                // layers stand at the command.
                let mut pixels = self.compose_screen()?;
                if let ScreenCopyRegion(_, rect) = step {
                    let [left, top, right, bottom] = clamp_region(rect, w, h);
                    let width = (right - left + 1) as usize;
                    let height = (bottom - top + 1) as usize;
                    let mut cropped = Vec::with_capacity(width * height * 4);
                    for y in top..=bottom {
                        let start = ((y as usize * w) + left as usize) * 4;
                        cropped.extend_from_slice(&pixels[start..start + width * 4]);
                    }
                    pixels = cropped;
                    self.sizes[3] = (width, height);
                } else {
                    self.sizes[3] = (w, h);
                }
                self.layers[3] = Some(pixels);
                self.visible[3] = true;
                self.alpha[3] = 256;
            }
            Text(i, glyph, x, y) => {
                let pixels = self.layers[i].as_mut()?;
                let (width, height) = self.sizes[i];
                let x = x.clamp(0, width as i64 - 1);
                let y = y.clamp(0, height as i64 - 1);
                if x + 2 <= width as i64 && y + 2 <= height as i64 {
                    for (n, dst) in pixels.chunks_exact_mut(4).enumerate() {
                        let dx = (n % width) as i64 - x;
                        let dy = (n / width) as i64 - y;
                        let color = match (dx, dy) {
                            (0, 0) | (1, 1) => [glyph, 85, 170, 128],
                            (1, 0) => [0; 4],
                            (0, 1) => [32, 64, 96, 255],
                            _ => continue,
                        };
                        dst.copy_from_slice(&color);
                    }
                }
                debug_assert_eq!(pixels.len(), width * height * 4);
            }
            PageClear(i) => {
                self.scale_bases[i] = None;
                self.layers[i].as_mut()?.fill(0);
            }
            GroupText(glyph) => {
                let pixels = self.children[1]
                    .as_mut()?
                    .pixels
                    .as_mut()?
                    .as_flattened_mut();
                for (n, dst) in pixels.chunks_exact_mut(4).enumerate() {
                    let color = match n {
                        0 | 3 => [glyph, 85, 170, 128],
                        1 => [0; 4],
                        2 => [32, 64, 96, 255],
                        _ => unreachable!(),
                    };
                    dst.copy_from_slice(&color);
                }
            }
            GroupBitmap => {
                if !self.tinted {
                    return None;
                }
                let source = self.bitmap.as_ref()?.as_flattened();
                let target = self.children[1]
                    .as_mut()?
                    .pixels
                    .as_mut()?
                    .as_flattened_mut();
                for (dst, pixel) in target.chunks_exact_mut(4).zip(source.chunks_exact(4)) {
                    let alpha = f64::from(pixel[3]) / 255.0;
                    for c in 0..3 {
                        let old = f64::from(dst[c]);
                        dst[c] = (old + (f64::from(pixel[c]) - old) * alpha).round() as u8;
                    }
                    dst[3] = pixel[3] + (u16::from(dst[3]) * u16::from(255 - pixel[3]) / 255) as u8;
                }
            }
            Child(i, x, y, z, visible) => {
                if self.children[i].is_some() {
                    return None;
                }
                self.children[i] = Some(PanelChild {
                    x,
                    y,
                    z,
                    nested: false,
                    alpha_aware: false,
                    visible,
                    size: (2, 2),
                    pixels: None,
                });
            }
            Tint(i, rgb) => {
                let [_, r, g, b] = rgb.to_be_bytes();
                self.children[i].as_mut()?.pixels = Some([[r, g, b, 255]; 4]);
            }
            GroupCopy(dst, attrs, region) => {
                let [left, top, right, bottom] = region
                    .map(|region| clamp_region(region, w, h))
                    .unwrap_or([0, 0, w as i64 - 1, h as i64 - 1]);
                let [Some(a), Some(b)] = self.children else {
                    return None;
                };
                let first = (a, 256, 0, (1, 1), false);
                let second = (
                    b,
                    if b.nested { self.group_alpha } else { 256 },
                    self.mode,
                    if b.nested { self.scale } else { (1, 1) },
                    true,
                );
                let mut ordered = if a.z <= b.z {
                    [first, second]
                } else {
                    [second, first]
                };
                if a.nested {
                    ordered.swap(0, 1);
                }
                let (width, height) = ((right - left + 1) as usize, (bottom - top + 1) as usize);
                let mut buffer = vec![[0u8; 4]; width * height];
                // Child by child in Z order, one compositor job per child row; a child group
                // composites opaquely (`in_DL = 1` forces `img+0x7e = 0`), a picture per pixel.
                for (child, alpha, mode, scale, flip) in ordered {
                    if !child.visible {
                        continue;
                    }
                    let extent = if child.nested || mode != 0 {
                        scale
                    } else {
                        (1, 1)
                    };
                    let mut mm3 = [0; 4];
                    for y in top..=bottom {
                        let Some(x0) = (left..=right).find(|&x| {
                            affine::contains_sized(child.x, child.y, x, y, child.size, extent)
                        }) else {
                            continue;
                        };
                        let x1 = (x0..=right)
                            .find(|&x| {
                                !affine::contains_sized(child.x, child.y, x, y, child.size, extent)
                            })
                            .unwrap_or(right + 1);
                        let mut job = None;
                        for x in x0..x1 {
                            let source = affine::sample_sized(
                                child.pixels.as_ref()?,
                                child.size,
                                child.x,
                                child.y,
                                x,
                                y,
                                if flip { scale } else { (1, 1) },
                                self.linear,
                            );
                            let at = ((y - top) as usize * width + (x - left) as usize) * 4;
                            let dst: [u8; 4] = buffer[at / 4];
                            if let (Some((t, ta)), Some(mask), true) =
                                (self.transition.filter(|(t, _)| *t < 256), self.mask, flip)
                            {
                                let mask = affine::sample(
                                    &mask,
                                    child.x,
                                    child.y,
                                    x,
                                    y,
                                    if flip { scale } else { (1, 1) },
                                    self.linear,
                                );
                                let mut pixel = dst;
                                transition::reference(
                                    &mut pixel,
                                    &source,
                                    &mask,
                                    t,
                                    ta,
                                    alpha,
                                    child.alpha_aware,
                                );
                                buffer[at / 4] = pixel;
                            } else {
                                let job = job.get_or_insert_with(|| {
                                    blend::Job::new(
                                        mode,
                                        alpha,
                                        child.alpha_aware,
                                        at,
                                        (x1 - x0) as usize,
                                    )
                                    .with_mm3(mm3)
                                });
                                buffer[at / 4] = job.blend(dst, source);
                            }
                        }
                        if let Some(job) = job {
                            mm3 = job.mm3();
                        }
                    }
                }
                let pixels: Vec<u8> = buffer.iter().flat_map(|px| px.iter().copied()).collect();
                self.born_by_cgact(dst);
                if attrs || self.layers[dst].is_none() {
                    self.visible[dst] = true;
                    self.alpha[dst] = 256;
                }
                self.sizes[dst] = ((right - left + 1) as usize, (bottom - top + 1) as usize);
                self.layers[dst] = Some(pixels);
            }
            DropGroup => {
                self.mode = 0;
                if self.children.iter().all(Option::is_none) {
                    return None;
                }
                self.children = [None; 2];
                self.nested = None;
                self.scale = (1, 1);
            }
            Create(i) => {
                self.born(i);
                self.asset_alpha[i] = Some(false);
                self.cropped = false;
                self.scale_bases[i] = None;
                self.sizes[i] = (w, h);
                self.layers[i] = Some(fixture(w, h, self.asset_seeds[i], i));
                self.visible[i] = true;
                self.alpha[i] = 256;
            }
            Scale4(src, size, region) => {
                if self.scale_bases[src].is_none() {
                    self.scale_bases[src] = Some((self.layers[src].clone()?, self.sizes[src]));
                }
                let (old, old_size) = self.scale_bases[src].clone().unwrap();
                if let Some(next) = reference_size4(&old, old_size, size, region) {
                    self.layers[src] = Some(next);
                    self.sizes[src] = size;
                }
                self.scale_bases[src] = None;
            }
            Scale(src, size, linear, region) | ScaleTo(src, _, size, linear, region) => {
                let dst = match step {
                    ScaleTo(_, dst, ..) => dst,
                    _ => src,
                };
                let (old, old_size) = self.scale_bases[src]
                    .take()
                    .unwrap_or((self.layers[src].clone()?, self.sizes[src]));
                self.born_by_cgact(dst);
                if let Some(flag) = self.asset_alpha[src] {
                    self.alpha_aware[src] = flag;
                }
                self.alpha_aware[dst] = self.alpha_aware[src];
                self.asset_alpha[dst] = None;
                if self.layers[dst].is_none() {
                    self.visible[dst] = true;
                    self.alpha[dst] = 256;
                }
                self.layers[dst] = Some(reference_scale(&old, old_size, size, linear, region));
                self.sizes[dst] = size;
                self.scale_bases[dst] = None;
            }
            Canvas(i, size) => {
                self.born(i);
                self.alpha_aware[i] = false;
                self.scale_bases[i] = None;
                self.sizes[i] = size;
                let mut pixels = [0, 0, 0, 255].repeat(size.0 * size.1);
                pixels[..4].copy_from_slice(&[128, 128, 128, 0]);
                self.layers[i] = Some(pixels);
                self.visible[i] = true;
                self.alpha[i] = 256;
            }
            End(i) => {
                self.scale_bases[i] = None;
                if i == 1 {
                    self.mode = 0;
                }
                self.layers[i].take()?;
                self.visible[i] = true;
                self.pending_visible[i] = false;
                self.pending_visible_dirty[i] = false;
                self.alpha[i] = 256;
                self.pending_alpha[i] = 0;
                self.pending_alpha_dirty[i] = false;
            }
            Mask(src, dst) => {
                if self.sizes[src] != self.sizes[dst] {
                    return None;
                }
                // The mask is baked into the layer's frozen surface (alpha = the mask's
                // blue) and the layer composites per pixel from then on.
                self.alpha_aware[dst] = true;
                let blues: Vec<_> = self.layers[src]
                    .as_ref()?
                    .iter()
                    .skip(2)
                    .step_by(4)
                    .copied()
                    .collect();
                for (alpha, blue) in self.layers[dst]
                    .as_mut()?
                    .iter_mut()
                    .skip(3)
                    .step_by(4)
                    .zip(blues)
                {
                    *alpha = blue;
                }
            }
            Merge(src, dst, second, dx, dy) => self.merge(src, dst, second, dx, dy)?,
            Alpha(i, a) => {
                if self.layers[i].is_some() {
                    self.pending_alpha[i] = a.clamp(0, 256);
                    self.pending_alpha_dirty[i] = true;
                }
            }
            Show(i, v) => {
                if self.layers[i].is_some() {
                    self.pending_visible[i] = v;
                    self.pending_visible_dirty[i] = true;
                }
            }
            Copy(src, dst, attrs, rect) => {
                self.born_by_cgact(dst);
                self.copy_flag(src, dst);
                let input = self.layers[src].as_ref()?;
                let (w, h) = self.sizes[src];
                if attrs {
                    self.visible[dst] = self.visible[src];
                    self.alpha[dst] = self.alpha[src];
                    self.pending_alpha[dst] = self.pending_alpha[src];
                    self.pending_alpha_dirty[dst] = self.pending_alpha_dirty[src];
                    if self.layers[dst].is_none() {
                        self.pending_visible[dst] = false;
                        self.pending_visible_dirty[dst] = false;
                    }
                } else if self.layers[dst].is_none() {
                    self.visible[dst] = true;
                    self.pending_visible[dst] = false;
                    self.pending_visible_dirty[dst] = false;
                    self.alpha[dst] = 256;
                    self.pending_alpha[dst] = 0;
                    self.pending_alpha_dirty[dst] = false;
                }
                let [x0, y0, x1, y1] = rect.map(|rect| clamp_region(rect, w, h)).unwrap_or([
                    0,
                    0,
                    w as i64 - 1,
                    h as i64 - 1,
                ]);
                let out_w = (x1 - x0 + 1).max(0) as usize;
                let out_h = (y1 - y0 + 1).max(0) as usize;
                self.sizes[dst] = (out_w, out_h);
                let mut out = vec![0; out_w * out_h * 4];
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let a = (y as usize * w + x as usize) * 4;
                        let b = ((y - y0) as usize * out_w + (x - x0) as usize) * 4;
                        out[b..b + 4].copy_from_slice(&input[a..a + 4]);
                    }
                }
                self.layers[dst] = Some(out);
                self.scale_bases[dst] = self.scale_bases[src].clone();
            }
            Swap(a, b) => {
                self.layers[a].as_ref()?;
                self.layers[b].as_ref()?;
                self.layers.swap(a, b);
                self.sizes.swap(a, b);
                self.visible.swap(a, b);
                self.alpha.swap(a, b);
                self.pos.swap(a, b);
                self.alpha_aware.swap(a, b);
                self.asset_alpha.swap(a, b);
            }
            Rotate(i, 0) => {
                // ROTATION sets the transparency flag to `degrees % 180 != 0` whatever the
                // angle does to the pixels, and the layer shows a frozen snapshot afterwards.
                if self.layers[i].is_some() {
                    self.alpha_aware[i] = false;
                    self.asset_alpha[i] = None;
                }
            }
            Rotate(i, 180) => {
                self.alpha_aware[i] = false;
                self.asset_alpha[i] = None;
                let (w, h) = self.sizes[i];
                let old = self.layers[i].clone()?;
                let mut rotated = Vec::with_capacity(old.len());
                for y in (0..h).rev() {
                    for x in (0..w).rev() {
                        let at = (y * w + x) * 4;
                        rotated.extend_from_slice(&old[at..at + 4]);
                    }
                }
                self.layers[i] = Some(rotated);
            }
            Rotate(i, _) => {
                self.alpha_aware[i] = true;
                self.asset_alpha[i] = None;
                self.layers[i] = Some(vec![204; self.sizes[i].0 * self.sizes[i].1 * 4]);
            }
            Priority(i, 0) => self.execute(Scale(i, (4, 4), false, None))?,
            Priority(i, 1) => self.execute(Modify(i, Invert))?,
            Priority(..) => return None,
            Modify(i, op) => {
                self.asset_alpha[i] = None;
                self.scale_bases[i] = None;
                let (w, h) = self.sizes[i];
                let bytes = self.layers[i].as_mut()?;
                let old = bytes.clone();
                for (n, px) in bytes.chunks_exact_mut(4).enumerate() {
                    let (x, y) = (n % w, n / w);
                    match op {
                        H | V => {
                            let pos = if matches!(op, H) {
                                y * w + (w - 1 - x)
                            } else {
                                (h - 1 - y) * w + x
                            };
                            px.copy_from_slice(&old[4 * pos..4 * pos + 4]);
                        }
                        Invert => {
                            for c in &mut px[..3] {
                                *c = 255 - *c;
                            }
                        }
                        Paint(mode, v, rect) => {
                            if let Some([l, t, r, b]) = rect.map(|rect| clamp_region(rect, w, h)) {
                                if !(l..=r).contains(&(x as i64)) || !(t..=b).contains(&(y as i64))
                                {
                                    continue;
                                }
                            }
                            if mode == 2 {
                                px[3] = v as u8;
                            } else {
                                px.copy_from_slice(&[
                                    (v >> 16) as u8,
                                    (v >> 8) as u8,
                                    v as u8,
                                    if mode == 1 { 255 } else { (v >> 24) as u8 },
                                ]);
                            }
                        }
                    }
                }
                if let Paint(mode, value, rect) = op {
                    let whole_layer = rect.is_none_or(|rect| {
                        let [l, t, r, b] = clamp_region(rect, w, h);
                        l == 0 && t == 0 && r == w as i64 - 1 && b == h as i64 - 1
                    });
                    self.alpha_aware[i] = match mode {
                        3 => ((value as u32 >> 24) & 0xff) != 0xff,
                        2 if (value & 0xff) == 255 => !whole_layer,
                        2 => true,
                        _ => self.alpha_aware[i],
                    };
                }
                if i == 2 && self.mask.is_some() {
                    self.mask = Some(std::array::from_fn(|n| {
                        bytes[n * 4..n * 4 + 4].try_into().unwrap()
                    }));
                }
            }
            Render => self.flush_ea(),
        }
        Some(())
    }

    /// A layer that comes into existence: its creation order is its draw order among same-Z
    /// layers (`0x457c44` appends at the tail of its Z bucket) and it starts at the origin with
    /// the transparency flag clear.
    fn born(&mut self, i: usize) {
        if self.layers[i].is_none() {
            self.created[i] = self.clock;
            self.clock += 1;
            self.z[i] = 0;
            self.pos[i] = (0, 0);
            self.alpha_aware[i] = false;
            self.asset_alpha[i] = None;
        }
    }

    /// A layer a CGACT creates (the missing `ID2` of COPY, COPY2, SIZE...): the engine creates
    /// it with `Z=1` (`cgact_implicit_vectors.json`); an existing target keeps its own Z.
    fn born_by_cgact(&mut self, i: usize) {
        if self.layers[i].is_none() {
            self.born(i);
            self.z[i] = 1;
        }
    }

    /// A copy from a layer that still shows its loaded file: the command first syncs the
    /// source's transparency flag from the file's alpha channel, then copies the flag
    /// (`0x42ab47`); the target shows a frozen snapshot afterwards.
    fn copy_flag(&mut self, src: usize, dst: usize) {
        if let Some(flag) = self.asset_alpha[src] {
            self.alpha_aware[src] = flag;
        }
        self.alpha_aware[dst] = self.alpha_aware[src];
        self.asset_alpha[dst] = None;
    }

    /// The screen as a COPY composes it at the command (`freeze_composite`'s walk): the clear
    /// colour, then every live screen item in (Z, creation) order through the 0.474 row jobs —
    /// a layer at its position with its alpha, blend mode and transparency flag, the placed
    /// screen group as opaque rows.
    fn compose_screen(&self) -> Option<Vec<u8>> {
        let (w, h) = (self.w, self.h);
        let mut screen = [0u8, 0, 0, 255].repeat(w * h);
        let mut order: Vec<(i64, u64, usize)> = (0..4)
            .filter(|&i| self.layers[i].is_some())
            .map(|i| (self.z[i], self.created[i], i))
            .collect();
        let group = self.screen_group.map(|group| {
            let created = self.group_created;
            order.push((group.z, created, 4));
            group
        });
        order.sort();
        for &(_, _, i) in &order {
            if i == 4 {
                screen = self.compose_screen_group(screen, group?)?;
                continue;
            }
            if !self.visible[i] || self.alpha[i] <= 0 {
                continue;
            }
            let pixels = self.layers[i].as_ref()?;
            screen = self.compose_layer(screen, pixels, i)?;
        }
        Some(screen)
    }

    /// One screen layer over the screen so far: its frozen surface sampled (nearest, the
    /// engine's integer mapping) at its position and extent, one row call per screen row it
    /// covers, with its alpha, transparency flag, blend mode and transition.
    fn compose_layer(&self, mut screen: Vec<u8>, pixels: &[u8], i: usize) -> Option<Vec<u8>> {
        let (w, h) = (self.w, self.h);
        let (x, y) = self.pos[i];
        let covered = self.sizes[i];
        let scale = if i == 1 { self.scale } else { (1, 1) };
        // The frame filter applies to a scaled layer only; an unscaled one is drawn 1:1.
        let linear = self.linear && scale != (1, 1);
        let mode = if i == 1 { self.mode } else { 0 };
        let transition = if i == 1 && self.transition.is_some_and(|(t, _)| t < 256) {
            (self.transition, self.mask)
        } else {
            (None, None)
        };
        if covered.0 == 0 || covered.1 == 0 {
            return Some(screen);
        }
        let mut grid = Vec::with_capacity(covered.0 * covered.1);
        for src in pixels.chunks_exact(4) {
            grid.push(src.try_into().unwrap());
        }
        let mut mm3 = [0; 4];
        for row in 0..h {
            // The layer's columns on this row form one contiguous row call.
            let Some(left) = (0..w as i64)
                .find(|&px| affine::contains_sized(x, y, px, row as i64, covered, scale))
            else {
                continue;
            };
            let right = (left..w as i64)
                .find(|&px| !affine::contains_sized(x, y, px, row as i64, covered, scale))
                .unwrap_or(w as i64);
            let mut job = None;
            for px in left..right {
                let at = (row * w + px as usize) * 4;
                let source =
                    affine::sample_sized(&grid, covered, x, y, px, row as i64, scale, linear);
                let dst: [u8; 4] = screen[at..at + 4].try_into().unwrap();
                if let (Some((t, ta)), Some(mask)) = (transition.0, transition.1) {
                    let mask = affine::sample(&mask, x, y, px, row as i64, scale, linear);
                    transition::reference(
                        &mut screen[at..at + 4],
                        &source,
                        &mask,
                        t,
                        ta,
                        self.alpha[i],
                        self.alpha_aware[i],
                    );
                } else {
                    // One 0.474 kernel call per row, the row's byte offset in the buffer
                    // deciding the scalar head; the picture is an RGBA file.
                    let job = job.get_or_insert_with(|| {
                        blend::Job::new(
                            mode,
                            self.alpha[i],
                            self.alpha_aware[i],
                            at,
                            (right - left) as usize,
                        )
                        .with_mm3(mm3)
                    });
                    screen[at..at + 4].copy_from_slice(&job.blend(dst, source));
                }
            }
            if let Some(job) = job {
                mm3 = job.mm3();
            }
        }
        Some(screen)
    }

    /// The placed screen group over the screen so far (opaque rows, `in_DL = 1`).
    fn compose_screen_group(&self, mut pixels: Vec<u8>, group: PanelChild) -> Option<Vec<u8>> {
        let (w, h) = (self.w, self.h);
        if group.visible {
            if let (Some((t, ta)), Some(mask)) =
                (self.transition.filter(|(t, _)| *t < 256), self.mask)
            {
                for (n, dst) in pixels.chunks_exact_mut(4).enumerate() {
                    let (x, y) = ((n % w) as i64 - group.x, (n / w) as i64 - group.y);
                    if (0..2).contains(&x) && (0..2).contains(&y) {
                        transition::reference(
                            dst,
                            &group.pixels?[(y * 2 + x) as usize],
                            &mask[(y * 2 + x) as usize],
                            t,
                            ta,
                            self.group_alpha,
                            false,
                        );
                    }
                }
            } else {
                // A child group composites into its parent opaquely (`in_DL = 1` forces
                // `img+0x7e = 0`): one opaque Normal job per group row.
                let (left, right) = (group.x.max(0), (group.x + 2).min(w as i64));
                if left < right {
                    let mut mm3 = [0; 4];
                    for row in 0..2i64 {
                        let y = group.y + row;
                        if y < 0 || y >= h as i64 {
                            continue;
                        }
                        let mut job = blend::Job::new(
                            0,
                            self.group_alpha,
                            false,
                            (y as usize * w + left as usize) * 4,
                            (right - left) as usize,
                        )
                        .with_mm3(mm3);
                        for x in left..right {
                            let at = (y as usize * w + x as usize) * 4;
                            let dst: [u8; 4] = pixels[at..at + 4].try_into().unwrap();
                            pixels[at..at + 4].copy_from_slice(
                                &job.blend(dst, group.pixels?[(row * 2 + x - group.x) as usize]),
                            );
                        }
                        mm3 = job.mm3();
                    }
                }
            }
        }
        Some(pixels)
    }
}

fn event(table: &ParamTable, frame: u64, step: Step) -> VmEvent {
    let id = |i: usize| Value::Str(NAMES[i].to_vec());
    let act = |key, value| arg(table, "CGACT", key, value);
    let mut args = Vec::new();
    let mut bounds = None;
    let child = |i: usize| Value::Str([b"panel/a", b"panel/b"][i].to_vec());
    let font = || Value::Str(b"font".to_vec());
    match step {
        BitmapAtlas(_) | ColdBitmapAtlas(_) => {
            let key = if matches!(step, ColdBitmapAtlas(_)) {
                b"cold".as_slice()
            } else {
                b"glyph"
            };
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", font()),
                    arg(table, "CG", "Z", Value::Int(0)),
                    arg(table, "CG", "FILE", Value::Str(key.to_vec())),
                    arg(table, "CG", "E", Value::Int(0)),
                ],
            );
        }
        ColdFullCopy(i, attrs) => args.extend([
            act("ID", font()),
            act("ID2", id(i)),
            act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
        ]),
        ColdCellCopy(i, attrs, rect) => {
            args.extend([
                act("ID", font()),
                act("ID2", id(i)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            bounds = Some(rect);
        }
        BitmapTint(gain) | CellTint(_, gain) => args.extend([
            act(
                "ID",
                if let CellTint(i, _) = step {
                    id(i)
                } else {
                    font()
                },
            ),
            act("MEIDO", Value::Int(1)),
            act("SET", Value::Int(i64::from(gain))),
        ]),
        BitmapDraw(i, x, y, second) => args.extend([
            act("ID", font()),
            act("ID2", id(i)),
            act(if second { "MERGE2" } else { "MERGE" }, Value::Int(1)),
            act("X", Value::Int(x)),
            act("Y", Value::Int(y)),
        ]),
        BitmapEnd => return call(frame, "CGEND", vec![arg(table, "CGEND", "ID", font())]),
        NestedImage(screen, _, x, y) => {
            let name = if screen {
                b"sub/pic".as_slice()
            } else {
                b"panel/sub/pic"
            };
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", Value::Str(name.to_vec())),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(b"glyph".to_vec())),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                ],
            );
        }
        PlaceGroup(screen, x, y, z, show) => {
            let name = if screen {
                b"sub/".as_slice()
            } else {
                b"panel/sub/"
            };
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", Value::Str(name.to_vec())),
                    cg("SX", Value::Int(2)),
                    cg("SY", Value::Int(2)),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                    cg("Z", Value::Int(z)),
                    cg("E", Value::Int(i64::from(show))),
                ],
            );
        }
        DropNested => {
            return call(
                frame,
                "CGEND",
                vec![arg(table, "CGEND", "ID", Value::Str(b"sub/".to_vec()))],
            )
        }
        Picture {
            screen, x, y, z, ..
        } => {
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", if screen { id(1) } else { child(1) }),
                    cg("FILE", Value::Str(b"glyph".to_vec())),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                    cg("Z", Value::Int(z)),
                ],
            );
        }
        FreezePicture(screen, rect) => {
            let name = if screen { id(1) } else { child(1) };
            args.extend([
                act("ID", name.clone()),
                act("ID2", name),
                act("COPY2", Value::Int(1)),
            ]);
            bounds = rect;
        }
        ShowPicture(screen, show) => {
            let name = if screen { id(1) } else { child(1) };
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", name),
                    arg(table, "CG", "E", Value::Int(i64::from(show))),
                ],
            );
        }
        TintPicture(screen, gain) => args.extend([
            act("ID", if screen { id(1) } else { child(1) }),
            act("MEIDO", Value::Int(1)),
            act("SET", Value::Int(i64::from(gain))),
        ]),
        ScreenTile(x, y) => {
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", id(1)),
                    cg("FILE", Value::Str(Vec::new())),
                    cg("SX", Value::Int(2)),
                    cg("SY", Value::Int(2)),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                    cg("Z", Value::Int(1)),
                ],
            );
        }
        ScreenCopyRegion(attrs, rect) => {
            args.extend([
                act("ID", Value::Str(b":/W0/".to_vec())),
                act("ID2", id(3)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            bounds = Some(rect);
        }
        ScreenCopy(attrs) => args.extend([
            act("ID", Value::Str(b":/W0/".to_vec())),
            act("ID2", id(3)),
            act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
        ]),
        Text(i, glyph, x, y) => args.extend([
            act("ID", id(i)),
            act("TEXT", Value::Int(1)),
            act("SETSTR", Value::Str(vec![glyph])),
            act("X", Value::Int(x)),
            act("Y", Value::Int(y)),
        ]),
        PageClear(i) => {
            return VmEvent::Text {
                frame,
                id: NAMES[i].to_vec(),
                bytes: Vec::new(),
            }
        }
        TransitionMask(_) => {
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", id(2)),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(b"mask".to_vec())),
                    cg("E", Value::Int(0)),
                ],
            );
        }
        Transition(screen, t, ta) => {
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", if screen { id(1) } else { child(1) }),
                    cg("TID", id(2)),
                    cg("T", Value::Int(t)),
                    cg("TA", Value::Int(ta)),
                ],
            );
        }
        GroupTransition(screen, t, ta) => {
            let cg = |key, value| arg(table, "CG", key, value);
            let name = if screen {
                b"sub/".as_slice()
            } else {
                b"panel/sub/"
            };
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", Value::Str(name.to_vec())),
                    cg("TID", id(2)),
                    cg("T", Value::Int(t)),
                    cg("TA", Value::Int(ta)),
                ],
            );
        }
        GroupText(glyph) => args.extend([
            act("ID", child(1)),
            act("TEXT", Value::Int(1)),
            act("SETSTR", Value::Str(vec![glyph])),
        ]),
        GroupBitmap => args.extend([
            act("ID", font()),
            act("ID2", child(1)),
            act("MERGE", Value::Int(1)),
        ]),
        Child(i, x, y, z, show) => {
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", child(i)),
                    cg("FILE", Value::Str(Vec::new())),
                    cg("SX", Value::Int(2)),
                    cg("SY", Value::Int(2)),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                    cg("Z", Value::Int(z)),
                    cg("E", Value::Int(i64::from(show))),
                ],
            );
        }
        Tint(i, color) => args.extend([
            act("ID", child(i)),
            act("RECTPAINT", Value::Int(1)),
            act("SET", Value::Int(i64::from(color))),
        ]),
        GroupCopy(dst, attrs, rect) => {
            args.extend([
                act("ID", Value::Str(b"panel/".to_vec())),
                act("ID2", id(dst)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            bounds = rect;
        }
        DropGroup => {
            return call(
                frame,
                "CGEND",
                vec![arg(table, "CGEND", "ID", Value::Str(b"panel/".to_vec()))],
            )
        }
        Create(i) => {
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", id(i)),
                    arg(table, "CG", "Z", Value::Int(0)),
                    arg(table, "CG", "FILE", id(i)),
                ],
            )
        }
        Canvas(i, (w, h)) => {
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", id(i)),
                    arg(table, "CG", "Z", Value::Int(0)),
                    arg(table, "CG", "FILE", Value::Str(Vec::new())),
                    arg(table, "CG", "SX", Value::Int(w as i64)),
                    arg(table, "CG", "SY", Value::Int(h as i64)),
                ],
            )
        }
        End(i) => return call(frame, "CGEND", vec![arg(table, "CGEND", "ID", id(i))]),
        Show(i, v) => {
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", id(i)),
                    arg(table, "CG", "E", Value::Int(i64::from(v))),
                ],
            )
        }
        Mode(screen, mode) => {
            let name = if screen {
                id(1)
            } else {
                Value::Str(b"panel/sub/".to_vec())
            };
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", name),
                    arg(table, "CG", "MODE", Value::Int(mode)),
                ],
            );
        }
        AffinePicture(screen, x, y) => {
            let name = if screen {
                id(1)
            } else {
                Value::Str(b"panel/sub/".to_vec())
            };
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", name),
                    arg(table, "CG", "FBX", Value::Int(x * 10000)),
                    arg(table, "CG", "FBY", Value::Int(y * 10000)),
                ],
            );
        }
        GroupAlpha(screen, alpha) => {
            let name = if screen {
                b"sub/".as_slice()
            } else {
                b"panel/sub/"
            };
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", Value::Str(name.to_vec())),
                    arg(table, "CG", "A", Value::Int(alpha)),
                ],
            );
        }
        Alpha(i, alpha) => {
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", id(i)),
                    arg(table, "CG", "A", Value::Int(alpha)),
                ],
            )
        }
        Mask(src, dst) => {
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", id(dst)),
                    arg(table, "CG", "MID", id(src)),
                ],
            )
        }
        Merge(src, dst, second, x, y) | CellDraw(src, dst, second, x, y) => args.extend([
            act("ID", id(src)),
            act("ID2", id(dst)),
            act(if second { "MERGE2" } else { "MERGE" }, Value::Int(1)),
            act("X", Value::Int(x)),
            act("Y", Value::Int(y)),
        ]),
        Copy(a, b, attrs, rect) => {
            args.extend([
                act("ID", id(a)),
                act("ID2", id(b)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            bounds = rect;
        }
        Swap(a, b) => args.extend([
            act("ID", id(a)),
            act("ID2", id(b)),
            act("SWAP2", Value::Int(1)),
        ]),
        Scale4(i, (w, h), rect) => {
            bounds = rect;
            args.extend([
                act("ID", id(i)),
                act("SIZE4", Value::Int(4)),
                act("SX", Value::Int(w as i64)),
                act("SY", Value::Int(h as i64)),
            ]);
        }
        Scale(i, (w, h), linear, rect) | ScaleTo(i, _, (w, h), linear, rect) => {
            if let ScaleTo(_, dst, ..) = step {
                args.push(act("ID2", id(dst)));
            }
            bounds = rect;
            args.extend([
                act("ID", id(i)),
                act(if linear { "SIZE2" } else { "SIZE" }, Value::Int(1)),
                act("SX", Value::Int(w as i64)),
                act("SY", Value::Int(h as i64)),
            ]);
        }
        Rotate(i, angle) => {
            return call(
                frame,
                "CGACT",
                vec![
                    arg(table, "CGACT", "ID", Value::Str(NAMES[i].to_vec())),
                    arg(table, "CGACT", "ROTATION", Value::Int(1)),
                    arg(table, "CGACT", "SET", Value::Int(angle)),
                ],
            );
        }
        Priority(i, kind) => {
            args.extend([
                act("ID", id(i)),
                act("RECTPAINT3", Value::Int(1)),
                act("SET", Value::Int(0)),
            ]);
            if kind == 0 {
                args.extend([
                    act("MEIDO", Value::Int(1)),
                    act("SIZE", Value::Int(1)),
                    act("SX", Value::Int(4)),
                    act("SY", Value::Int(4)),
                ]);
            } else {
                args.push(act("REVERSE", Value::Int(1)));
            }
        }
        Modify(i, op) => {
            args.push(act("ID", id(i)));
            let name = match op {
                H => "HORIZONTAL",
                V => "VERTICAL",
                Invert => "REVERSE",
                Paint(mode, value, rect) => {
                    args.push(act("SET", Value::Int(i64::from(value))));
                    bounds = rect;
                    ["RECTPAINT", "RECTPAINT2", "RECTPAINT3"][mode as usize - 1]
                }
            };
            args.push(act(name, Value::Int(1)));
        }
        Render => return VmEvent::FrameEnd { frame },
    }
    if let Some(rect) = bounds {
        for (name, value) in ["X", "Y", "X2", "Y2"].into_iter().zip(rect) {
            args.push(act(name, Value::Int(value)));
        }
    }
    call(frame, "CGACT", args)
}

fn ensure_group(
    gfx: &mut GfxState,
    table: &ParamTable,
    frame: u64,
    name: &[u8],
    size: (usize, usize),
) -> bool {
    let path = yu_gfx::path::normalize(name, None, true).path;
    if gfx.layer(&path).is_some() {
        return false;
    }
    gfx.consume_events(&[call(
        frame,
        "CG",
        vec![
            arg(table, "CG", "ID", Value::Str(name.to_vec())),
            arg(table, "CG", "Z", Value::Int(0)),
            arg(table, "CG", "SX", Value::Int(size.0 as i64)),
            arg(table, "CG", "SY", Value::Int(size.1 as i64)),
        ],
    )]);
    true
}

fn prepare_step(
    gfx: &mut GfxState,
    table: &ParamTable,
    frame: u64,
    size: (usize, usize),
    step: Step,
    mut model: Option<&mut Model>,
) {
    let mut created = false;
    match step {
        Child(..) | Picture { screen: false, .. } => {
            created |= ensure_group(gfx, table, frame, b"panel/", size);
        }
        NestedImage(false, ..) => {
            created |= ensure_group(gfx, table, frame, b"panel/", size);
            created |= ensure_group(gfx, table, frame, b"panel/sub/", (2, 2));
        }
        NestedImage(true, ..) | PlaceGroup(true, ..) => {
            created |= ensure_group(gfx, table, frame, b"sub/", (2, 2));
        }
        PlaceGroup(false, ..) | GroupCopy(..) => {
            created |= ensure_group(gfx, table, frame, b"panel/", size);
        }
        Mode(false, ..)
        | AffinePicture(false, ..)
        | GroupAlpha(false, ..)
        | GroupTransition(false, ..) => {
            created |= ensure_group(gfx, table, frame, b"panel/", size);
            created |= ensure_group(gfx, table, frame, b"panel/sub/", (2, 2));
        }
        Mode(true, ..) | AffinePicture(true, ..) | GroupAlpha(true, ..) => {
            created |= ensure_group(gfx, table, frame, b"sub/", (2, 2));
        }
        Transition(false, ..) => {
            created |= ensure_group(gfx, table, frame, b"panel/", size);
        }
        _ => {}
    }
    if created {
        if let Some(model) = model.as_deref_mut() {
            model.flush_ea();
        }
    }
}

fn send_step(gfx: &mut GfxState, table: &ParamTable, frame: u64, size: (usize, usize), step: Step) {
    prepare_step(gfx, table, frame, size, step, None);
    gfx.consume_events(&[event(table, frame, step)]);
}

fn send_step_model(
    gfx: &mut GfxState,
    table: &ParamTable,
    frame: u64,
    size: (usize, usize),
    model: &mut Model,
    step: Step,
) {
    prepare_step(gfx, table, frame, size, step, Some(model));
    gfx.consume_events(&[event(table, frame, step)]);
}

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    Unsupported(u32),
    Skipped(u32),
    History(usize),
    Missing(usize),
    Dimensions(usize, (usize, usize), (usize, usize)),
    Visibility(usize),
    MaskBinding(usize),
    Pixel {
        layer: usize,
        offset: usize,
        got: Option<u8>,
        expected: Option<u8>,
    },
    StaticFrame,
    RenderError,
}

fn compare(layer: usize, got: &[u8], expected: &[u8]) -> Result<(), Failure> {
    if got != expected {
        let offset = got
            .iter()
            .zip(expected)
            .position(|(a, b)| a != b)
            .unwrap_or(got.len().min(expected.len()));
        return Err(Failure::Pixel {
            layer,
            offset,
            got: got.get(offset).copied(),
            expected: expected.get(offset).copied(),
        });
    }
    Ok(())
}

fn check_state(gfx: &GfxState) -> Result<(), Failure> {
    let unsupported = gfx
        .diagnostics()
        .iter()
        .filter(|d| !matches!(d.severity, "Info" | "Verbose"))
        .map(|d| d.count)
        .sum();
    if unsupported != 0 {
        return Err(Failure::Unsupported(unsupported));
    }
    check_history(gfx.images().len() + gfx.copies().len() + gfx.screen_snapshot_requests() as usize)
}

fn check_history(history: usize) -> Result<(), Failure> {
    if history != 0 {
        return Err(Failure::History(history));
    }
    Ok(())
}

fn check_report(report: &RenderReport) -> Result<(), Failure> {
    let skipped = report.skipped_ops_total + report.skipped_text as u32;
    if skipped > 0 {
        return Err(Failure::Skipped(skipped));
    }
    if !report.failed_targets.is_empty()
        || !report.missing_assets.is_empty()
        || report.text_missing > 0
        || !report.text_diags.is_empty()
    {
        return Err(Failure::RenderError);
    }
    Ok(())
}

fn empty_store() -> TextureStore {
    TextureStore::new(
        Box::new(MemSource::new(Codec::Cp932)),
        Codec::Cp932,
        Vec::new(),
    )
}

struct Runner {
    linear: bool,
    table: ParamTable,
    soft: SoftRenderer,
    gpu: Option<WgpuRenderer>,
}

impl Runner {
    fn new(gpu: bool) -> Self {
        Self {
            linear: false,
            table: screen_copy_table(),
            soft: SoftRenderer::new(empty_store()),
            gpu: gpu.then(|| WgpuRenderer::new(empty_store()).unwrap()),
        }
    }

    fn publish_bitmap(&mut self, color: u32) {
        let pixels = bitmap_fixture(color);
        self.soft
            .textures_mut()
            .insert_rgba_with_alpha_channel(b"glyph", 2, 2, pixels.concat());
        if let Some(gpu) = &mut self.gpu {
            gpu.textures_mut()
                .insert_rgba_with_alpha_channel(b"glyph", 2, 2, pixels.concat());
        }
    }

    fn publish_mask(&mut self, color: u32) {
        let pixels = bitmap_fixture(color).concat();
        self.soft
            .textures_mut()
            .insert_rgba(b"mask", 2, 2, pixels.clone());
        if let Some(gpu) = &mut self.gpu {
            gpu.textures_mut().insert_rgba(b"mask", 2, 2, pixels);
        }
    }

    fn render(
        &mut self,
        frame: &CompositorFrame,
        model: &Model,
        gfx: &GfxState,
    ) -> Result<(), Failure> {
        let mut previous = None;
        for _ in 0..2 {
            let out = self.soft.render_frame(frame);
            check_report(&out.report)?;
            let gpu_screen = if let Some(gpu) = &mut self.gpu {
                let out = gpu.render_frame(frame).map_err(|_| Failure::RenderError)?;
                check_report(&out.report)?;
                Some(out.surface)
            } else {
                None
            };
            let screens = (out.surface, gpu_screen);
            if previous.as_ref().is_some_and(|prev| prev != &screens) {
                return Err(Failure::StaticFrame);
            }
            previous = Some(screens);
            for (i, expected) in model.layers.iter().enumerate() {
                if model.scale_bases[i].is_some() {
                    continue;
                }
                let Some(expected) = expected else { continue };
                let layer = gfx
                    .layer(&yu_gfx::path::normalize(NAMES[i], None, false).path)
                    .ok_or(Failure::Missing(i))?;
                if let TextureRef::Snapshot(id) = layer.texture {
                    compare(
                        i,
                        &self
                            .soft
                            .snapshot_surface(id)
                            .ok_or(Failure::Missing(i))?
                            .rgba,
                        expected,
                    )?;
                    if let Some(gpu) = &mut self.gpu {
                        compare(
                            i,
                            &gpu.read_snapshot(id).ok_or(Failure::Missing(i))?.rgba,
                            expected,
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    fn run(
        &mut self,
        size: (usize, usize),
        seed: u64,
        steps: &[Step],
    ) -> Result<(), (usize, Failure)> {
        self.run_stream(size, seed, steps.iter().copied(), Self::render)
    }

    fn reset_renderers(&mut self) {
        self.soft.reset();
        if let Some(gpu) = &mut self.gpu {
            gpu.reset();
            gpu.set_defer_snapshots(false);
        }
    }

    fn run_stream(
        &mut self,
        size: (usize, usize),
        seed: u64,
        steps: impl IntoIterator<Item = Step>,
        mut render: impl FnMut(&mut Self, &CompositorFrame, &Model, &GfxState) -> Result<(), Failure>,
    ) -> Result<(), (usize, Failure)> {
        let (w, h) = size;
        self.reset_renderers();
        let mut model = Model::new(size, seed);
        model.linear = self.linear;
        let mut config = GfxConfig::new(Viewport::new(w as u32, h as u32));
        if self.linear {
            config.filter.mag = yu_gfx::FilterMode::Linear;
            config.filter.min = yu_gfx::FilterMode::Linear;
        }
        let mut gfx = GfxState::new(self.table.clone(), config);
        let store = self
            .gpu
            .as_ref()
            .map_or_else(|| self.soft.textures(), WgpuRenderer::textures);
        gfx.set_resident_assets(store.resident_assets());
        gfx.set_text_rasterizer(|draw| {
            let glyph = *draw.bytes.first()?;
            let ink = [glyph, 85, 170, 128];
            Some(crate::engine::text_paint(vec![
                yu_render::core::GlyphPlacement {
                    x: draw.x as i32,
                    y: draw.y as i32,
                    blend: false,
                    image: Arc::new(yu_font::GlyphImage {
                        width: 2,
                        height: 2,
                        left: 0,
                        top: 0,
                        advance: 512,
                        rgba: [ink, [0; 4], [32, 64, 96, 255], ink].concat(),
                    }),
                },
            ]))
        });
        let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
        for (i, key) in NAMES.iter().enumerate() {
            gfx.set_asset_size(
                key,
                SizeU32 {
                    width: w as u32,
                    height: h as u32,
                },
            );
            self.soft
                .textures_mut()
                .insert_rgba(key, w as u32, h as u32, fixture(w, h, seed, i));
            if let Some(gpu) = &mut self.gpu {
                gpu.textures_mut()
                    .insert_rgba(key, w as u32, h as u32, fixture(w, h, seed, i));
            }
        }
        let mut frame = 1;
        gfx.consume_events(&[VmEvent::FrameStart { frame }]);
        let mut cold = None;
        let mut text_page_seq = 0u64;
        for (n, step) in steps.into_iter().enumerate() {
            model
                .execute(step)
                .unwrap_or_else(|| panic!("illegal test input at {n}: {step:?}"));
            match step {
                ColdBitmapAtlas(color) => {
                    let source = cold_glyph_source(b"cold.png", bitmap_fixture(color).concat());
                    source.connect_glyph_loader(&mut gfx);
                    cold = Some(source);
                }
                Picture { rgb, .. } | NestedImage(_, rgb, ..) => {
                    gfx.set_asset_size(
                        b"glyph",
                        SizeU32 {
                            width: 2,
                            height: 2,
                        },
                    );
                    self.publish_bitmap(rgb);
                }
                TransitionMask(color) => {
                    gfx.set_asset_size(
                        b"mask",
                        SizeU32 {
                            width: 2,
                            height: 2,
                        },
                    );
                    self.publish_mask(color);
                }
                BitmapAtlas(color) => {
                    cold = None;
                    self.publish_bitmap(color);
                }
                PageClear(i) => {
                    text_page_seq = text_page_seq.wrapping_add(1);
                    gfx.apply_text_frame(&yu_rt::text::TextFrame {
                        layer_id: NAMES[i].to_vec(),
                        output_mode: 1,
                        page_clear_seq: text_page_seq,
                        cursor_x: 0,
                        cursor_y: 0,
                        click: false,
                        bytes: Vec::new(),
                        flags: Vec::new(),
                        font: Default::default(),
                        first_step: 0,
                        total_steps: 1,
                        steps: vec![yu_rt::text::TextStep::PageClear],
                    });
                }
                BitmapEnd => cold = None,
                CellTint(_, gain) if model.layers[0].is_none() => {
                    let replacement = fixture(w, h, !u64::from(gain), 0);
                    self.soft.textures_mut().insert_rgba(
                        NAMES[0],
                        w as u32,
                        h as u32,
                        replacement.clone(),
                    );
                    if let Some(gpu) = &mut self.gpu {
                        gpu.textures_mut()
                            .insert_rgba(NAMES[0], w as u32, h as u32, replacement);
                    }
                }
                _ => {}
            }
            if !matches!(step, PageClear(_)) {
                send_step_model(&mut gfx, &self.table, frame, (w, h), &mut model, step);
            }

            check_state(&gfx).map_err(|err| (n, err))?;
            if matches!(step, FreezePicture(..)) {
                self.publish_bitmap(0x123456);
            }
            if let Some(source) = &cold {
                let mut bridge = source.0.borrow_mut();
                let store = bridge.soft.textures_mut();
                if store.decoded_count() != u64::from(model.pending_bitmap.is_none()) {
                    return Err((n, Failure::Missing(4)));
                }
                if matches!(step, ColdCellCopy(..) | ColdFullCopy(..)) {
                    store.insert_rgba(b"cold", 2, 2, OTHER.repeat(4));
                }
                if let BitmapTint(gain) = step {
                    store.insert_rgba(b"cold", 2, 2, bitmap_fixture(!gain).concat());
                }
            } else if let BitmapTint(gain) = step {
                self.publish_bitmap(!gain);
            }
            if model.tinted {
                let image = capture
                    .capture(&gfx, b"font")
                    .ok()
                    .flatten()
                    .ok_or((n, Failure::Missing(4)))?;
                compare(
                    4,
                    &image.rgba,
                    model.bitmap.as_ref().unwrap().as_flattened(),
                )
                .map_err(|err| (n, err))?;
            } else if matches!(step, BitmapEnd)
                && gfx
                    .layer(&yu_gfx::path::normalize(b"font", None, false).path)
                    .is_some()
            {
                return Err((n, Failure::Visibility(4)));
            }
            if let Mask(_, dst) = step {
                let target = gfx
                    .layer(&yu_gfx::path::normalize(NAMES[dst], None, false).path)
                    .ok_or((n, Failure::Missing(dst)))?;
                if target.mask.is_some() || !target.alpha_aware {
                    return Err((n, Failure::MaskBinding(dst)));
                }
            }
            if let Scale(i, (w, h), ..) | ScaleTo(_, i, (w, h), ..) = step {
                for (key, value) in [("SX", w), ("SY", h)] {
                    let result = gfx.query_info(
                        "CGINFO",
                        &[
                            arg(&self.table, "CGINFO", "ID", Value::Str(NAMES[i].to_vec())),
                            arg(&self.table, "CGINFO", key, Value::Int(1)),
                        ],
                    );
                    if result.ok() != Some(Value::Int(value as i64)) {
                        return Err((n, Failure::Missing(i)));
                    }
                }
            }
            if matches!(step, Render) {
                render(self, &gfx.frame(), &model, &gfx).map_err(|err| (n, err))?;
            }
            for (i, expected) in model.layers.iter().enumerate() {
                let layer = gfx.layer(&yu_gfx::path::normalize(NAMES[i], None, false).path);
                if layer.map(|l| (l.visible, i64::from(l.alpha)))
                    != expected
                        .as_ref()
                        .map(|_| (model.visible[i], model.alpha[i]))
                {
                    return Err((n, Failure::Visibility(i)));
                }
                let image = capture
                    .capture(&gfx, NAMES[i])
                    .map_err(|_| (n, Failure::Missing(i)))?;
                match (expected, image) {
                    (None, None) => {}
                    (Some(expected), Some(got)) => {
                        let actual = (got.width as usize, got.height as usize);
                        if actual != model.sizes[i] {
                            return Err((n, Failure::Dimensions(i, actual, model.sizes[i])));
                        }
                        compare(i, &got.rgba, expected).map_err(|err| (n, err))?
                    }
                    _ => return Err((n, Failure::Missing(i))),
                }
            }
            if matches!(step, Render) {
                frame += 1;
                gfx.consume_events(&[VmEvent::FrameStart { frame }]);
            }
        }
        Ok(())
    }
}

fn cold_full_copy_cases(runner: &mut Runner) {
    for attrs in [false, true] {
        for cross_frame in [false, true] {
            let mut steps = vec![ColdBitmapAtlas(0x81dc328a), ColdFullCopy(1, attrs)];
            if cross_frame {
                steps.push(Render);
            }
            steps.extend([BitmapEnd, Render, End(1)]);
            runner
                .run((3, 3), 42, &steps)
                .unwrap_or_else(|err| panic!("{steps:?}: {err:?}"));
        }
    }
}

#[test]
fn cold_full_copy_freezes_pixels_without_history() {
    cold_full_copy_cases(&mut Runner::new(false));
}

fn size4_direct_cases(runner: &mut Runner) {
    for size in SIZES {
        for region in [None, Some([0, 0, size.0 as i64 - 1, size.1 as i64 - 1])] {
            for cross_frame in [false, true] {
                for chain in [false, true] {
                    let mut steps = vec![Create(0), Scale4(0, (5, 4), region)];
                    if chain {
                        steps.push(Scale(0, (3, 3), true, None));
                    }
                    if cross_frame {
                        steps.push(Render);
                    }
                    if chain || region.is_some() {
                        steps.extend([Copy(0, 1, false, None), Modify(0, H)]);
                    }
                    steps.extend([Render, End(0)]);
                    if chain || region.is_some() {
                        steps.push(End(1));
                    }
                    runner
                        .run(size, 42, &steps)
                        .unwrap_or_else(|err| panic!("{steps:?}: {err:?}"));
                }
            }
        }
    }
}

#[test]
fn size4_zero_ratio_then_identity_scale_model() {
    let mut model = Model::new((3, 3), 42);
    model.execute(Create(0)).unwrap();
    let before = model.layers[0].clone().unwrap();
    model.execute(Scale4(0, (5, 4), None)).unwrap();
    assert_eq!(model.layers[0].as_ref(), Some(&before));
    model.execute(Scale(0, (3, 3), true, None)).unwrap();
    assert_eq!(model.layers[0].as_ref(), Some(&before));
}

#[test]
fn size4_scales_freeze_without_history() {
    size4_direct_cases(&mut Runner::new(false));
}

fn direct_changes(runner: &mut Runner, solid: bool) {
    for size in SIZES {
        let (w, h) = (size.0 as i64, size.1 as i64);
        let paints = [None, Some([-1, 1, w - 2, h]), Some([w, 0, w + 1, h])]
            .into_iter()
            .flat_map(|rect| {
                [
                    Paint(1, 0x3a0945be, rect),
                    Paint(2, 0x4f, rect),
                    Paint(3, 0x517bd207, rect),
                ]
            });
        for change in [H, V, Invert].into_iter().chain(paints) {
            for visible in [false, true] {
                for cross_frame in [false, true] {
                    for shared in [false, true] {
                        let mut steps = if solid {
                            vec![Canvas(0, size), Modify(0, Paint(3, 0x823591ec, None))]
                        } else {
                            vec![Create(0)]
                        };
                        steps.push(Show(0, visible));
                        if shared {
                            steps.push(Copy(0, 1, true, None));
                        }
                        if cross_frame {
                            steps.push(Render);
                        }
                        steps.extend([
                            Modify(0, change),
                            Copy(0, 2, false, None),
                            Render,
                            Modify(0, change),
                            Render,
                            End(0),
                            Create(0),
                            Render,
                        ]);
                        if let Err((n, err)) = runner.run(size, 42, &steps) {
                            panic!(
                                "size={size:?}, step={n} {:?}: {err:?}, trace={steps:?}",
                                steps[n]
                            );
                        }
                    }
                }
            }
        }
    }
}

fn scale_cases(runner: &mut Runner) {
    for size in SIZES {
        let (w, h) = size;
        for linear in [false, true] {
            let right = w as i64 - 1;
            let bottom = h as i64 - 1;
            for (dst, region) in [
                (size, None),
                ((w + 2, h + 1), None),
                ((2, 2), None),
                ((1, h), None),
                ((w, 1), None),
                (size, Some([1, 1, right, bottom])),
                ((w + 2, h + 1), Some([-1, 0, right, bottom + 1])),
                ((2, 2), Some([0, 0, right, bottom])),
                ((1, h), Some([right, 0, right, bottom])),
                ((w, 1), Some([right + 1, -2, right + 2, -1])),
            ] {
                for (i, setup) in [
                    (0, vec![Create(0)]),
                    (
                        0,
                        vec![Canvas(0, size), Modify(0, Paint(3, 0x82549be6, None))],
                    ),
                    (1, vec![Create(0), Copy(0, 1, true, None), End(0)]),
                    (
                        1,
                        vec![
                            Create(0),
                            Copy(0, 1, false, Some([1, 1, w as i64 - 1, h as i64 - 1])),
                            End(0),
                        ],
                    ),
                ] {
                    for visible in [true, false] {
                        for cross_frame in [true, false] {
                            let mut steps = setup.clone();
                            steps.extend([Show(i, visible), Copy(i, 2, true, None)]);
                            if cross_frame {
                                steps.push(Render);
                            }
                            steps.extend([
                                Scale(i, dst, linear, region),
                                Copy(i, 3, false, None),
                                Render,
                                Scale(i, size, !linear, None),
                                Render,
                                End(i),
                                Render,
                            ]);
                            if let Err((n, err)) = runner.run(size, 42, &steps) {
                                panic!(
                                    "size={size:?}, step={n} {:?}: {err:?}, trace={steps:?}",
                                    steps[n]
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

fn cross_scale_cases(runner: &mut Runner) {
    for size in SIZES {
        let (w, h) = size;
        for linear in [false, true] {
            for rect in [None, Some([-1, 1, w as i64 - 1, h as i64])] {
                for (src, setup) in [
                    (0, vec![Create(0)]),
                    (
                        0,
                        vec![Canvas(0, size), Modify(0, Paint(3, 0x6c47a3d9, None))],
                    ),
                    (1, vec![Create(0), Copy(0, 1, true, None), End(0)]),
                    (
                        1,
                        vec![
                            Create(0),
                            Copy(0, 1, false, Some([1, 0, w as i64, h as i64 - 2])),
                            End(0),
                        ],
                    ),
                ] {
                    for prior in [
                        vec![],
                        vec![Create(2)],
                        vec![Canvas(2, size), Modify(2, Paint(3, 0x78dd42ef, None))],
                        vec![Copy(src, 2, true, None)],
                    ] {
                        for visible in [false, true] {
                            for cross_frame in [false, true] {
                                let mut steps = setup.clone();
                                steps.push(Show(src, visible));
                                steps.extend_from_slice(&prior);
                                if !prior.is_empty() {
                                    steps.extend([Show(2, !visible), Copy(2, 3, false, None)]);
                                }
                                if cross_frame {
                                    steps.push(Render);
                                }
                                steps.extend([
                                    ScaleTo(src, 2, (w + 2, 2), linear, rect),
                                    Modify(src, Invert),
                                    End(src),
                                    Create(src),
                                    Render,
                                    Scale(2, (2, h + 1), !linear, None),
                                    Render,
                                    ScaleTo(2, src, size, linear, rect),
                                    End(2),
                                    Render,
                                ]);
                                if let Err((n, err)) = runner.run(size, 42, &steps) {
                                    panic!(
                                        "size={size:?}, step={n} {:?}: {err:?}, trace={steps:?}",
                                        steps[n]
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn mismatched_mask_rejects_write_and_keeps_known_pixels() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let mut store = empty_store();
    let original = fixture(3, 3, 42, 0);
    store.insert_rgba(b"A", 3, 3, original.clone());
    gfx.set_resident_assets(store.resident_assets());
    let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
    for step in [
        Create(0),
        Copy(0, 1, true, None),
        Scale(1, (1, 3), false, None),
        Mask(1, 0),
    ] {
        gfx.consume_events(&[event(&table, 1, step)]);
    }
    assert!(gfx
        .diagnostics()
        .iter()
        .any(|d| d.code == "gfx.mask.unsupported" && d.detail.contains("gfx.mask.size.mismatch")));
    assert!(gfx.images().is_empty());
    assert_eq!(capture.capture(&gfx, b"A").unwrap().unwrap().rgba, original);
}

fn mask_cases(runner: &mut Runner) {
    for size in SIZES {
        for (src, setup) in [
            (0, vec![Create(0)]),
            (
                0,
                vec![Canvas(0, size), Modify(0, Paint(3, 0x001afa47, None))],
            ),
            (1, vec![Create(0), Copy(0, 1, true, None), End(0)]),
            (
                1,
                vec![Create(0), Copy(0, 1, false, Some([1, 0, 2, 2])), End(0)],
            ),
        ] {
            let source_size = if setup
                .iter()
                .any(|step| matches!(step, Copy(_, _, _, Some(_))))
            {
                (2, 3)
            } else {
                size
            };
            let mut targets = vec![
                vec![
                    Canvas(2, source_size),
                    Modify(2, Paint(3, 0x81112233, None)),
                ],
                vec![Copy(src, 2, true, None)],
                vec![Copy(src, 2, false, None)],
            ];
            if source_size == size {
                targets.insert(0, vec![Create(2)]);
            }
            for target in targets {
                for visible in [true, false] {
                    for cross in [false, true] {
                        let mut steps = setup.clone();
                        steps.extend_from_slice(&target);
                        steps.extend([
                            Show(src, visible),
                            Show(2, !visible),
                            Alpha(src, 0),
                            Alpha(2, 129),
                            Copy(2, 3, false, None),
                        ]);
                        if cross {
                            steps.push(Render);
                        }
                        steps.extend([
                            Mask(src, 2),
                            Mask(src, 2),
                            Modify(src, Invert),
                            End(src),
                            Create(src),
                            Render,
                            Mask(2, 2),
                            Render,
                        ]);
                        if let Err((index, err)) = runner.run(size, 42, &steps) {
                            panic!("size={size:?} step={index} {err:?} trace={steps:?}");
                        }
                    }
                }
            }
        }
    }
}

fn parameterized(runner: &mut Runner) {
    for (w, h) in SIZES {
        for left in [0, 1, w - 1] {
            let rect = Some([left as i64, 0, (left + w) as i64, h as i64]);
            let steps = [
                Create(0),
                Copy(0, 1, true, None),
                ScaleTo(0, 2, (w + 1, h + 1), false, rect),
                Modify(0, Invert),
                ScaleTo(1, 3, (w + 1, h + 1), false, rect),
                End(1),
                Render,
            ];
            runner.run((w, h), 42, &steps).unwrap();
        }
    }
    mask_cases(runner);
    merge::cases(runner);
    cross_scale_cases(runner);
    scale_cases(runner);
    direct_changes(runner, false);
    direct_changes(runner, true);
    for size in SIZES {
        let (w, h) = (size.0 as i64, size.1 as i64);
        for region in [None, Some([1, -1, w, h - 2])] {
            for visible in [false, true] {
                for cross_frame in [false, true] {
                    for shared in [false, true] {
                        let mut steps = vec![
                            Create(0),
                            Show(0, visible),
                            Copy(0, 1, true, region),
                            Copy(0, 2, false, region),
                            End(0),
                        ];
                        if shared {
                            steps.push(Copy(1, 3, false, None));
                        }
                        if cross_frame {
                            steps.push(Render);
                        }
                        steps.extend([Create(0), Show(0, false), Show(2, false)]);
                        for op in [
                            H,
                            V,
                            Invert,
                            Paint(1, 0x00991230, Some([-1, 1, 1, h])),
                            Paint(2, 77, Some([0, 0, w - 1, h - 1])),
                            Paint(3, 0x315f6800, Some([1, 0, w - 1, h - 2])),
                        ] {
                            steps.extend([Modify(1, op), Render, Modify(1, op)]);
                        }
                        steps.extend([Modify(1, H), Modify(1, V), Render, Show(1, true), Render]);
                        if shared {
                            steps.extend([Modify(3, Invert), Render]);
                        }
                        if let Err((n, err)) = runner.run(size, 42, &steps) {
                            panic!("size={size:?}, region={region:?}, visible={visible}, cross_frame={cross_frame}, shared={shared}, step={n} {:?}: {err:?}",steps[n]);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn last_reader_releases_copies_from_an_earlier_frame() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    for step in [
        Create(0),
        Copy(0, 1, true, None),
        Copy(1, 2, false, None),
        End(1),
        Render,
    ] {
        gfx.consume_events(&[event(&table, 1, step)]);
    }
    assert_eq!(gfx.copies().len(), 2);
    gfx.consume_events(&[
        VmEvent::FrameStart { frame: 2 },
        event(&table, 2, End(2)),
        event(&table, 2, Render),
    ]);
    assert!(
        gfx.copies().is_empty(),
        "orphaned copies: {}",
        gfx.copies().len()
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn hidden_scaled_surface_uploads_only_when_read() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(5, 4)));
    let mut gpu = WgpuRenderer::new(empty_store()).unwrap();
    gpu.set_defer_snapshots(true);
    let input = fixture(3, 3, 42, 0);
    let expected = reference_scale(&input, (3, 3), (5, 4), true, None);
    gpu.textures_mut().insert_rgba(b"A", 3, 3, input);
    gfx.set_resident_assets(gpu.textures().resident_assets());
    let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
    for step in [
        Create(0),
        ScaleTo(0, 1, (5, 4), true, None),
        Show(1, false),
        End(0),
        Render,
    ] {
        gfx.consume_events(&[event(&table, 1, step)]);
    }
    let layer = gfx
        .layer(&yu_gfx::path::normalize(b"B", None, false).path)
        .unwrap();
    let TextureRef::Snapshot(id) = layer.texture else {
        panic!("expected a frozen scale")
    };
    for (frame, visible) in [(1, false), (2, true), (3, false), (4, true)] {
        if frame > 1 {
            gfx.consume_events(&[
                VmEvent::FrameStart { frame },
                event(&table, frame, Show(1, visible)),
                event(&table, frame, Render),
            ]);
        }
        check_state(&gfx).unwrap();
        check_report(&gpu.render_frame_streaming(&gfx.frame()).unwrap().report).unwrap();
        gpu.refresh_snapshot_registry();
        assert_eq!(gpu.has_snapshot(id), visible, "frame={frame}");
        if frame == 1 {
            assert_eq!(gpu.texture_inventory().asset_upload_bytes, 0);
        }
        if visible {
            assert_eq!(gpu.read_snapshot(id).unwrap().rgba, expected);
        }
        assert_eq!(capture.capture(&gfx, b"B").unwrap().unwrap().rgba, expected);
    }
}

#[test]
fn cross_scale_changes_pixels_but_preserves_target_file() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let mut store = empty_store();
    for (i, key) in NAMES.iter().take(2).enumerate() {
        store.insert_rgba(key, 3, 3, fixture(3, 3, 42, i));
    }
    gfx.set_resident_assets(store.resident_assets());
    let steps = [
        Create(0),
        Create(1),
        ScaleTo(0, 1, (6, 6), false, None),
        End(0),
        Copy(1, 2, false, None),
        ScaleTo(1, 3, (6, 6), true, None),
    ];
    for step in steps {
        gfx.consume_events(&[event(&table, 1, step)]);
        check_state(&gfx).unwrap();
    }
    for (i, file) in [(1, b"B".as_slice()), (2, b"B"), (3, b"")] {
        let query = |key| {
            gfx.query_info_with(
                "CGINFO",
                &[
                    arg(&table, "CGINFO", "ID", Value::Str(NAMES[i].to_vec())),
                    arg(&table, "CGINFO", key, Value::Int(1)),
                ],
                Some(&mut NoLookup),
            )
            .unwrap()
        };
        assert_eq!(query("MFILE"), Value::Str(file.to_vec()));
        assert_eq!(query("COLOR"), Value::Int(0x2ab538));
    }
}

#[test]
fn paint_queries_follow_the_current_surface_before_render() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let mut store = empty_store();
    store.insert_rgba(b"A", 3, 3, fixture(3, 3, 42, 0));
    gfx.set_resident_assets(store.resident_assets());
    for (create, file) in [(Create(0), b"A".to_vec()), (Canvas(0, (3, 3)), vec![])] {
        gfx.consume_events(&[event(&table, 1, create)]);
        for (change, expected) in [
            (Paint(3, 0x823591ec, None), 0x3591ec),
            (Paint(1, 0x090807, Some([0, 0, 0, 0])), 0x090807),
            (Paint(2, 12, Some([0, 0, 1, 1])), 0x090807),
        ] {
            gfx.consume_events(&[event(&table, 1, Modify(0, change))]);
            check_state(&gfx).unwrap();
            let query = |key| {
                gfx.query_info_with(
                    "CGINFO",
                    &[
                        arg(&table, "CGINFO", "ID", Value::Str(b"A".to_vec())),
                        arg(&table, "CGINFO", key, Value::Int(1)),
                    ],
                    Some(&mut NoLookup),
                )
                .unwrap()
            };
            assert_eq!(query("COLOR"), Value::Int(expected));
            assert_eq!(query("MFILE"), Value::Str(file.clone()));
            assert_eq!(query("SX"), Value::Int(3));
        }
        gfx.consume_events(&[event(&table, 1, End(0))]);
    }
}

#[test]
fn region_scale_samples_neighbors_and_zero_fills_out_of_range() {
    let input = [[0, 16, 32, 0], [80, 96, 112, 64], [240, 224, 208, 192]].concat();
    for (rect, linear, expected) in [
        ([1, 0, 1, 0], true, [[80, 96, 112, 64]; 2]),
        ([-1, 0, 0, 0], false, [[0; 4], [0, 16, 32, 0]]),
        ([2, 0, 3, 0], true, [[240, 224, 208, 192], [0; 4]]),
    ] {
        assert_eq!(
            reference_scale(&input, (3, 1), (2, 1), linear, Some(rect)),
            expected.concat(),
            "rect={rect:?} linear={linear}"
        );
    }
    let mut runner = Runner::new(false);
    for linear in [false, true] {
        let span = Some([i32::MIN as i64, 0, i32::MAX as i64, 2]);
        runner
            .run(
                (3, 3),
                42,
                &[Create(0), Scale(0, (3, 3), linear, span), Render],
            )
            .unwrap();
    }
}

#[test]
fn swap_keeps_scaled_dimensions_with_pixels() {
    let steps = [
        Create(0),
        Copy(0, 1, true, None),
        Copy(0, 2, false, Some([1, 0, 2, 2])),
        Scale(1, (4, 6), false, None),
        Swap(1, 2),
        Render,
        End(1),
        Render,
    ];
    Runner::new(false).run((3, 3), 42, &steps).unwrap();
}

#[test]
fn command_oracle() {
    parameterized(&mut Runner::new(false));
}

#[test]
#[ignore = "requires a GPU adapter"]
fn gpu_command_oracle() {
    let mut runner = Runner::new(true);
    parameterized(&mut runner);
    cropped_glyph_cases(&mut runner);
    cold_sheet_cases(&mut runner);
    unchanged_screen_cases(&mut runner);
    picture_cases(&mut runner, false);
    picture_cases(&mut runner, true);
    nested_cases(&mut runner);
    composite_alpha_cases(&mut runner);
    blend::cases(&mut runner);
    affine::cases(&mut runner);
    text::cases(&mut runner);
    transition::cases(&mut runner);
    region::cases(&mut runner);
    size4_direct_cases(&mut runner);
    cold_full_copy_cases(&mut runner);
    merge::glyph_cases(&mut runner);
    interleaved_draws(&mut runner);
    for seed in 0..32 {
        run_seed(&mut runner, seed);
    }
}

fn interleaved_draws(runner: &mut Runner) {
    for size in SIZES {
        for base in [
            vec![Create(0)],
            vec![Canvas(0, size)],
            vec![Create(1), Copy(1, 0, false, Some([1, 1, 2, 2])), End(1)],
        ] {
            for bitmap_first in [true, false] {
                let mut steps = base.clone();
                steps.extend([BitmapAtlas(0x4080ff), BitmapTint(0x80ff40)]);
                let text = Text(0, b'A', 0, 0);
                let glyph = BitmapDraw(0, 1, 0, false);
                let [first, second] = if bitmap_first {
                    [glyph, text]
                } else {
                    [text, glyph]
                };
                steps.extend([
                    first,
                    Copy(0, 2, true, None),
                    Render,
                    second,
                    Copy(0, 3, false, None),
                    BitmapEnd,
                    Text(0, b'B', -1, 1),
                    Render,
                    End(0),
                    Render,
                ]);
                runner
                    .run(size, 42, &steps)
                    .unwrap_or_else(|e| panic!("{steps:?}: {e:?}"));
            }
        }
    }
}

#[test]
fn shared_glyph_surface() {
    interleaved_draws(&mut Runner::new(false));
}

#[test]
fn plain_text_rewrites_restore_prior_glyph_in_draw_order() {
    let mut runner = Runner::new(false);
    for cross_frame in [false, true] {
        let mut steps = vec![
            Canvas(0, (3, 3)),
            Modify(0, Paint(3, 0xff000000, None)),
            Text(0, b'A', 0, 0),
            Text(0, b'B', 0, 0),
        ];
        if cross_frame {
            steps.push(Render);
        }
        steps.push(Text(0, b'A', 0, 0));
        runner.run((3, 3), 0, &steps).unwrap();
    }
}

fn deferred_composite_cases(runner: &mut Runner) {
    for screen in [false, true] {
        for read in [false, true] {
            runner.reset_renderers();
            if let Some(gpu) = &mut runner.gpu {
                gpu.set_defer_snapshots(true);
            }
            let mut gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
            gfx.set_resident_assets(runner.soft.textures().resident_assets());
            gfx.set_asset_size(
                b"glyph",
                SizeU32 {
                    width: 2,
                    height: 2,
                },
            );
            runner.publish_bitmap(0xdcad30);
            let source =
                Rc::downgrade(&runner.soft.textures_mut().resolve_shared(b"glyph").unwrap());
            let mut model = Model::new((3, 3), 0);
            let mut steps = if screen {
                vec![Canvas(0, (3, 3)), Modify(0, Paint(1, 0x0c2436, None))]
            } else {
                vec![Child(0, 0, 0, 0, true), Tint(0, 0x0c2436)]
            };
            steps.push(Picture {
                screen,
                rgb: 0xdcad30,
                x: 1,
                y: 1,
                z: 1,
            });
            if screen {
                steps.extend([ScreenCopy(false), End(0), End(1)]);
            } else {
                steps.extend([GroupCopy(3, false, None), DropGroup]);
            }
            steps.extend([
                Show(3, false),
                Render,
                Copy(3, 2, true, None),
                End(3),
                Render,
            ]);
            for step in steps {
                model.execute(step).unwrap();
                send_step_model(&mut gfx, &runner.table, 1, (3, 3), &mut model, step);
                check_state(&gfx).unwrap();
            }
            runner.publish_bitmap(0x123456);
            assert!(
                source.upgrade().is_some(),
                "unread COPY must pin its original input"
            );
            let frame = gfx.frame();
            let id = *frame.frozen_pixels.keys().next().unwrap();
            assert_eq!(frame.frozen_pixels.len(), 1);
            let frozen = &frame.frozen_pixels[&id];
            assert_eq!(
                frozen.size(),
                SizeU32 {
                    width: 3,
                    height: 3
                }
            );
            assert_eq!(*frozen, frozen.clone());
            assert_eq!(frozen.pending_depth(), 1);
            check_report(&runner.soft.render_frame(&frame).report).unwrap();
            if let Some(gpu) = &mut runner.gpu {
                gpu.render_frame_streaming(&frame).unwrap();
                assert!(!gpu.has_snapshot(id));
            }
            assert!(
                source.upgrade().is_some(),
                "hidden frame forced composition"
            );
            if read {
                let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
                let expected = model.layers[2].as_ref().unwrap();
                assert_eq!(
                    &capture.capture(&gfx, b"C").unwrap().unwrap().rgba,
                    expected
                );
                assert_eq!(frozen.pending_depth(), 0);
                assert!(
                    source.upgrade().is_none(),
                    "completed composition retained its input"
                );
                assert_eq!(&runner.soft.snapshot_surface(id).unwrap().rgba, expected);
                gfx.consume_events(&[
                    VmEvent::FrameStart { frame: 2 },
                    event(&runner.table, 2, Show(2, true)),
                    VmEvent::FrameEnd { frame: 2 },
                ]);
                runner.render(&gfx.frame(), &model, &gfx).unwrap();
            }
            drop(frame);
            gfx.consume_events(&[
                VmEvent::FrameStart { frame: 3 },
                event(&runner.table, 3, End(2)),
                VmEvent::FrameEnd { frame: 3 },
            ]);
            let last = gfx.frame();
            assert!(last.frozen_pixels.is_empty());
            runner.soft.render_frame(&last);
            assert!(
                source.upgrade().is_none(),
                "disposed version retained its input"
            );
        }
    }
}

#[test]
fn screen_contract_hashes_once_per_input_revision() {
    let runner = Runner::new(false);
    let mut gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    gfx.consume_events(&[event(&runner.table, 1, Canvas(0, (3, 3)))]);
    let builds = gfx.screen_contract_key_builds();
    let first = gfx.frame();
    let second = gfx.frame();
    assert_eq!(first.passes, second.passes);
    assert_eq!(gfx.screen_contract_key_builds(), builds + 1);
    assert!(gfx.screen_contract_key_cache_hits() >= 1);
    for _ in 0..8 {
        gfx.frame();
    }
    assert_eq!(gfx.screen_contract_key_builds(), builds + 1);
    gfx.consume_events(&[VmEvent::FrameStart { frame: 2 }]);
    gfx.frame();
    assert_eq!(gfx.screen_contract_key_builds(), builds + 2);
}

#[test]
fn deferred_composite_bounds_unread_screen_feedback() {
    let mut runner = Runner::new(false);
    let mut gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let mut model = Model::new((3, 3), 0);
    for step in [
        Canvas(0, (3, 3)),
        Modify(0, Paint(1, 0x0c2436, None)),
        ScreenTile(1, 1),
        Modify(1, Paint(1, 0xdcad30, None)),
        ScreenCopy(false),
        End(1),
        End(0),
    ] {
        model.execute(step).unwrap();
        gfx.consume_events(&[event(&runner.table, 1, step)]);
    }
    let path = yu_gfx::path::normalize(b"D", None, false).path;
    let mut checkpoints = 0;
    for _ in 0..40 {
        gfx.consume_events(&[event(&runner.table, 1, ScreenCopy(false))]);
        check_state(&gfx).unwrap();
        let depth = gfx.layer_surface(&path).unwrap().pending_depth();
        assert!(depth <= 16);
        checkpoints += usize::from(depth == 0);
    }
    assert_eq!(checkpoints, 2);
    gfx.consume_events(&[VmEvent::FrameEnd { frame: 1 }]);
    let frame = gfx.frame();
    assert_eq!(frame.frozen_pixels.len(), 1);
    runner.render(&frame, &model, &gfx).unwrap();
}

#[test]
fn deferred_composite_owns_inputs_until_read_or_release() {
    deferred_composite_cases(&mut Runner::new(false));
}

#[test]
#[ignore = "requires a GPU adapter"]
fn deferred_composite_gpu() {
    deferred_composite_cases(&mut Runner::new(true));
}

#[derive(Clone, Copy)]
enum PictureView {
    Resident,
    Frozen,
    Crop(Rect),
    Cell(Rect, u32),
}

impl PictureView {
    fn append(self, steps: &mut Vec<Step>, screen: bool) {
        let region = match self {
            Self::Resident => return,
            Self::Frozen => None,
            Self::Crop(rect) | Self::Cell(rect, _) => Some(rect),
        };
        steps.push(FreezePicture(screen, region));
        if let Self::Cell(_, gain) = self {
            steps.extend([
                ShowPicture(screen, false),
                TintPicture(screen, gain),
                ShowPicture(screen, true),
            ]);
        }
    }
}

fn composite_alpha_cases(runner: &mut Runner) {
    for alpha in [0, 1, 2, 63, 64, 127, 128, 129, 254, 255, 256] {
        for attrs in [false, true] {
            for kind in 0..4 {
                let screen = kind != 3;
                let mut steps = if screen {
                    vec![Canvas(0, (3, 3)), Modify(0, Paint(1, 0x173651, None))]
                } else {
                    vec![Child(0, 0, 0, 0, true), Tint(0, 0x173651)]
                };
                match kind {
                    0 => steps.extend([
                        Picture {
                            screen,
                            rgb: 0x835ad2,
                            x: 1,
                            y: 0,
                            z: 1,
                        },
                        Alpha(1, alpha),
                    ]),
                    1 => steps.extend([
                        ScreenTile(1, 0),
                        Modify(1, Paint(3, 0x81835ad2, None)),
                        Alpha(1, alpha),
                    ]),
                    _ => steps.extend([
                        NestedImage(screen, 0x835ad2, 0, 0),
                        PlaceGroup(screen, 1, 0, 1, true),
                        GroupAlpha(screen, alpha),
                    ]),
                }
                if attrs {
                    steps.push(Render);
                }
                if screen {
                    steps.extend([
                        ScreenCopy(attrs),
                        if kind == 2 { DropNested } else { End(1) },
                        End(0),
                    ]);
                } else {
                    steps.extend([
                        GroupCopy(3, attrs, None),
                        GroupAlpha(false, 256 - alpha),
                        GroupCopy(2, attrs, None),
                        DropGroup,
                    ]);
                }
                steps.push(Render);
                assert!(legal(&steps), "{steps:?}");
                runner
                    .run((3, 3), 42, &steps)
                    .unwrap_or_else(|err| panic!("{steps:?} {err:?}"));
            }
        }
    }
}

#[test]
fn composite_layer_alpha() {
    composite_alpha_cases(&mut Runner::new(false));
}

fn nested_cases(runner: &mut Runner) {
    for size in SIZES {
        for screen in [false, true] {
            for attrs in [false, true] {
                for (dx, dy, x, z, show) in [
                    (0, 0, 1, 1, true),
                    (-1, 0, 1, 0, true),
                    (1, 1, -1, -1, true),
                    (0, 0, 0, 1, false),
                ] {
                    let mut steps = if screen {
                        vec![Canvas(0, size), Modify(0, Paint(1, 0x173651, None))]
                    } else {
                        vec![Child(0, 0, 0, 0, true), Tint(0, 0x173651)]
                    };
                    steps.extend([
                        NestedImage(screen, 0x835ad2, dx, dy),
                        PlaceGroup(screen, x, 1, if screen { 1 } else { z }, show),
                        Render,
                    ]);
                    if screen {
                        steps.extend([ScreenCopy(attrs), DropNested, End(0)]);
                    } else {
                        steps.extend([
                            GroupCopy(3, attrs, Some([1, 0, 2, 2])),
                            NestedImage(false, 0x93dc26, 0, 0),
                            PlaceGroup(false, 1, 1, 1, true),
                            GroupCopy(2, attrs, None),
                            DropGroup,
                        ]);
                    }
                    steps.push(Render);
                    assert!(legal(&steps), "{steps:?}");
                    runner
                        .run(size, 42, &steps)
                        .unwrap_or_else(|err| panic!("{steps:?} {err:?}"));
                }
            }
        }
    }
}

#[test]
fn nested_group_shares_static_versions_until_input_replacement() {
    let mut runner = Runner::new(false);
    let mut gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    gfx.set_resident_assets(runner.soft.textures().resident_assets());
    gfx.set_asset_size(
        b"glyph",
        SizeU32 {
            width: 2,
            height: 2,
        },
    );
    runner.publish_bitmap(0x835ad2);
    let original = Rc::downgrade(&runner.soft.textures_mut().resolve_shared(b"glyph").unwrap());
    let apply = |gfx: &mut GfxState, step| {
        send_step(gfx, &runner.table, 1, (3, 3), step);
        check_state(gfx).unwrap();
    };
    for step in [
        Child(0, 0, 0, 0, true),
        Tint(0, 0x173651),
        NestedImage(false, 0x835ad2, 0, 0),
        PlaceGroup(false, 1, 1, 1, true),
        GroupCopy(2, false, None),
        GroupCopy(3, true, None),
    ] {
        apply(&mut gfx, step);
    }
    let get = |gfx: &GfxState, name| {
        gfx.layer_surface(&yu_gfx::path::normalize(name, None, false).path)
            .unwrap()
    };
    let first = get(&gfx, b"C");
    let second = get(&gfx, b"D");
    assert_eq!(first.pending_depth(), 2);
    assert_eq!(first, second);
    let old = first.to_texture();
    assert_eq!(second.pending_depth(), 0);
    runner.publish_bitmap(0xed3f92);
    assert!(original.upgrade().is_none());
    gfx.consume_events(&[event(&runner.table, 1, GroupCopy(3, false, None))]);
    check_state(&gfx).unwrap();
    assert_ne!(old.rgba, get(&gfx, b"D").to_texture().rgba);
    assert_eq!(old.rgba, get(&gfx, b"C").to_texture().rgba);
}

#[test]
fn nested_group_preserves_local_clip_order_and_frozen_pixels() {
    nested_cases(&mut Runner::new(false));
}

fn picture_cases(runner: &mut Runner, screen: bool) {
    for size in SIZES {
        for view in [
            PictureView::Resident,
            PictureView::Frozen,
            PictureView::Crop([1, 0, 1, 1]),
            PictureView::Cell([0, 1, 1, 1], 0x4080e0),
            PictureView::Cell([0, 0, 0, 1], 0xc06090),
        ] {
            for attrs in [false, true] {
                for x in [-1, 0, 1] {
                    let mut steps = if screen {
                        vec![Canvas(0, size), Modify(0, Paint(1, 0x0c2436, None))]
                    } else {
                        vec![Child(0, 0, 0, 0, true), Tint(0, 0x0c2436)]
                    };
                    steps.push(Picture {
                        screen,
                        rgb: 0xdcad30,
                        x,
                        y: 0,
                        z: if screen { 1 } else { x },
                    });
                    view.append(&mut steps, screen);
                    if !matches!(view, PictureView::Resident) {
                        steps.push(Render);
                    }
                    if screen {
                        steps.extend([ScreenCopy(attrs), End(1), End(0)]);
                    } else {
                        steps.extend([
                            GroupCopy(3, attrs, Some([0, 0, 2, 2])),
                            Tint(1, 0xff0000),
                            DropGroup,
                        ]);
                    }
                    steps.extend([Render, End(3), Render]);
                    assert!(legal(&steps), "{steps:?}");
                    runner
                        .run_stream(
                            size,
                            42,
                            steps.iter().copied(),
                            |runner, frame, model, gfx| {
                                if model.layers.iter().all(Option::is_none)
                                    && model.children.iter().all(Option::is_none)
                                {
                                    assert!(frame.frozen_pixels.is_empty());
                                }
                                runner.render(frame, model, gfx)
                            },
                        )
                        .unwrap_or_else(|err| panic!("{steps:?} {err:?}"));
                }
            }
        }
    }
}

#[test]
fn picture_group_copy() {
    picture_cases(&mut Runner::new(false), false);
}

#[test]
fn picture_screen_copy() {
    picture_cases(&mut Runner::new(false), true);
}

#[test]
fn screen_copy_after_unchanged_frame_freezes_without_backbuffer() {
    unchanged_screen_cases(&mut Runner::new(false));
}

fn unchanged_screen_cases(runner: &mut Runner) {
    for attrs in [true, false] {
        let steps = [
            Canvas(0, (3, 3)),
            Modify(0, Paint(1, 0x123456, None)),
            ScreenTile(1, 1),
            Modify(1, Paint(1, 0x654321, None)),
            Render,
            ScreenCopy(attrs),
            Modify(1, Invert),
            End(0),
            End(1),
            Render,
            End(3),
            Render,
        ];
        assert!(legal(&steps));
        runner
            .run_stream((3, 3), 0, steps, |runner, frame, model, gfx| {
                assert!(frame.screen_snapshots.is_empty());
                let live_layers = model.layers.iter().flatten().count();
                assert!(frame.frozen_pixels.len() <= live_layers);
                runner.render(frame, model, gfx)
            })
            .unwrap();
    }
}

#[test]
fn screen_snapshot_uses_command_pixels_and_survives_source_deletion() {
    let mut runner = Runner::new(false);
    for attrs in [true, false] {
        let steps = [
            Canvas(0, (3, 3)),
            Modify(0, Paint(1, 0xff0000, None)),
            Render,
            Modify(0, Paint(1, 0x00ff00, None)),
            ScreenTile(1, -1),
            Modify(1, Paint(1, 0x0000ff, None)),
            ScreenCopy(attrs),
            End(0),
            End(1),
            Render,
        ];
        assert!(legal(&steps));
        let mut model = Model::new((3, 3), 0);
        for step in steps {
            model.execute(step).unwrap();
        }
        let green = [0, 255, 0, 255];
        let blue = [0, 0, 255, 255];
        assert_eq!(
            model.layers[3],
            Some([green, blue, blue, green, green, green, green, green, green].concat())
        );
        runner.run((3, 3), 0, &steps).unwrap();
    }
}

/// `reverse/evidence/screen_copy_timing_vectors.json`: a layer-set CGACT flushes the root
/// tree's pending E/A and composes the set before COPY2 runs, so a screen COPY right after
/// `CG[E=0]` hides the foreground and one after a repaint shows the new pixels — the screen
/// as it stands at the command, never the previous frame end's buffer.
#[test]
fn screen_copy_is_the_composition_at_the_command_after_the_ea_flush() {
    let mut runner = Runner::new(false);
    let background = [0, 0, 255, 255];
    for hide in [true, false] {
        let mut steps = vec![
            Canvas(0, (3, 3)),
            Modify(0, Paint(1, 0x0000ff, None)),
            ScreenTile(0, 0),
            Modify(1, Paint(1, 0xff0000, None)),
            Render,
        ];
        if hide {
            steps.push(Show(1, false));
        } else {
            steps.extend([Modify(1, Paint(1, 0x00ff00, None))]);
        }
        steps.extend([ScreenCopy(false), End(0), End(1), Render]);
        for (n, step) in steps.iter().enumerate() {
            assert!(legal(&steps[..=n]), "illegal at {n}: {step:?}");
        }
        let mut model = Model::new((3, 3), 0);
        for step in &steps {
            model.execute(*step).unwrap();
        }
        // The 2x2 foreground tile covers the top-left four pixels unless it is hidden.
        let mut expected = vec![background; 9];
        if !hide {
            for at in [0, 1, 3, 4] {
                expected[at] = [0, 255, 0, 255];
            }
        }
        assert_eq!(
            model.layers[3],
            Some(expected.iter().flat_map(|px| px.iter().copied()).collect()),
            "{steps:?}"
        );
        runner.run((3, 3), 0, &steps).unwrap();
    }
}

/// Release-tier seed 47118280 (minimized): the SIZE2 reuse record keyed on the input's
/// buffer address, met layer 0's fresh buffer on the freed address of layer 2's old one and
/// left the old scaled pixels in place of the new scale.
#[test]
fn scale_reuse_follows_the_input_texture_not_a_recycled_buffer_address() {
    let steps = [
        Create(0),
        Copy(0, 1, true, None),
        Copy(0, 2, false, Some([-1, -1, 4, 0])),
        Copy(1, 3, false, None),
        Modify(3, Paint(1, 3444683611, Some([-2, -1, -1, 2]))),
        Scale(2, (6, 7), false, None),
        Render,
        Copy(3, 2, false, Some([2, 2, 4, 2])),
        Modify(3, Paint(1, 2459424661, Some([3, -2, 3, 2]))),
        Copy(2, 3, true, None),
        Scale(2, (4, 1), false, None),
        Rotate(3, 180),
        Render,
        Modify(0, Paint(1, 3258439103, Some([0, 1, 1, 3]))),
        Copy(0, 3, false, None),
        Modify(0, H),
        Copy(0, 3, true, Some([-1, 3, -1, 5])),
        Scale(0, (2, 3), false, Some([-1, 0, 4, 2])),
        ScaleTo(0, 2, (4, 1), false, None),
    ];
    assert!(legal(&steps));
    Runner::new(false)
        .run((4, 4), 47_118_280, &steps)
        .unwrap_or_else(|err| panic!("{err:?}"));
}

#[test]
fn reject_skips_unsupported_commands_and_pixel_corruption() {
    let mut runner = Runner::new(false);
    let gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let mut report = runner.soft.render_frame(&gfx.frame()).report;
    report.skipped_ops_total = 1;
    assert_eq!(check_report(&report), Err(Failure::Skipped(1)));
    assert!(matches!(
        compare(0, &[0; 4], &[0, 0, 0, 1]),
        Err(Failure::Pixel { offset: 3, .. })
    ));
    let mut gfx = gfx;
    gfx.consume_events(&[
        event(&runner.table, 1, Create(0)),
        call(
            1,
            "CGACT",
            vec![
                arg(&runner.table, "CGACT", "ID", Value::Str(b"A".to_vec())),
                arg(&runner.table, "CGACT", "HORIZONTAL", Value::Int(1)),
                arg(&runner.table, "CGACT", "X", Value::Int(1)),
            ],
        ),
    ]);
    assert!(matches!(check_state(&gfx), Err(Failure::Unsupported(_))));
    assert_eq!(check_history(1), Err(Failure::History(1)));
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 32) as u32
    }

    fn take(&mut self, n: usize) -> usize {
        self.next() as usize % n
    }

    fn rect(&mut self, (w, h): (usize, usize)) -> Rect {
        let mut axis = |n| {
            let a = self.take(n + 4) as i64 - 2;
            let b = self.take(n + 4) as i64 - 2;
            (a.min(b), a.max(b))
        };
        let (x, x2) = axis(w);
        let (y, y2) = axis(h);
        [x, y, x2, y2]
    }
}

fn consume_source(rng: &mut Rng, size: (usize, usize), src: usize, dst: usize) -> Step {
    match rng.take(10) {
        0 => Modify(src, H),
        1 => Modify(src, V),
        2 => Modify(src, Invert),
        3 | 4 => Copy(src, dst, rng.take(2) == 0, Some(rng.rect(size))),
        5 | 6 => Merge(
            src,
            dst,
            rng.take(2) == 0,
            rng.take(5) as i64 - 2,
            rng.take(5) as i64 - 2,
        ),
        7 => Mask(src, src),
        _ => {
            let size = (1 + rng.take(7), 1 + rng.take(6));
            Scale(src, size, rng.take(2) == 0, None)
        }
    }
}

fn source_mix(rng: &mut Rng, size: (usize, usize)) -> Vec<Step> {
    let mut steps = Vec::new();
    region::generate(rng, size, &mut steps);
    let (w, h) = size;
    let background = rng.next();
    steps.extend([
        Canvas(0, size),
        Modify(0, Paint(1, background, None)),
        Render,
        Modify(0, Paint(1, !background, None)),
        ScreenTile(rng.take(w + 1) as i64 - 1, rng.take(h + 1) as i64 - 1),
        Modify(1, Paint(1, rng.next(), None)),
    ]);
    if background & 2 != 0 {
        steps.push(Copy(1, 1, false, Some([1, 0, 1, 1])));
    }
    if background & 1 == 0 {
        steps.push(Render);
    }
    steps.extend([
        ScreenCopy(rng.take(2) == 0),
        Modify(0, Paint(1, background, None)),
        End(1),
        End(0),
        Canvas(0, size),
        Modify(0, Paint(3, rng.next(), None)),
    ]);
    let ch = b'A' + rng.take(26) as u8;
    let (x, y) = (rng.take(w + 1) as i64 - 1, rng.take(h + 1) as i64 - 1);
    steps.extend([
        Text(0, ch, x, y),
        Text(0, ch.to_ascii_lowercase(), x, y),
        PageClear(0),
        Copy(0, 1, rng.take(2) == 0, None),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([Text(0, ch, x, y), End(1), Create(2)]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.push(consume_source(rng, size, 3, 2));
    steps.push(Merge(3, 2, rng.take(2) == 0, 0, 0));
    let x = rng.take(w) as i64;
    let y = rng.take(h) as i64;
    let z = rng.take(3) as i64 - 1;
    steps.extend([
        Child(0, x, y, z, true),
        Tint(0, rng.next()),
        Child(
            1,
            x - rng.take(2) as i64,
            y - rng.take(2) as i64,
            0,
            rng.take(3) != 0,
        ),
        Tint(1, rng.next()),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    let crop = [
        rng.take(w) as i64,
        rng.take(h) as i64,
        w as i64 - 1,
        h as i64 - 1,
    ];
    steps.extend([
        GroupCopy(3, rng.take(2) == 0, Some(crop)),
        Tint(0, rng.next()),
        GroupCopy(1, rng.take(2) == 0, None),
        DropGroup,
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    let order = if rng.take(2) == 0 { [0, 1] } else { [1, 0] };
    for src in order {
        let dst = 2 + rng.take(2);
        steps.push(consume_source(rng, size, src, dst));
    }
    let (a, b) = (order[0], order[1]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        Merge(a, b, rng.take(2) == 0, rng.take(3) as i64 - 1, 0),
        Swap(0, 1),
        Copy(a, 2, false, None),
        End(a),
        Modify(2, [H, V, Invert][rng.take(3)]),
        Render,
        End(b),
        End(2),
        End(3),
    ]);
    let (x, y) = (rng.take(w + 1) as i64 - 1, rng.take(h + 1) as i64 - 1);
    let color = rng.next();
    let gain = rng.next() & 0xffffff;
    steps.extend([
        Canvas(0, size),
        Modify(0, Paint(3, rng.next(), None)),
        BitmapAtlas(color),
        BitmapTint(gain),
        BitmapDraw(0, x, y, rng.take(2) == 0),
        Copy(0, 1, rng.take(2) == 0, None),
        BitmapAtlas(!color),
        BitmapTint(rng.next() & 0xffffff),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        BitmapDraw(0, x, y, rng.take(2) == 0),
        Copy(0, 3, rng.take(2) == 0, None),
        BitmapEnd,
        Modify(0, Paint(3, 0, None)),
        BitmapAtlas(color),
        BitmapTint(gain),
        BitmapDraw(0, x, y, rng.take(2) == 0),
        BitmapEnd,
        Create(2),
        consume_source(rng, size, 0, 2),
        Render,
        End(0),
        End(2),
        Canvas(0, size),
        Create(2),
        ColdBitmapAtlas(rng.next()),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        BitmapTint(rng.next() & 0xffffff),
        BitmapDraw(0, x, y, rng.take(2) == 0),
        Copy(0, 1, rng.take(2) == 0, None),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        BitmapDraw(0, y, x, rng.take(2) == 0),
        BitmapEnd,
        consume_source(rng, size, 0, 2),
        Render,
        End(0),
        End(1),
        End(2),
        End(3),
    ]);
    let left = 1 + rng.take(w - 1);
    let top = rng.take(h);
    let cell = [
        left as i64,
        top as i64,
        (left + rng.take(w - left)) as i64,
        (top + rng.take(h - top)) as i64,
    ];
    steps.extend([
        Create(0),
        Copy(0, 1, rng.take(2) == 0, Some(cell)),
        Show(1, false),
        Copy(1, 3, false, None),
        End(0),
        CellTint(1, rng.next() & 0xffffff),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        Scale(
            1,
            (1 + rng.take(w + 2), 1 + rng.take(h + 2)),
            rng.take(2) == 0,
            None,
        ),
        Canvas(0, size),
        Modify(0, Paint(3, rng.next(), None)),
        CellDraw(1, 0, rng.take(2) == 0, x, y),
        End(1),
        Create(2),
        consume_source(rng, size, 0, 2),
        Render,
        End(0),
        End(2),
        End(3),
        ColdBitmapAtlas(rng.next()),
        ColdCellCopy(
            1,
            rng.take(2) == 0,
            [[1, 0, 1, 1], [0, 1, 1, 1], [1, 1, 1, 1]][rng.take(3)],
        ),
        BitmapEnd,
        Show(1, false),
        Copy(1, 3, false, None),
        CellTint(1, rng.next() & 0xffffff),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        Scale(1, size, rng.take(2) == 0, None),
        Canvas(0, size),
        CellDraw(1, 0, rng.take(2) == 0, 0, 0),
        End(1),
        Create(2),
        consume_source(rng, size, 0, 2),
        Render,
        End(0),
        End(2),
        End(3),
    ]);
    let alphas = merge::GLYPH_ALPHA;
    let src = alphas[rng.take(alphas.len())];
    let dst = alphas[rng.take(alphas.len() - usize::from(src == 256))];
    let (tx, ty) = (rng.take(w - 1) as i64, rng.take(h - 1) as i64);
    let ch = b'A' + rng.take(26) as u8;
    steps.extend([
        ColdBitmapAtlas(rng.next()),
        ColdCellCopy(1, rng.take(2) == 0, [0, 0, 0, 1]),
        BitmapEnd,
        Show(1, false),
        CellTint(1, rng.next() & 0xffffff),
        Alpha(1, src),
        Canvas(0, size),
        Modify(0, Paint(3, rng.next(), None)),
        Text(0, ch, tx, ty),
        Copy(0, 3, rng.take(2) == 0, None),
        Alpha(0, dst),
        Render,
        CellDraw(1, 0, rng.take(2) == 0, tx, ty),
        Copy(0, 2, rng.take(2) == 0, None),
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    if rng.take(2) == 0 {
        steps.push(Text(0, ch.to_ascii_lowercase(), tx, ty));
    } else {
        steps.push(consume_source(rng, size, 0, 2));
    }
    steps.extend([End(1), Render, End(0), End(2), End(3)]);
    if rng.take(2) == 0 {
        steps.push(Create(0));
    } else {
        steps.extend([
            Create(1),
            Copy(1, 0, rng.take(2) == 0, Some(rng.rect(size))),
            End(1),
        ]);
    }
    steps.extend([
        Text(0, ch, tx, ty),
        Copy(0, 3, rng.take(2) == 0, None),
        BitmapAtlas(rng.next()),
        BitmapTint(rng.next() & 0xffffff),
        BitmapDraw(0, tx, ty, rng.take(2) == 0),
        BitmapEnd,
    ]);
    if rng.take(2) == 0 {
        steps.push(Render);
    }
    steps.extend([
        Text(0, ch.to_ascii_lowercase(), tx, ty),
        Create(2),
        consume_source(rng, size, 0, 2),
        Priority(0, (background & 1) as u8),
        Render,
        End(0),
        End(2),
        End(3),
    ]);
    for screen in [false, true] {
        if screen {
            steps.extend([Canvas(0, size), Modify(0, Paint(1, rng.next(), None))]);
        } else {
            steps.extend([Child(0, 0, 0, 0, true), Tint(0, rng.next())]);
        }
        steps.push(Picture {
            screen,
            rgb: rng.next(),
            x: rng.take(w + 1) as i64 - 1,
            y: rng.take(h + 1) as i64 - 1,
            z: if screen { 1 } else { rng.take(3) as i64 - 1 },
        });
        let rect = [[0, 1, 1, 1], [1, 0, 1, 1], [1, 1, 1, 1], [0, 0, 0, 1]][rng.take(4)];
        let view = match rng.take(4) {
            0 => PictureView::Resident,
            1 => PictureView::Frozen,
            2 => PictureView::Crop(rect),
            _ => PictureView::Cell(rect, rng.next() & 0xffffff),
        };
        view.append(&mut steps, screen);
        if rng.take(2) == 0 {
            steps.push(Render);
        }
        let attrs = rng.take(2) == 0;
        if screen {
            steps.extend([ScreenCopy(attrs), End(1), End(0)]);
        } else {
            steps.extend([GroupCopy(3, attrs, None), Tint(1, rng.next()), DropGroup]);
        }
        steps.extend([
            Create(2),
            consume_source(rng, size, 3, 2),
            Render,
            End(2),
            End(3),
        ]);
    }
    for screen in [false, true] {
        if screen {
            steps.extend([Canvas(0, size), Modify(0, Paint(1, rng.next(), None))]);
        } else {
            steps.extend([Child(0, 0, 0, 0, true), Tint(0, rng.next())]);
        }
        let dx = rng.take(3) as i64 - 1;
        let dy = rng.take(3) as i64 - 1;
        let x = rng.take(w - 1) as i64;
        let y = rng.take(h - 1) as i64;
        steps.extend([
            NestedImage(screen, rng.next(), dx, dy),
            PlaceGroup(screen, x, y, 1, true),
        ]);
        if rng.take(2) == 0 {
            steps.push(Render);
        }
        let attrs = rng.take(2) == 0;
        if screen {
            steps.extend([ScreenCopy(attrs), DropNested, End(0)]);
        } else {
            steps.extend([GroupCopy(3, attrs, None), DropGroup]);
        }
        steps.extend([
            Create(2),
            consume_source(rng, size, 3, 2),
            Render,
            End(2),
            End(3),
        ]);
    }
    for kind in 0..4 {
        let screen = kind != 3;
        if screen {
            steps.extend([Canvas(0, size), Modify(0, Paint(1, rng.next(), None))]);
        } else {
            steps.extend([Child(0, 0, 0, 0, true), Tint(0, rng.next())]);
        }
        let alpha = 1 + rng.take(254) as i64;
        let x = rng.take(w - 1) as i64;
        let y = rng.take(h - 1) as i64;
        match kind {
            0 => steps.extend([
                Picture {
                    screen,
                    rgb: rng.next(),
                    x,
                    y,
                    z: 1,
                },
                Alpha(1, alpha),
            ]),
            1 => steps.extend([
                ScreenTile(x, y),
                Modify(1, Paint(3, rng.next(), None)),
                Alpha(1, alpha),
            ]),
            _ => steps.extend([
                NestedImage(screen, rng.next(), 0, 0),
                PlaceGroup(screen, x, y, 1, true),
                GroupAlpha(screen, alpha),
            ]),
        }
        if rng.take(2) == 0 {
            steps.push(Render);
        }
        let attrs = rng.take(2) == 0;
        if screen {
            steps.extend([
                ScreenCopy(attrs),
                if kind == 2 { DropNested } else { End(1) },
                End(0),
            ]);
        } else {
            steps.extend([GroupCopy(3, attrs, None), DropGroup]);
        }
        steps.extend([
            Create(2),
            consume_source(rng, size, 3, 2),
            Render,
            End(2),
            End(3),
        ]);
    }
    blend::generate(rng, size, &mut steps);
    affine::generate(rng, size, &mut steps);
    text::generate(rng, size, &mut steps);
    transition::generate(rng, size, &mut steps);
    steps
}

fn generate(seed: u64, size: (usize, usize)) -> Vec<Step> {
    let mut rng = Rng(seed);
    let mut steps = vec![
        Create(0),
        Copy(0, 1, true, None),
        Copy(0, 2, false, Some(rng.rect(size))),
        Copy(1, 3, false, None),
    ];
    for _ in 0..(8 + rng.take(17)) {
        let a = 1 + rng.take(3);
        let b = 1 + rng.take(3);
        let step = match rng.take(15) {
            13 => Scale(
                a,
                (1 + rng.take(8), 1 + rng.take(7)),
                rng.take(2) == 0,
                None,
            ),
            14 => Scale(
                0,
                (1 + rng.take(8), 1 + rng.take(7)),
                rng.take(2) == 0,
                None,
            ),
            0 => Modify(a, H),
            1 => Modify(a, V),
            2 => Modify(a, Invert),
            3..=5 => Modify(
                a,
                Paint(1 + rng.take(3) as u8, rng.next(), Some(rng.rect(size))),
            ),
            6 => Copy(a, b, true, None),
            7 => Copy(a, b, false, Some(rng.rect(size))),
            8 if a != b => Swap(a, b),
            9 => Show(a, rng.take(2) == 0),
            10 => {
                steps.extend([End(0), Create(0)]);
                Copy(0, b, false, None)
            }
            11 => {
                steps.push(End(a));
                Copy(0, a, true, Some(rng.rect(size)))
            }
            _ => Render,
        };
        steps.push(step);
    }
    for _ in 0..2 {
        steps.push(Rotate(1 + rng.take(3), [0, 180, -45][rng.take(3)]));
    }
    steps.push(Render);
    if rng.take(2) == 0 {
        steps.extend([
            End(0),
            Canvas(0, size),
            Modify(0, Paint(3, 0x823591ec, None)),
        ]);
    }
    for _ in 0..3 {
        let dst = 1 + rng.take(3);
        let rect = (rng.take(4) != 0).then(|| rng.rect(size));
        let paint = Paint(1 + rng.take(3) as u8, rng.next(), rect);
        steps.extend([Modify(0, paint), Copy(0, dst, false, None)]);
        steps.push(Modify(0, [H, V, Invert][rng.take(3)]));
        steps.push(Copy(0, dst, rng.take(2) == 0, Some(rng.rect(size))));
    }
    let target = rng.take(4);
    let scaled = (1 + rng.take(8), 1 + rng.take(7));
    steps.push(Scale(
        target,
        scaled,
        rng.take(2) == 0,
        Some(rng.rect(size)),
    ));
    steps.push(Copy(target, 1 + rng.take(3), false, None));
    let dst = 1 + rng.take(3);
    let rect = (rng.take(2) == 0).then(|| rng.rect(size));
    steps.extend([
        ScaleTo(
            0,
            dst,
            (1 + rng.take(8), 1 + rng.take(7)),
            rng.take(2) == 0,
            rect,
        ),
        Alpha(0, rng.take(257) as i64),
        Alpha(dst, rng.take(257) as i64),
        Merge(
            0,
            dst,
            rng.take(2) == 0,
            rng.take(7) as i64 - 3,
            rng.take(7) as i64 - 3,
        ),
        Merge(dst, dst, rng.take(2) == 0, 1, -1),
        Copy(dst, 0, false, Some(rng.rect(size))),
        Modify(0, Invert),
        Mask(0, 0),
        End(0),
        Alpha(0, 0),
        Show(0, false),
        Render,
        End(1),
        End(2),
        End(3),
    ]);
    steps.extend(source_mix(&mut rng, size));
    steps
}

fn legal(steps: &[Step]) -> bool {
    let mut live = [false; 4];
    let mut children = [0; 2];
    let mut nested_screen = false;
    #[derive(Clone, Copy, PartialEq)]
    enum Font {
        Cold,
        Ready,
        Copied,
        Tinted,
    }
    let mut font = None;
    let mut cells = [None; 4];
    for (index, &step) in steps.iter().enumerate() {
        match step {
            Copy(_, i, _, Some(_)) => cells[i] = Some(false),
            Swap(a, b) => cells.swap(a, b),
            End(i)
            | Create(i)
            | Canvas(i, _)
            | Modify(i, _)
            | Copy(_, i, ..)
            | ScaleTo(_, i, ..)
            | Merge(_, i, ..)
            | Mask(_, i)
            | CellDraw(_, i, ..)
            | Text(i, ..)
            | PageClear(i)
            | BitmapDraw(i, ..)
            | Priority(i, ..)
            | Rotate(i, ..)
            | GroupCopy(i, ..) => cells[i] = None,
            ScreenTile(..) => cells[1] = None,
            ScreenCopy(_) | ScreenCopyRegion(..) => cells[3] = None,
            _ => {}
        }
        match step {
            BitmapAtlas(_) => font = Some(Font::Ready),
            ColdBitmapAtlas(_) => font = Some(Font::Cold),
            ColdCellCopy(i, ..) | ColdFullCopy(i, ..) if font == Some(Font::Cold) => {
                font = Some(Font::Copied);
                live[i] = true;
                cells[i] = Some(false);
            }
            BitmapTint(_) if matches!(font, Some(Font::Cold | Font::Ready)) => {
                font = Some(Font::Tinted)
            }
            BitmapDraw(i, ..) if live[i] && font == Some(Font::Tinted) => {}
            BitmapEnd if font.is_some() => font = None,
            CellTint(i, _) if live[i] && cells[i] == Some(false) => cells[i] = Some(true),
            CellDraw(src, dst, ..)
                if live[src] && live[dst] && src != dst && cells[src] == Some(true) => {}
            NestedImage(false, ..) if matches!(children[1], 0 | 6) => children[1] = 5,
            PlaceGroup(false, ..) if children[1] == 5 => children[1] = 6,
            NestedImage(true, ..)
                if live == [true, false, false, false] && children == [0; 2] && !nested_screen =>
            {
                nested_screen = true
            }
            PlaceGroup(true, ..) if matches!(steps[..index], [.., NestedImage(true, ..)]) => {}
            GroupAlpha(false, _) | Mode(false, _) | AffinePicture(false, ..)
                if children[1] == 6 => {}
            AffinePicture(true, ..)
                if live[1]
                    && matches!(
                        steps[..index],
                        [.., Picture { screen: true, .. }] | [.., FreezePicture(true, _)]
                    ) => {}
            Mode(true, _) if live[1] && matches!(steps[..index], [.., Alpha(1, _)]) => {}
            GroupAlpha(true, _)
                if nested_screen && matches!(steps[..index], [.., PlaceGroup(true, ..)]) => {}
            // The model tracks the screen group only after `PlaceGroup` has placed it; a
            // screen copy during the nested build stays outside the matrix.
            // The parent set `sub/` is created explicitly before its child command.
            ScreenCopy(_)
                if nested_screen
                    && children == [0; 2]
                    && live == [true, false, false, false]
                    && matches!(
                        steps[..index],
                        [
                            ..,
                            PlaceGroup(true, ..) | GroupAlpha(true, _) | GroupTransition(true, ..)
                        ] | [.., PlaceGroup(true, ..) | GroupAlpha(true, _), Render]
                    ) =>
            {
                live[3] = true
            }
            DropNested if nested_screen => nested_screen = false,
            Picture { screen: false, .. } if children[1] == 0 => children[1] = 3,
            Picture { screen: true, .. } | ScreenTile(..)
                if live == [true, false, false, false] =>
            {
                live[1] = true
            }
            FreezePicture(false, _) if children[1] == 3 => children[1] = 4,
            FreezePicture(true, _)
                if live[1] && matches!(steps[..index], [.., Picture { screen: true, .. }]) => {}
            ShowPicture(s, false) if matches!(steps[..index], [.., FreezePicture(p, Some(_))] if p == s) =>
                {}
            TintPicture(s, _) if matches!(steps[..index], [.., ShowPicture(p, false)] if p == s) => {
            }
            ShowPicture(s, true) if matches!(steps[..index], [.., TintPicture(p, _)] if p == s) => {
            }
            ScreenCopy(_) | ScreenCopyRegion(..)
                if live == [true, true, false, false] && children == [0; 2] =>
            {
                // The copy composes the layers as they stand at the command (after the E/A
                // flush), so frame ends, visibility/alpha changes and a repaint of the
                // picture may follow the shape below before the copy.
                let prefix = match &steps[..index] {
                    [rest @ .., Render, Modify(1, Paint(1 | 3, _, None))] => rest,
                    prefix => prefix,
                };
                let mut prefix = prefix;
                while let [rest @ .., Render | Show(..) | Alpha(..)] = prefix {
                    prefix = rest;
                }
                let prefix = match prefix {
                    [rest @ .., AffinePicture(true, ..)] => rest,
                    [rest @ .., Alpha(1, _), Mode(true, _)] | [rest @ .., Alpha(1, _)] => rest,
                    [rest @ .., ShowPicture(true, false), TintPicture(true, _), ShowPicture(true, true)] => {
                        rest
                    }
                    _ => prefix,
                };
                let prefix = match prefix {
                    [rest @ .., FreezePicture(true, _) | Copy(1, 1, false, Some(_))] => rest,
                    _ => prefix,
                };
                if !matches!(
                    prefix,
                    [
                        ..,
                        Modify(0, Paint(1, _, None)),
                        ScreenTile(..),
                        Modify(1, Paint(1 | 3, _, None))
                    ] | [
                        ..,
                        Modify(0, Paint(1, _, None)),
                        Picture { screen: true, .. }
                    ]
                ) {
                    return false;
                }
                live[3] = true
            }
            GroupText(_) if children[1] == 2 => {}
            GroupBitmap if children[1] == 2 && font == Some(Font::Tinted) => {}
            TransitionMask(_) if !live[2] && (live[1] || children[1] == 2) => live[2] = true,
            Transition(true, ..) if live[1] && live[2] => {}
            Transition(false, ..) if children[1] == 2 && live[2] => {}
            GroupTransition(true, ..) if nested_screen && live[2] => {}
            GroupTransition(false, ..) if children[1] == 6 && live[2] => {}
            Child(i, ..) if children[i] == 0 => children[i] = 1,
            Tint(i, _) if children[i] > 0 => children[i] = 2,
            GroupCopy(i, ..) if children.iter().all(|&state| state >= 2 && state != 5) => {
                live[i] = true
            }
            DropGroup if children != [0; 2] => children = [0; 2],
            Text(i, ..) | PageClear(i) if live[i] => {}
            Create(i) | Canvas(i, _) if !live[i] => live[i] = true,
            End(i) if live[i] => live[i] = false,
            Copy(a, b, ..) | ScaleTo(a, b, ..) if live[a] => live[b] = true,
            Modify(i, _) | Priority(i, ..) | Rotate(i, ..) | Scale(i, ..) | Scale4(i, ..)
                if live[i] => {}
            Show(_, _) | Alpha(_, _) => {}
            Swap(a, b) | Merge(a, b, ..) | Mask(a, b) if live[a] && live[b] => {}
            Render => {}
            _ => return false,
        }
    }
    true
}

fn minimize(mut steps: Vec<Step>, mut reproduces: impl FnMut(&[Step]) -> bool) -> Vec<Step> {
    let mut span = steps.len() / 2;
    while span > 0 {
        let mut i = 0;
        while i + span <= steps.len() {
            let mut shorter = steps.clone();
            shorter.drain(i..i + span);
            if legal(&shorter) && reproduces(&shorter) {
                steps = shorter;
                i = 0;
            } else {
                i += 1;
            }
        }
        span /= 2;
    }
    steps
}

fn run_seed(runner: &mut Runner, seed: u64) {
    let mut stats = campaign::Stats::default();
    if let Err(detail) = check_seed(runner, seed, &mut stats) {
        panic!("{detail}");
    }
}

fn check_seed(runner: &mut Runner, seed: u64, stats: &mut campaign::Stats) -> Result<(), String> {
    let size = SIZES[(seed % 3) as usize];
    let steps = generate(seed, size);
    if let Err((index, err)) = runner.run(size, seed, &steps) {
        stats.record(&steps[..=index]);
        let minimal = minimize(steps[..=index].to_vec(), |trial| {
            let mut model = Model::new(size, seed);
            trial.iter().all(|&step| model.execute(step).is_some())
                && runner
                    .run(size, seed, trial)
                    .is_err_and(|(_, other)| other == err)
        });
        let backend = if runner.gpu.is_some() { "gpu" } else { "soft" };
        let frame = 1 + steps[..index]
            .iter()
            .filter(|s| matches!(s, Render))
            .count();
        let detail = format!("YU_MATRIX_SEED={seed} backend={backend} size={size:?} frame={frame} step={index} failure={err:?}\n{minimal:#?}");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../target/render-failures");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{backend}-{seed}.txt")), &detail).unwrap();
        return Err(detail);
    }
    stats.record(&steps);
    Ok(())
}

fn cropped_glyph_cases(runner: &mut Runner) {
    for size in SIZES {
        for attrs in [true, false] {
            for linear in [false, true] {
                for second in [false, true] {
                    let steps = [
                        Create(0),
                        Copy(0, 1, attrs, Some([1, 1, 2, 2])),
                        Show(1, false),
                        Copy(1, 3, false, None),
                        End(0),
                        Render,
                        CellTint(1, 0xff407f),
                        Canvas(0, size),
                        Modify(0, Paint(3, 0x892248a1, None)),
                        CellDraw(1, 0, second, 1, 0),
                        Copy(0, 2, true, None),
                        Scale(1, (5, 4), linear, None),
                        Render,
                        CellDraw(1, 0, second, -1, 1),
                        End(1),
                        Render,
                    ];
                    runner
                        .run(size, 7, &steps)
                        .unwrap_or_else(|e| panic!("{size:?} {steps:?}: {e:?}"));
                }
            }
        }
    }
}

fn cold_sheet_cases(runner: &mut Runner) {
    for attrs in [true, false] {
        runner.reset_renderers();
        let mut gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
        let mut sheet = Surface::new(513, 3, OTHER);
        sheet.rgba[511 * 4..513 * 4].copy_from_slice(&[INK, PAPER].concat());
        let bridge = cold_sheet_source(b"A.png", sheet);
        bridge.connect_glyph_loader(&mut gfx);
        gfx.set_asset_size(
            b"A",
            SizeU32 {
                width: 513,
                height: 3,
            },
        );
        let apply = |gfx: &mut GfxState, step| {
            gfx.consume_events(&[event(&runner.table, 1, step)]);
            check_state(gfx).unwrap_or_else(|err| panic!("{step:?}: {err:?}"));
        };
        apply(&mut gfx, Create(0));
        apply(&mut gfx, Show(0, false));
        apply(&mut gfx, Copy(0, 1, attrs, Some([511, 0, 512, 0])));
        assert_eq!(bridge.0.borrow().soft.textures().decoded_count(), 1);
        apply(&mut gfx, Show(1, false));
        apply(&mut gfx, End(0));
        bridge
            .0
            .borrow_mut()
            .soft
            .textures_mut()
            .insert_rgba(b"A", 513, 3, OTHER.repeat(513 * 3));
        apply(&mut gfx, CellTint(1, 0x4080ff));
        let id = yu_gfx::path::normalize(b"B", None, false).path;
        let Some(yu_gfx::FrozenSurface::Asset(cell)) = gfx.layer_surface(&id) else {
            panic!("expected frozen cell");
        };
        assert_eq!(cell.pixels().rgba.len(), 2 * 4);
        assert_eq!(
            cell.canvas(),
            SizeU32 {
                width: 2,
                height: 1
            }
        );
        drop(cell);
        let expected = [110, 180, 253, 255, 6, 36, 253, 255].to_vec();
        let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
        assert_eq!(capture.capture(&gfx, b"B").unwrap().unwrap().rgba, expected);
        apply(&mut gfx, Canvas(2, (3, 3)));
        apply(&mut gfx, CellDraw(1, 2, attrs, 1, 0));
        apply(&mut gfx, Render);
        let mut model = Model::new((3, 3), 0);
        model.layers[1] = Some(expected);
        model.sizes[1] = (2, 1);
        let mut output = [0, 0, 0, 255].repeat(9);
        output[..4].copy_from_slice(&[128, 128, 128, 0]);
        output[4..12].copy_from_slice(&[110, 180, 253, 255, 6, 36, 253, 255]);
        model.layers[2] = Some(output);
        runner.render(&gfx.frame(), &model, &gfx).unwrap();
        gfx.consume_events(&[
            VmEvent::FrameStart { frame: 2 },
            event(&runner.table, 2, End(1)),
            event(&runner.table, 2, End(2)),
            VmEvent::FrameEnd { frame: 2 },
        ]);
        assert!(gfx.frame().frozen_pixels.is_empty());
    }
}

fn invalid_sheet(gfx: &mut GfxState) -> SharedCapture {
    let mut source = MemSource::new(Codec::Cp932);
    source.insert(b"A.png", b"invalid png".to_vec()).unwrap();
    let store = TextureStore::new(
        Box::new(source),
        Codec::Cp932,
        vec![yu_gfx::ImageFormat::Png],
    );
    let bridge = SharedCapture(Rc::new(RefCell::new(GfxCapture::new(
        store,
        SharedMem::new(Codec::Cp932),
    ))));
    bridge.connect_glyph_loader(gfx);
    bridge
}

#[test]
fn failed_meido_does_not_replay_on_rebound_pixels() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let bridge = invalid_sheet(&mut gfx);
    let send = |gfx: &mut GfxState, steps: &[Step]| {
        for &step in steps {
            gfx.consume_events(&[event(&table, 1, step)]);
        }
    };
    send(
        &mut gfx,
        &[
            Canvas(0, (3, 3)),
            Modify(0, Paint(3, 0xff0c2436, None)),
            Copy(0, 1, false, None),
            End(0),
            Create(0),
            Show(0, false),
            CellTint(0, 0x000000),
        ],
    );
    assert!(gfx.images().is_empty() && gfx.copies().is_empty());
    assert!(gfx
        .diagnostics()
        .iter()
        .any(|d| d.code == yu_gfx::error::code::TEXTURE_MISSING));
    bridge
        .0
        .borrow_mut()
        .soft
        .textures_mut()
        .insert_rgba(b"A", 1, 1, INK.to_vec());
    send(
        &mut gfx,
        &[
            End(0),
            Create(0),
            Show(0, false),
            CellTint(0, 0x4080ff),
            Copy(0, 2, false, None),
            End(0),
            Render,
        ],
    );
    let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
    assert_eq!(
        capture.capture(&gfx, b"B").unwrap().unwrap().rgba,
        PAPER.repeat(9)
    );
    assert_eq!(
        capture.capture(&gfx, b"C").unwrap().unwrap().rgba,
        [110, 180, 253, 255]
    );
    assert!(gfx.images().is_empty() && gfx.copies().is_empty());
}

#[test]
fn cold_sheet_failure_preserves_target_until_rebind() {
    let table = screen_copy_table();
    let mut gfx = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    let bridge = invalid_sheet(&mut gfx);
    let copy = Copy(0, 1, true, Some([1, 0, 1, 0]));
    for step in [
        Create(0),
        Show(0, false),
        Canvas(1, (3, 3)),
        Modify(1, Paint(3, 0xff0c2436, None)),
        copy,
    ] {
        gfx.consume_events(&[event(&table, 1, step)]);
    }
    assert!(gfx.copies().is_empty());
    assert!(gfx
        .diagnostics()
        .iter()
        .any(|d| d.code == yu_gfx::error::code::COPY_SOURCE_GONE));
    let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
    assert_eq!(
        capture.capture(&gfx, b"B").unwrap().unwrap().rgba,
        PAPER.repeat(9)
    );
    bridge
        .0
        .borrow_mut()
        .soft
        .textures_mut()
        .insert_rgba(b"A", 2, 1, [OTHER, INK].concat());
    for step in [End(0), Create(0), Show(0, false), copy] {
        gfx.consume_events(&[event(&table, 1, step)]);
    }
    assert_eq!(capture.capture(&gfx, b"B").unwrap().unwrap().rgba, INK);
    assert!(gfx.copies().is_empty());
}

#[test]
#[ignore = "requires a GPU adapter"]
fn cold_sheet_gpu() {
    cold_sheet_cases(&mut Runner::new(true));
}

#[test]
fn cold_sheet_copy() {
    cold_sheet_cases(&mut Runner::new(false));
}

#[test]
fn cropped_glyph_chain() {
    cropped_glyph_cases(&mut Runner::new(false));
}

#[test]
fn glyph_on_unpainted_canvas() {
    for atlas in [BitmapAtlas(0xaabbcc), ColdBitmapAtlas(0xaabbcc)] {
        for second in [false, true] {
            for paint in [true, false] {
                let mut steps = vec![Canvas(0, (3, 3))];
                if paint {
                    steps.push(Modify(0, Paint(3, 0xff000000, None)));
                }
                steps.extend([
                    atlas,
                    BitmapTint(0x808080),
                    BitmapDraw(0, 1, 1, second),
                    Render,
                ]);
                let result = Runner::new(false).run((3, 3), 0, &steps);
                assert!(result.is_ok(), "{steps:?}: {result:?}");
            }
        }
    }
}

#[test]
fn page_clear_text_copy_cycle() {
    let steps = [
        Canvas(0, (3, 3)),
        Modify(0, Paint(3, 0xff0c2436, None)),
        Text(0, b'A', 0, 0),
        PageClear(0),
        Text(0, b'B', 1, 1),
        Copy(0, 1, false, None),
        PageClear(0),
        Render,
        End(0),
        Render,
        End(1),
        Render,
    ];
    Runner::new(false)
        .run((3, 3), 0, &steps)
        .unwrap_or_else(|err| panic!("{steps:?}: {err:?}"));
}

#[test]
fn stateful_sequences() {
    campaign::run("fixed");
}

#[test]
#[ignore = "replay one saved matrix seed; optional GPU"]
fn replay_seed() {
    let seed = std::env::var("YU_MATRIX_SEED")
        .unwrap_or_else(|_| "42".into())
        .parse()
        .expect("numeric seed");
    let gpu = std::env::var("YU_MATRIX_GPU").as_deref() == Ok("1");
    run_seed(&mut Runner::new(gpu), seed);
}

#[test]
fn reversible_operations_restore_the_original() {
    let table = screen_copy_table();
    for (w, h) in SIZES {
        for seed in 0..64 {
            let mut store = empty_store();
            let original = fixture(w, h, seed, 0);
            let rotated = original
                .chunks_exact(4)
                .rev()
                .flatten()
                .copied()
                .collect::<Vec<_>>();
            store.insert_rgba(NAMES[0], w as u32, h as u32, original.clone());
            let mut gfx = GfxState::new(
                table.clone(),
                GfxConfig::new(Viewport::new(w as u32, h as u32)),
            );
            gfx.set_resident_assets(store.resident_assets());
            gfx.set_asset_size(
                NAMES[0],
                SizeU32 {
                    width: w as u32,
                    height: h as u32,
                },
            );
            let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
            let mut apply = |steps: &[Step]| {
                for &step in steps {
                    gfx.consume_events(&[event(&table, 1, step)]);
                    check_state(&gfx).unwrap();
                }
                capture.capture(&gfx, NAMES[1]).unwrap().unwrap().rgba
            };
            assert_eq!(
                apply(&[Create(0), Copy(0, 1, true, None), End(0)]),
                original
            );
            for op in [H, V, Invert] {
                assert_eq!(
                    apply(&[Modify(1, op), Modify(1, op)]),
                    original,
                    "seed={seed}, op={op:?}"
                );
            }
            assert_eq!(apply(&[Modify(1, H), Modify(1, V)]), rotated);
            let recolor = Modify(1, Paint(3, 0x71325476, Some([1, 0, w as i64, 1])));
            let painted = apply(&[recolor]);
            assert_eq!(apply(&[recolor]), painted);
            let alpha = apply(&[Modify(1, Paint(2, 160, Some([0, 0, w as i64, h as i64])))]);
            for (a, b) in alpha.chunks_exact(4).zip(painted.chunks_exact(4)) {
                assert_eq!(&a[..3], &b[..3]);
                assert_eq!(a[3], 160);
            }
        }
    }
}

#[test]
fn shrink_preserves_legal_inputs() {
    let minimal = minimize(
        vec![
            Create(0),
            Copy(0, 1, false, None),
            Show(1, false),
            Modify(1, H),
            Render,
        ],
        |trial| trial.iter().any(|s| matches!(s, Modify(1, H))),
    );
    assert!(matches!(
        minimal.as_slice(),
        [Create(0), Copy(0, 1, ..), Modify(1, H)]
    ));
}
