use super::*;

impl TextState {
    pub fn set_output_mode(&mut self, v: i64) {
        self.output_mode = v as u8;
    }

    pub fn set_button(slot: &mut i64, v: i64) {
        *slot = if v == 0 { 0x3ff } else { v };
    }

    #[must_use]
    pub fn font_param(&self, name: &str) -> Option<i64> {
        Some(match name {
            "SX" => i64::from(self.font.sx),
            "SY" => i64::from(self.font.sy),
            "COLOR" => i64::from(self.font.color),
            "COLOR2" => i64::from(self.font.color2),
            "ANTIALIASING" => i64::from(self.font.antialias),
            "GRADATION" => i64::from(self.font.gradation),
            "BOLD" => i64::from(self.font.bold),
            "DRAWMODE" => i64::from(self.font.draw_mode),
            "BNO" => i64::from(self.font.bno),
            _ => return None,
        })
    }

    pub fn apply_font_param(&mut self, name: &str, value: i64) {
        match name {
            "SX" => self.font.sx = value.clamp(0, 0x100) as i32,
            "SY" => self.font.sy = value.clamp(0, 0x100) as i32,
            "COLOR" => self.font.color = (value as u32) & 0x00ff_ffff,
            "COLOR2" => self.font.color2 = (value as u32) & 0x00ff_ffff,
            "ANTIALIASING" => self.font.antialias = value as u8,
            "GRADATION" => self.font.gradation = value.clamp(0, 8) as u8,
            "BOLD" => self.font.bold = value as u8,
            "DRAWMODE" => self.font.draw_mode = value.clamp(0, 1) as u8,
            "BNO" => self.font.bno = value as u8,
            _ => {}
        }
    }
}
