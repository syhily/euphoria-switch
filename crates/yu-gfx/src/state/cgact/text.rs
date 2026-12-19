use crate::error;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::state::GfxState;
use crate::text::TextDraw;

impl GfxState {
    pub(crate) fn cgact_text(
        &mut self,
        target: &LayerId,
        set: Option<EngineValue>,
        set_str: Option<Vec<u8>>,
        x: Option<f64>,
        y: Option<f64>,
        bno: Option<i64>,
    ) {
        if !self.nodes.contains_key(target) {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!("CGACT[TEXT] target layer `{}` does not exist", target.display()),
                ),
            );
            return;
        }
        if self.nodes.get(target).is_some_and(|n| n.layer.is_group()) {
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::IMAGEOP_UNSUPPORTED,
                    "CGACT[TEXT] target is a layer group: write-to-composite-texture semantics are not evidenced",
                ),
            );
            return;
        }

        let bytes = match set_str {
            Some(b) if !b.is_empty() => b,
            other => {
                let detail = if other.is_some() {
                    "CGACT[TEXT] SETSTR is an empty string: official draws nothing (the normal path when es_Text advances to a NUL or missing name)"
                } else {
                    "CGACT[TEXT] without SETSTR: official treats it as the argument table's empty-string default (draws nothing)"
                };
                self.push_diag("CGACT", error::verbose(error::code::TEXT_EMPTY, detail));
                return;
            }
        };

        let set = set.as_ref().and_then(EngineValue::as_int).unwrap_or(0);

        let codec = self.payload_codec(&bytes);
        let draw = TextDraw {
            target: target.clone(),
            bytes,
            codec,

            x: x.map(|v| v.round() as i64).unwrap_or(0),
            y: y.map(|v| v.round() as i64).unwrap_or(0),

            style: self.style.clone(),
            set,
            bno,
            image: None,
        };
        if self.paint_command_text(target, &draw) {
            return;
        }
        self.push_text_draw(target, draw);
    }
}
