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
        if !self.tree.nodes.contains_key(target) {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!("CGACT[TEXT] target layer `{}` does not exist", target.display()),
                ),
            );
            return;
        }
        if self.tree.nodes.get(target).is_some_and(|n| n.layer.is_group()) {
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

        let mut style = self.text.style.clone();
        let mut x = x.map_or(0, |v| v.round() as i64);
        let mut y = y.map_or(0, |v| v.round() as i64);
        if self.text.vertical_text {
            style.vertical = true;
            if let Some(nudge) = vertical_nudge(&bytes) {
                x += style.size_x * nudge.dx / 100;
                y += style.size_y * nudge.dy / 100;
            }
        }

        let draw = TextDraw {
            target: target.clone(),
            bytes,
            x,
            y,
            style,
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

struct VerticalNudge {
    pub dx: i64,
    pub dy: i64,
}

fn vertical_nudge(bytes: &[u8]) -> Option<VerticalNudge> {
    let (dx, dy) = match bytes {
        // cp932 「 」 『 』 【 】: es.TX.XYCHOSEI.CHK nudges these toward where its rotated glyphs
        // belong; the font's vertical forms are already placed, so the nudge is undone.
        [0x81, 0x75] => (-5, 5),
        [0x81, 0x76] => (5, -10),
        [0x81, 0x77] => (-5, 15),
        [0x81, 0x78] => (5, -15),
        [0x81, 0x79] => (0, -10),
        [0x81, 0x7a] => (0, -10),
        // cp932 、 。 ， ．: the same nudge moves the horizontal marks to the top-right corner.
        [0x81, 0x41] | [0x81, 0x42] | [0x81, 0x43] | [0x81, 0x44] => (-60, 50),
        _ => return None,
    };
    Some(VerticalNudge { dx, dy })
}
