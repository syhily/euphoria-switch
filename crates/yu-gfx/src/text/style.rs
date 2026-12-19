use crate::text::DEFAULT_FONT_SIZE;
use crate::text::TextFontRequest;
use crate::text::TextStroke;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextStyle {
    pub name: Option<Vec<u8>>,

    pub font_no: Option<i64>,

    pub color: u32,

    pub color2: Option<u32>,

    pub size_x: i64,

    pub size_y: i64,

    pub bold: bool,

    pub antialias: bool,

    pub draw_mode: i64,

    pub gradation: i64,

    pub rotation: i64,

    pub line_spacing: Option<i64>,

    pub stroke: Option<TextStroke>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            name: None,
            font_no: None,
            color: 0x00ff_ffff,
            color2: Some(0x00ff_ffff),
            size_x: DEFAULT_FONT_SIZE,
            size_y: DEFAULT_FONT_SIZE,
            bold: false,
            antialias: true,
            draw_mode: 0,
            gradation: 1,
            rotation: 0,
            line_spacing: None,
            stroke: None,
        }
    }
}

impl TextStyle {
    pub fn clamp(&mut self) {
        self.color &= 0x00ff_ffff;
        if let Some(c) = &mut self.color2 {
            *c &= 0x00ff_ffff;
        }
        self.size_x = self.size_x.clamp(0, 0x100);
        self.size_y = self.size_y.clamp(0, 0x100);
        self.gradation = self.gradation.clamp(0, 8);
        self.rotation = self.rotation.clamp(0, 8);
        self.draw_mode = self.draw_mode.clamp(0, 1);
    }

    pub fn cell_width(&self, full: bool) -> i64 {
        let sx = if self.size_x == 0 {
            DEFAULT_FONT_SIZE
        } else {
            self.size_x
        };
        if full { sx } else { sx / 2 }
    }

    pub fn line_height(&self) -> i64 {
        if let Some(v) = self.line_spacing {
            return v;
        }
        if self.size_y == 0 { 20 } else { self.size_y }
    }

    pub fn font_request(&self) -> TextFontRequest {
        if let Some(name) = &self.name {
            TextFontRequest::Name(name.clone())
        } else if let Some(no) = self.font_no {
            TextFontRequest::No(no)
        } else {
            TextFontRequest::Default
        }
    }
}
