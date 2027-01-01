use crate::dialog::DialogModel;
use crate::dialog::button_rects;
use crate::dialog_ui::BODY_PX;
use crate::dialog_ui::BUTTON_H;
use crate::dialog_ui::INPUT_BOX_H;
use crate::dialog_ui::LINE_H;
use crate::dialog_ui::MARGIN;
use crate::dialog_ui::TITLE_H;
use crate::ui_draw::Canvas;
use crate::ui_draw::FontBook;
use crate::ui_draw::TextStyle;
use crate::ui_draw::fill_rect;
use crate::ui_draw::stroke_rect;

pub fn dialog_height(model: &DialogModel) -> u32 {
    let line_count = model.body_lines().len() as u32;
    let input_h = if model.input_enabled { INPUT_BOX_H + 14 } else { 0 };
    TITLE_H + 8 + line_count * LINE_H + input_h + MARGIN + BUTTON_H + MARGIN
}

pub fn render_dialog_rgba(model: &DialogModel, fonts: &mut FontBook, w: u32, h: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (w * h * 4) as usize];
    {
        let mut canvas = Canvas { buf: &mut buf, w, h };
        for px in canvas.buf.chunks_exact_mut(4) {
            px[0] = 0x24;
            px[1] = 0x26;
            px[2] = 0x2b;
            px[3] = 0xff;
        }
        stroke_rect(&mut canvas, 0, 0, w as i32, h as i32, [0x5a, 0x5f, 0x6b]);
        fill_rect(&mut canvas, 1, 1, w as i32 - 2, TITLE_H as i32 - 1, [0x33, 0x36, 0x3e]);

        let caption = if model.caption.is_empty() {
            "Euphoria HD"
        } else {
            model.caption.as_str()
        };
        fonts.draw_text(
            &mut canvas,
            MARGIN as i32,
            (TITLE_H / 2) as i32 + 7,
            caption,
            TextStyle {
                px: 19,
                color: [0xf2, 0xf3, 0xf5],
                clip_right: w as i32 - MARGIN as i32,
            },
        );

        let mut y = TITLE_H as i32 + 10;
        for line in model.body_lines() {
            fonts.draw_text(
                &mut canvas,
                MARGIN as i32,
                y + 19,
                line,
                TextStyle {
                    px: BODY_PX,
                    color: [0xe8, 0xe8, 0xec],
                    clip_right: w as i32 - MARGIN as i32,
                },
            );
            y += LINE_H as i32;
        }

        if model.input_enabled {
            let box_x = MARGIN as i32;
            let box_w = (w - MARGIN * 2) as i32;
            let box_h = INPUT_BOX_H as i32;
            let box_y = y + 4;
            fill_rect(&mut canvas, box_x, box_y, box_w, box_h, [0xf7, 0xf7, 0xf8]);
            stroke_rect(&mut canvas, box_x, box_y, box_w, box_h, [0x6c, 0x82, 0xc8]);

            let inner_left = box_x + 8;
            let inner_right = box_x + box_w - 8;
            let max_inner_w = (inner_right - inner_left).max(10);

            let before = model.input_text.get(..model.cursor).unwrap_or("");
            let after = model.input_text.get(model.cursor..).unwrap_or("");
            let display = format!("{before}{}{after}", model.preedit);

            let mut start_byte = 0usize;
            loop {
                let suffix = display.get(start_byte..).unwrap_or("");
                let sw = fonts.measure_line(suffix, BODY_PX).max(1);
                if sw <= max_inner_w || start_byte >= display.len() {
                    break;
                }
                start_byte += display[start_byte..].chars().next().map_or(1, |c| c.len_utf8());
            }

            let baseline = box_y + (box_h / 2) + 7;
            let cursor_in_suffix = before.len().saturating_sub(start_byte);
            let preedit_end_in_suffix = cursor_in_suffix + model.preedit.len();
            let suffix = display.get(start_byte..).unwrap_or("");

            let pre_b = suffix.get(..cursor_in_suffix.min(suffix.len())).unwrap_or("");
            let pre_mid = suffix
                .get(cursor_in_suffix.min(suffix.len())..preedit_end_in_suffix.min(suffix.len()))
                .unwrap_or("");
            let tail = suffix.get(preedit_end_in_suffix.min(suffix.len())..).unwrap_or("");

            let style_dark = TextStyle {
                px: BODY_PX,
                color: [0x1a, 0x1a, 0x20],
                clip_right: inner_right,
            };
            let x1 = fonts.draw_text(&mut canvas, inner_left, baseline, pre_b, style_dark);
            let x2 = fonts.draw_text(&mut canvas, x1, baseline, pre_mid, style_dark);
            fonts.draw_text(&mut canvas, x2, baseline, tail, style_dark);

            if x2 > x1 {
                fill_rect(&mut canvas, x1, baseline + 2, x2 - x1, 2, [0x2a, 0x4c, 0xa8]);
            }
            fill_rect(&mut canvas, x1, box_y + 6, 2, box_h - 12, [0x1f, 0x36, 0x8a]);
        }

        let rects = button_rects(w, h, model.buttons.len(), MARGIN, 12, BUTTON_H);
        for (idx, (rect, button)) in rects.iter().zip(model.buttons.iter()).enumerate() {
            let (bx, by, bw, bh) = *rect;
            let selected = idx == model.selected;
            fill_rect(
                &mut canvas,
                bx as i32,
                by as i32,
                bw as i32,
                bh as i32,
                if selected {
                    [0x4c, 0x6c, 0xbc]
                } else {
                    [0x3a, 0x3d, 0x44]
                },
            );
            stroke_rect(
                &mut canvas,
                bx as i32,
                by as i32,
                bw as i32,
                bh as i32,
                if selected {
                    [0x8a, 0xa6, 0xec]
                } else {
                    [0x55, 0x59, 0x63]
                },
            );
            let tw = fonts.measure_line(&button.label, 17);
            let tx = (bx as i32 + (bw as i32 - tw) / 2).max(bx as i32 + 4);
            fonts.draw_text(
                &mut canvas,
                tx,
                by as i32 + (bh as i32 / 2) + 6,
                &button.label,
                TextStyle {
                    px: 17,
                    color: [0xff, 0xff, 0xff],
                    clip_right: (bx + bw) as i32 - 4,
                },
            );
        }
    }

    buf
}
