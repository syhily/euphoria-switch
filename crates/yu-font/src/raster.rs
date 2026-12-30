use std::borrow::Borrow;
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use freetype::Library;
use freetype::RenderMode;
use freetype::bitmap::PixelMode;
use freetype::face::LoadFlag;
use freetype::ffi;
use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::face::FaceId;
use crate::face::ResolvedFace;
use crate::image::GlyphBitmap;
use crate::source::FontSource;
use crate::source::SharedFaceData;
use crate::style::AaMode;
use crate::style::Italic;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RasterParams {
    pub sx: u16,
    pub sy: u16,
    pub bold: bool,
    pub italic: Italic,
    pub aa: AaMode,
}

impl RasterParams {
    #[must_use]
    pub fn new(sx: u16, sy: u16) -> Self {
        Self {
            sx,
            sy,
            bold: false,
            italic: Italic::None,
            aa: AaMode::Grayscale,
        }
    }
}

#[derive(Clone)]
struct SharedBytes(SharedFaceData);

impl Borrow<[u8]> for SharedBytes {
    fn borrow(&self) -> &[u8] {
        self.0.as_ref().as_ref()
    }
}

type FtFace = freetype::Face<SharedBytes>;

pub struct Rasterizer {
    library: Result<Library, freetype::Error>,
    faces: HashMap<FaceId, FtFace>,
    style_memo: HashMap<(FaceId, bool, i16), ResolvedFace>,
    missing_memo: HashMap<(FaceId, char), Diag>,
    trace: bool,
}

const MISSING_MEMO_CAP: usize = 4096;
static RASTERIZATIONS: AtomicU64 = AtomicU64::new(0);

#[must_use]
pub fn rasterizations() -> u64 {
    RASTERIZATIONS.load(Ordering::Relaxed)
}

impl Default for Rasterizer {
    fn default() -> Self {
        Self::new()
    }
}

impl Rasterizer {
    #[must_use]
    pub fn new() -> Self {
        Self {
            library: Library::init(),
            faces: HashMap::new(),
            style_memo: HashMap::new(),
            missing_memo: HashMap::new(),
            trace: false,
        }
    }

    pub fn set_trace(&mut self, trace: bool) {
        self.trace = trace;
    }

