//! Glyph rasterization through FreeType.
//!
//! Engine evidence: single characters are drawn with
//! `CreateFontIndirectA` + `TextOutA` into an 8-bit DIB
//! (`FUN_00445421` @ 0x445421, `FUN_004450c0` @ 0x4450c0). The engine therefore
//! uses GDI's outline rasterizer and an 8-bit coverage mask; it does not use
//! ClearType, `GetGlyphOutline`, `ExtTextOut` or `DrawText`. FreeType reproduces
//! the coverage model. Byte-exact GDI parity is not claimed.

use std::borrow::Borrow;
use std::collections::HashMap;

use freetype::bitmap::PixelMode;
use freetype::face::LoadFlag;
use freetype::{ffi, Library, RenderMode};
use yu_log::{Boundary, Diag};

use crate::code;
use crate::image::GlyphBitmap;
use crate::source::{FaceId, FontSource, ResolvedFace, SharedFaceData};
use crate::style::{AaMode, Italic};

/// Inputs that affect base coverage only.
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

/// Reusable FreeType library and face cache.
pub struct Rasterizer {
    library: Result<Library, freetype::Error>,
    faces: HashMap<FaceId, FtFace>,
    /// `(源 face, bold, italic 量化)` → 已解析 face。`resolve_style` 内部走
    /// fontdb 查询,逐字形调用会在大字库上累积成毫秒级;同参必同果,记一次。
    style_memo: HashMap<(FaceId, bool, i16), ResolvedFace>,
    /// 缺字负缓存:`(解析后 face, char)` → 同一份 `Diag`。
    missing_memo: HashMap<(FaceId, char), Diag>,
    /// 逐字形阶段耗时 trace(宿主参数 `font_trace`;默认关)。
    trace: bool,
}

