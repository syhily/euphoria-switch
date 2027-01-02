use yu_model::event::ArgValue;
use yu_model::value::Value;

use crate::error;
use crate::state::GfxState;
use crate::state::TextPaint;
use crate::state::TextPaintRequest;
use crate::state::query::clamp_color;
use crate::state::query::flag_value;
use crate::state::query::int_arg;

impl GfxState {
    pub fn set_font_families(&mut self, families: Vec<Vec<u8>>) {
        self.invalidate_frame();
        self.text.font_families = families;
    }

    pub fn set_vertical_text(&mut self, active: bool) {
        self.text.vertical_text = active;
    }

    pub fn set_font_selection_meta(&mut self, default_name: Option<Vec<u8>>, engine_families: Vec<Vec<u8>>) {
        self.text.font_default_name = default_name;
        self.text.font_engine_families = engine_families;
    }

    pub fn set_text_rasterizer(&mut self, rasterize: impl FnMut(TextPaintRequest<'_>) -> Option<TextPaint> + 'static) {
        *self.text.text_rasterizer.borrow_mut() = Some(Box::new(rasterize));
    }

    pub(crate) fn apply_font(&mut self, args: &[ArgValue]) {
        let resolved = self.resolved_owned("FONT", args);
        for r in resolved {
            let Some(name) = r.name.as_deref() else {
                self.arg_slot_missing("FONT", r.slot);
                continue;
            };
            match name {
                "NAME" => match &r.value {
                    Value::Str(b) if b.is_empty() => {
                        self.text.style.name = None;
                        self.text.style.font_no = None;
                    }
                    Value::Str(b) => self.text.style.name = Some(b.clone()),
                    _ => self.arg_type("FONT", name, "string", &r.value),
                },
                "COLOR" => match int_arg(&r.value) {
                    Some(n) => self.text.style.color = clamp_color(n),
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "COLOR2" => match int_arg(&r.value) {
                    Some(n) if n < 0 => self.text.style.color2 = None,
                    Some(n) => self.text.style.color2 = Some(clamp_color(n)),
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "SX" => match int_arg(&r.value) {
                    Some(n) => self.text.style.size_x = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "SY" => match int_arg(&r.value) {
                    Some(n) => self.text.style.size_y = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "SIZE" => match int_arg(&r.value) {
                    Some(n) => {
                        self.text.style.size_x = n;
                        self.text.style.size_y = n;
                    }
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "BOLD" => self.text.style.bold = flag_value(&r.value),
                "ANTIALIASING" => self.text.style.antialias = flag_value(&r.value),
                "DRAWMODE" => match int_arg(&r.value) {
                    Some(n) => self.text.style.draw_mode = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "GRADATION" => match int_arg(&r.value) {
                    Some(n) => self.text.style.gradation = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "ROTATION" => match int_arg(&r.value) {
                    Some(n) => self.text.style.rotation = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "NO" => match int_arg(&r.value) {
                    Some(n) => {
                        self.text.style.font_no = Some(n);
                    }
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "BNO" => {
                    if let Some(n) = int_arg(&r.value) {
                        self.select_style_slot(n);
                    }
                }
                _ => self.push_diag(
                    "FONT",
                    error::unimplemented(
                        error::code::PARAM_NONVISUAL,
                        format!("FONT argument `{name}` is unclassified"),
                    ),
                ),
            }
        }

        self.text.style.clamp();

        self.text.text_layout_cache.borrow_mut().take();
    }

    pub(crate) fn select_style_slot(&mut self, slot: i64) {
        let n = slot.clamp(0, (self.text.style_slots.len() - 1) as i64) as usize;
        if n == self.text.style_slot {
            return;
        }

        self.text.style_slots[self.text.style_slot] = self.text.style.clone();
        self.text.style = self.text.style_slots[n].clone();
        self.text.style_slot = n;
        self.text.text_layout_cache.borrow_mut().take();
    }
}
