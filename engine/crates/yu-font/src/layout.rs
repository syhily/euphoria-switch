use crate::source::FontSource;
use crate::style::{Kerning, TextStyle};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlacedGlyph {
    pub ch: char,
   
    pub x: f32,
   
    pub y: f32,
}

pub trait TextLayout {
   
    fn layout(&mut self, source: &FontSource, style: &TextStyle, text: &str) -> Vec<PlacedGlyph>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HorizontalLayout {
    pub kerning: Kerning,
}

impl HorizontalLayout {
    #[must_use]
    pub fn new(kerning: Kerning) -> Self {
        Self { kerning }
    }
}

impl TextLayout for HorizontalLayout {
    fn layout(&mut self, source: &FontSource, style: &TextStyle, text: &str) -> Vec<PlacedGlyph> {
        let mut out = Vec::with_capacity(text.chars().count());
        let mut pen = 0.0f32;
        let mut prev: Option<u16> = None;
       
       
       
        let upem = if self.kerning == Kerning::Font {
            source
                .units_per_em(style.face)
                .ok()
                .filter(|&units| units != 0)
        } else {
            None
        };
        for (i, ch) in text.chars().enumerate() {
           
           
            let gid = source.glyph_index(style.face, ch).ok().flatten();
            if i > 0 && self.kerning == Kerning::Font {
                if let (Some(left), Some(right), Some(upem)) = (prev, gid, upem) {
                    if let Ok(k) = source.kerning_units(style.face, left, right) {
                        pen += f32::from(k) * f32::from(style.sy) / f32::from(upem);
                    }
                }
            }
            out.push(PlacedGlyph { ch, x: pen, y: 0.0 });
            if let Some(gid) = gid {
                if let Ok(adv) = source.advance_px(style.face, gid, style.sx, style.sy) {
                    pen += adv;
                }
            }
            prev = gid;
        }
        out
    }
}