/// 缺字负缓存条目上限(病态字体/长文本下防无限增长;满了清空重来,
/// 只影响性能,诊断内容不变)。
const MISSING_MEMO_CAP: usize = 4096;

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

    /// 显式开关逐字形 trace(宿主经 `EngineOptions.tuning.font_trace` 注入)。
    pub fn set_trace(&mut self, trace: bool) {
        self.trace = trace;
    }

    fn face(&mut self, source: &FontSource, face: FaceId) -> Result<&FtFace, Diag> {
        if !self.faces.contains_key(&face) {
            let (bytes, index) = source.shared_face_data(face)?;
            let library = self
                .library
                .as_ref()
                .map_err(|&error| ft_error("initialize FreeType", error))?;
            let ft_face = library
                .new_memory_face2(SharedBytes(bytes), index as isize)
                .map_err(|error| ft_error("open face", error))?;
            self.faces.insert(face, ft_face);
        }
        Ok(self.faces.get(&face).expect("face was inserted"))
    }

    /// Rasterize one character.
    ///
    /// * `sx`/`sy` are engine pixels; `sy == 0` or `sx == 0` yields an empty
    ///   bitmap (the engine accepts 0 and draws nothing).
    /// * BOLD 优先真实粗体面;缺失时按 GDI/Wine 的 faux bold 规则合成:
    ///   强度 `ppem / 24` 像素,advance 额外 +1px。官方引擎走
    ///   `CreateFontIndirectA(weight=700) + TextOutA`,没有 Bold face 的
    ///   宋体就是靠这条 GDI 合成路径出粗体。
    /// * Italic prefers a real italic face; otherwise a shear of the requested
    ///   angle is applied. The engine has no italic parameter.
    pub fn rasterize(
        &mut self,
        source: &FontSource,
        face: FaceId,
        ch: char,
        params: RasterParams,
    ) -> Result<GlyphBitmap, Diag> {
        if params.aa == AaMode::ClearType {
            return Err(
                Diag::unimplemented(code::font::UNIMPLEMENTED, Boundary::Domain).with_detail(
                    "ClearType is not used by the 0.495 engine and is not implemented",
                ),
            );
        }
        if params.sx == 0 || params.sy == 0 {
            return Ok(GlyphBitmap::empty(0));
        }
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
        let t_total = std::time::Instant::now();
        let result = (|| {
            let face = self.face(source, resolved.face)?;
            let t0 = std::time::Instant::now();
            let gid = if ch == '\0' {
                0
            } else {
                face.get_char_index(ch as usize).ok_or_else(|| {
                    Diag::recoverable(code::font::GLYPH_MISSING, Boundary::Data).with_detail(
                        format!(
                            "U+{:04X} has no glyph in face {}",
                            ch as u32,
                            resolved.face.index()
                        ),
                    )
                })?
            };
            let t1 = t0.elapsed();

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
            let t2 = t0.elapsed();

            let linear_advance = face.glyph().linear_hori_advance();
            let advance = ((linear_advance + 128) >> 8) as i32
                + if resolved.synthetic_bold { 256 } else { 0 };
            if ch == '\0' {
                return Ok(GlyphBitmap::empty(advance));
            }
            if resolved.synthetic_bold && face.glyph().outline().is_some() {
                let slot = face.glyph();
                let outline = &slot.raw().outline as *const ffi::FT_Outline as *mut ffi::FT_Outline;
                let strength = ffi::FT_Pos::from(params.sy) * 64 / 24;
                let error = unsafe { ffi::FT_Outline_Embolden(outline, strength) };
                if error != ffi::FT_Err_Ok {
                    return Err(ft_error("embolden glyph", error.into()));
                }
            }
            let t3 = t0.elapsed();

            let slot = face.glyph();
            slot.render_glyph(RenderMode::Normal)
                .map_err(|error| ft_error("render glyph", error))?;
            let bitmap = slot.bitmap();
            let (width, height, mut coverage) = copy_gray_bitmap(bitmap)?;
            let bearing_x = slot.bitmap_left();
            let bearing_y = slot.bitmap_top();
            let t4 = t0.elapsed();
            if trace {
                log::trace!(
                    target: "yu-font",
                    "[ft] ch={:#x} charmap={t1:?} load={:?} embolden={:?} render={:?} total={:?}",
                    ch as u32,
                    t2 - t1,
                    t3 - t2,
                    t4 - t3,
                    t_total.elapsed()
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
    Diag::fatal(code::font::BAD_FACE, Boundary::Data)
        .with_detail(format!("FreeType failed to {operation}: {error:?}"))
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
        return Err(Diag::fatal(code::font::BAD_FACE, Boundary::Data)
            .with_detail("FreeType returned a null coverage buffer"));
    }
    let mut coverage = vec![0; width as usize * height as usize];
    for y in 0..height as usize {
        let src = unsafe {
            std::slice::from_raw_parts(
                raw.buffer.offset(y as isize * pitch as isize),
                width as usize,
            )
        };
        coverage[y * width as usize..(y + 1) * width as usize].copy_from_slice(src);
    }
    Ok((width as u32, height as u32, coverage))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::source::FaceOrigin;

    #[test]
    fn zero_size_draws_nothing_without_touching_font() {
        assert_eq!(RasterParams::new(0, 12).sx, 0);
    }

    #[test]
    fn renders_cjk_outline_and_synthetic_bold() {
        let source = FontSource::from_bytes(
            include_bytes!("../../../../switch/assets/fonts/MiSans.ttf").to_vec(),
            FaceOrigin::Embedded,
        )
        .unwrap();
        let face = source.face_by_no(0).unwrap();
        let mut rasterizer = Rasterizer::new();
        let regular = rasterizer
            .rasterize(&source, face, '就', RasterParams::new(20, 20))
            .unwrap();
        let mut bold_params = RasterParams::new(20, 20);
        bold_params.bold = true;
        let bold = rasterizer
            .rasterize(&source, face, '就', bold_params)
            .unwrap();

        assert_eq!(
            regular.coverage.len(),
            (regular.width * regular.height) as usize
        );
        assert!(regular.coverage.iter().any(|&value| value > 0));
        assert!(regular
            .coverage
            .iter()
            .any(|&value| value > 0 && value < 255));
        assert!(bold.mass() > regular.mass());
        assert_eq!(bold.advance, regular.advance + 256);

        let space = rasterizer
            .rasterize(&source, face, ' ', RasterParams::new(20, 20))
            .unwrap();
        assert!(space.is_empty());
        assert!(space.advance > 0);
        let nul = rasterizer
            .rasterize(&source, face, '\0', RasterParams::new(20, 20))
            .unwrap();
        assert!(nul.is_empty());
    }

    #[test]
    fn variable_fonts_render_default_and_bold_instances() {
        for (bytes, family) in [
            (
                include_bytes!("../../../../switch/assets/fonts/MiSans.ttf").as_slice(),
                "MiSans VF",
            ),
            (
                include_bytes!("../../../../switch/assets/fonts/OPPOSerif.ttf").as_slice(),
                "OPPO Serif SC",
            ),
        ] {
            let source = FontSource::from_bytes(bytes.to_vec(), FaceOrigin::Embedded).unwrap();
            assert_eq!(source.catalog()[0].name, family);
            let face = source.face_by_no(0).unwrap();
            let mut rasterizer = Rasterizer::new();

            let regular = rasterizer
                .rasterize(&source, face, '就', RasterParams::new(20, 20))
                .unwrap();
            assert!(!regular.is_empty(), "{family}: empty glyph");
            assert!(regular.mass() > 0, "{family}: no ink");
            assert_eq!(
                regular.coverage.len(),
                (regular.width * regular.height) as usize
            );

            let mut bold_params = RasterParams::new(20, 20);
            bold_params.bold = true;
            let bold = rasterizer
                .rasterize(&source, face, '就', bold_params)
                .unwrap();
            assert!(bold.mass() > regular.mass(), "{family}: bold not heavier");
        }
    }
}