    fn face(&mut self, source: &FontSource, face: FaceId) -> Result<&FtFace, Diag> {
        match self.faces.entry(face) {
            std::collections::hash_map::Entry::Occupied(entry) => Ok(entry.into_mut()),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let (bytes, index) = source.shared_face_data(face)?;
                let library = self
                    .library
                    .as_ref()
                    .map_err(|&error| ft_error("initialize FreeType", error))?;
                let ft_face = library
                    .new_memory_face2(SharedBytes(bytes), index as isize)
                    .map_err(|error| ft_error("open face", error))?;
                Ok(entry.insert(ft_face))
            }
        }
    }

    pub fn rasterize(
        &mut self,
        source: &FontSource,
        face: FaceId,
        ch: char,
        params: RasterParams,
    ) -> Result<GlyphBitmap, Diag> {
        if params.aa == AaMode::ClearType {
            return Err(Diag::unimplemented(code::font::UNIMPLEMENTED, Boundary::Domain)
                .with_detail("ClearType is not used by the 474 engine and is not implemented"));
        }
        if params.sx == 0 || params.sy == 0 {
            return Ok(GlyphBitmap::empty(0));
        }
        RASTERIZATIONS.fetch_add(1, Ordering::Relaxed);
        let style_key = (face, params.bold, params.italic.quantized());
        let resolved = match self.style_memo.get(&style_key) {
            Some(hit) => *hit,
            None => {
                let resolved = source.resolve_style(face, params.bold, params.italic)?;
                self.style_memo.insert(style_key, resolved);
                resolved
            }
        };
        if let Some(diag) = self.missing_memo.get(&(resolved.face, ch)) {
            return Err(diag.clone());
        }

        let trace = self.trace;
        let t_total = trace.then(std::time::Instant::now);
        let result = (|| {
            let face = self.face(source, resolved.face)?;
            let t0 = trace.then(std::time::Instant::now);
            let gid = if ch == '\0' {
                0
            } else {
                face.get_char_index(ch as usize).ok_or_else(|| {
                    Diag::recoverable(code::font::GLYPH_MISSING, Boundary::Data).with_detail(format!(
                        "U+{:04X} has no glyph in face {}",
                        ch as u32,
                        resolved.face.index()
                    ))
                })?
            };
            let t1 = t0.map_or(std::time::Duration::ZERO, |s| s.elapsed());

            face.set_pixel_sizes(u32::from(params.sx), u32::from(params.sy))
                .map_err(|error| ft_error("set pixel sizes", error))?;
            let shear = if resolved.synthetic_italic {
                params.italic.shear_tan()
            } else {
                0.0
            };
            let mut matrix = ffi::FT_Matrix {
                xx: 0x1_0000,
                xy: (shear * 65_536.0).round() as ffi::FT_Fixed,
                yx: 0,
                yy: 0x1_0000,
            };
            let mut delta = ffi::FT_Vector { x: 0, y: 0 };
            face.set_transform(&mut matrix, &mut delta);
            face.load_glyph(gid, LoadFlag::NO_BITMAP)
                .map_err(|error| ft_error("load glyph", error))?;
            let t2 = t0.map_or(std::time::Duration::ZERO, |s| s.elapsed());

            let linear_advance = face.glyph().linear_hori_advance();
            let advance: i32 = ((linear_advance + 128) >> 8) as _;
            let advance = advance + if resolved.synthetic_bold { 256 } else { 0 };
            if ch == '\0' {
                return Ok(GlyphBitmap::empty(advance));
            }
            if resolved.synthetic_bold && face.glyph().outline().is_some() {
                let slot = face.glyph();
                let outline = (&raw const slot.raw().outline).cast_mut();
                let strength = ffi::FT_Pos::from(params.sy) * 64 / 24;
                // SAFETY: FreeType permits in-place outline emboldening on a freshly loaded outline glyph slot before
                // rendering.
                let error = unsafe { ffi::FT_Outline_Embolden(outline, strength) };
                if error != ffi::FT_Err_Ok {
                    return Err(ft_error("embolden glyph", error.into()));
                }
            }
            let t3 = t0.map_or(std::time::Duration::ZERO, |s| s.elapsed());

            let slot = face.glyph();
            slot.render_glyph(RenderMode::Normal)
                .map_err(|error| ft_error("render glyph", error))?;
            let bitmap = slot.bitmap();
            let (width, height, mut coverage) = copy_gray_bitmap(bitmap)?;
            let bearing_x = slot.bitmap_left();
            let bearing_y = slot.bitmap_top();
            let t4 = t0.map_or(std::time::Duration::ZERO, |s| s.elapsed());
            if trace {
                log::trace!(
                    target: "yu-font",
                    "[ft] ch={:#x} charmap={t1:?} load={:?} embolden={:?} render={:?} total={:?}",
                    ch as u32,
                    t2.saturating_sub(t1),
                    t3.saturating_sub(t2),
                    t4.saturating_sub(t3),
                    t_total.map_or(std::time::Duration::ZERO, |s| s.elapsed())
                );
            }
            if params.aa == AaMode::None {
                for value in &mut coverage {
                    if *value < 64 {
                        *value = 0;
                    }
                }
            }
            Ok(GlyphBitmap {
                width,
                height,
                bearing_x,
                bearing_y,
                advance,
                coverage,
            })
        })();
        match result {
            Ok(bitmap) => Ok(bitmap),
            Err(diag) => {
                if diag.code == code::font::GLYPH_MISSING {
                    if self.missing_memo.len() >= MISSING_MEMO_CAP {
                        self.missing_memo.clear();
                    }
                    self.missing_memo.insert((resolved.face, ch), diag.clone());
                }
                Err(diag)
            }
        }
    }
}

fn ft_error(operation: &str, error: freetype::Error) -> Diag {
    Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail(format!("FreeType failed to {operation}: {error:?}"))
}

fn copy_gray_bitmap(bitmap: freetype::Bitmap) -> Result<(u32, u32, Vec<u8>), Diag> {
    if bitmap.pixel_mode().ok() != Some(PixelMode::Gray) {
        return Err(Diag::fatal(code::font::BAD_FACE, Boundary::Data)
            .with_detail("FreeType returned a non-grayscale coverage mask"));
    }
    let width = bitmap.width();
    let height = bitmap.rows();
    let pitch = bitmap.pitch();
    if width < 0 || height < 0 || pitch.unsigned_abs() < width as u32 {
        return Err(Diag::fatal(code::font::BAD_FACE, Boundary::Data)
            .with_detail("FreeType returned invalid bitmap dimensions"));
    }
    if width == 0 || height == 0 {
        return Ok((0, 0, Vec::new()));
    }
    let raw = bitmap.raw();
    if raw.buffer.is_null() {
        return Err(
            Diag::fatal(code::font::BAD_FACE, Boundary::Data).with_detail("FreeType returned a null coverage buffer")
        );
    }
    let mut coverage = vec![0; width as usize * height as usize];
    for y in 0..height as usize {
        // SAFETY: FreeType renders width x height pixels into rows spaced by abs(pitch) bytes.
        let src = unsafe { std::slice::from_raw_parts(raw.buffer.offset(y as isize * pitch as isize), width as usize) };
        coverage[y * width as usize..(y + 1) * width as usize].copy_from_slice(src);
    }
    Ok((width as u32, height as u32, coverage))
}
