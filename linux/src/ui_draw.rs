use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::rc::Rc;

use freetype::Face;
use freetype::Library;
use freetype::RenderMode;
use freetype::face::LoadFlag;

#[derive(Clone)]
struct CachedGlyph {
    width: u32,
    height: u32,
    left: i32,
    top: i32,
    advance: i32,
    coverage: Vec<u8>,
}

pub struct Canvas<'a> {
    pub buf: &'a mut [u8],
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy)]
pub struct TextStyle {
    pub px: u16,
    pub color: [u8; 3],
    pub clip_right: i32,
}

pub struct FontBook {
    primary: Face<Rc<Vec<u8>>>,
    fallback: Face<Rc<Vec<u8>>>,
    cache: HashMap<(char, u16), CachedGlyph>,
    _library: Library,
}

fn rasterize_glyph(primary: &Face<Rc<Vec<u8>>>, fallback: &Face<Rc<Vec<u8>>>, ch: char, px: u16) -> CachedGlyph {
    let empty = || CachedGlyph {
        width: 0,
        height: 0,
        left: 0,
        top: 0,
        advance: i32::from(px) / 2,
        coverage: Vec::new(),
    };
    let use_fallback = primary.get_char_index(ch as usize).is_none();
    let face = if use_fallback { fallback } else { primary };
    if face.set_pixel_sizes(u32::from(px), u32::from(px)).is_err() {
        return empty();
    }
    let Some(gid) = face.get_char_index(ch as usize) else {
        return empty();
    };
    if face.load_glyph(gid, LoadFlag::NO_BITMAP).is_err() {
        return empty();
    }
    let slot = face.glyph();
    let advance = ((slot.advance().x + 32) >> 6) as i32;
    if slot.render_glyph(RenderMode::Normal).is_err() {
        return CachedGlyph { advance, ..empty() };
    }
    let bitmap = slot.bitmap();
    let width = bitmap.width().max(0) as u32;
    let height = bitmap.rows().max(0) as u32;
    let pitch = bitmap.pitch().unsigned_abs() as usize;
    let mut coverage = vec![0u8; (width * height) as usize];
    let raw = bitmap.buffer();
    for row in 0..height as usize {
        let start = row * pitch;
        if let Some(src) = raw.get(start..start.saturating_add(width as usize)) {
            let dst_start = row * width as usize;
            if let Some(dst) = coverage.get_mut(dst_start..dst_start + src.len()) {
                dst.copy_from_slice(src);
            }
        }
    }
    CachedGlyph {
        width,
        height,
        left: slot.bitmap_left(),
        top: slot.bitmap_top(),
        advance,
        coverage,
    }
}

impl FontBook {
    pub fn new(primary_bytes: Vec<u8>, fallback_bytes: Vec<u8>) -> Result<Self, String> {
        let library = Library::init().map_err(|e| format!("freetype init failed: {e}"))?;
        let primary = library
            .new_memory_face(primary_bytes, 0)
            .map_err(|e| format!("primary dialog font failed: {e}"))?;
        let fallback = library
            .new_memory_face(fallback_bytes, 0)
            .map_err(|e| format!("fallback dialog font failed: {e}"))?;
        Ok(Self {
            primary,
            fallback,
            cache: HashMap::new(),
            _library: library,
        })
    }

    fn glyph(&mut self, ch: char, px: u16) -> &CachedGlyph {
        match self.cache.entry((ch, px)) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let g = rasterize_glyph(&self.primary, &self.fallback, ch, px);
                entry.insert(g)
            }
        }
    }

    pub fn glyph_nonzero_coverage(&mut self, ch: char, px: u16) -> usize {
        self.glyph(ch, px).coverage.iter().filter(|&&v| v > 0).count()
    }

    pub fn measure_line(&mut self, text: &str, px: u16) -> i32 {
        let mut w = 0i32;
        for ch in text.chars() {
            w = w.saturating_add(self.glyph(ch, px).advance);
        }
        w.max(0)
    }

    pub fn draw_text(
        &mut self,
        canvas: &mut Canvas<'_>,
        mut x: i32,
        baseline_y: i32,
        text: &str,
        style: TextStyle,
    ) -> i32 {
        for ch in text.chars() {
            if ch == '\r' || ch == '\n' {
                continue;
            }
            let g = self.glyph(ch, style.px).clone();
            let gx = x.saturating_add(g.left);
            let gy = baseline_y.saturating_sub(g.top);
            if gx >= style.clip_right {
                break;
            }
            blend_alpha(
                canvas,
                &g.coverage,
                (g.width, g.height),
                (gx, gy),
                style.color,
                style.clip_right,
            );
            x = x.saturating_add(g.advance);
        }
        x.max(0)
    }
}

pub fn approx_advance(ch: char, px: u16) -> u32 {
    let p = u32::from(px);
    if ch == ' ' {
        return p.saturating_mul(28) / 100;
    }
    let code = ch as u32;
    if code < 0x2e80 { p.saturating_mul(56) / 100 } else { p }
}

fn blend_alpha(
    canvas: &mut Canvas<'_>,
    coverage: &[u8],
    size: (u32, u32),
    origin: (i32, i32),
    color: [u8; 3],
    clip_right: i32,
) {
    let (gw, gh) = size;
    let (ox, oy) = origin;
    for y in 0..gh as i32 {
        let py = oy + y;
        if py < 0 || py >= canvas.h as i32 {
            continue;
        }
        for x in 0..gw as i32 {
            let px = ox + x;
            if px < 0 || px >= clip_right || px >= canvas.w as i32 {
                continue;
            }
            let ci = (y as u32 * gw + x as u32) as usize;
            let Some(&alpha) = coverage.get(ci) else {
                continue;
            };
            if alpha == 0 {
                continue;
            }
            let idx = (py as u32 * canvas.w + px as u32) as usize * 4;
            let Some(pixel) = canvas.buf.get_mut(idx..idx + 4) else {
                continue;
            };
            let a = u32::from(alpha);
            for c in 0..3 {
                let bg = u32::from(pixel[c]);
                let fg = u32::from(color[c]);
                pixel[c] = ((fg * a + bg * (255 - a) + 127) / 255) as u8;
            }
            pixel[3] = 255;
        }
    }
}

pub fn fill_rect(canvas: &mut Canvas<'_>, x: i32, y: i32, w: i32, h: i32, color: [u8; 3]) {
    for py in y.max(0)..(y.saturating_add(h)).min(canvas.h as i32) {
        for px in x.max(0)..(x.saturating_add(w)).min(canvas.w as i32) {
            let idx = (py as u32 * canvas.w + px as u32) as usize * 4;
            if let Some(pixel) = canvas.buf.get_mut(idx..idx + 4) {
                pixel[0] = color[0];
                pixel[1] = color[1];
                pixel[2] = color[2];
                pixel[3] = 255;
            }
        }
    }
}

pub fn stroke_rect(canvas: &mut Canvas<'_>, x: i32, y: i32, w: i32, h: i32, color: [u8; 3]) {
    if w <= 0 || h <= 0 {
        return;
    }
    fill_rect(canvas, x, y, w, 1, color);
    fill_rect(canvas, x, y + h - 1, w, 1, color);
    fill_rect(canvas, x, y, 1, h, color);
    fill_rect(canvas, x + w - 1, y, 1, h, color);
}
