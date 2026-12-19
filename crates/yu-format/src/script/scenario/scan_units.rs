use crate::Codec;
use crate::script::scenario::LineState;
use crate::script::scenario::UnitKind;
use crate::script::scenario::UnitSpan;
use crate::script::scenario::is_dialogue_macro;
use crate::script::scenario::macro_call;
use crate::script::scenario::skip_ascii_space;
use crate::script::scenario::step;
use crate::script::scenario::uppercase_name;
pub fn scan_units(codec: Codec, line: &[u8], state: &mut LineState) -> Vec<UnitSpan> {
    let mut units = Vec::new();
    let mut i = 0usize;
    let mut command_end: Option<usize> = None;
    let mut saw_command = false;

    let mut content_start: Option<usize> = None;

    let mut comment_at: Option<usize> = None;
    while i < line.len() {
        if state.in_block_comment {
            if line[i] == b'*' && line.get(i + 1) == Some(&b'/') {
                state.in_block_comment = false;
                i += 2;
            } else {
                i += step(codec, line, i);
            }
            continue;
        }
        if line[i] == b'/' && line.get(i + 1) == Some(&b'*') {
            if content_start.is_some() && comment_at.is_none() {
                comment_at = Some(i);
            }
            state.in_block_comment = true;
            i += 2;
            continue;
        }
        if line[i] == b'/' && line.get(i + 1) == Some(&b'/') {
            if content_start.is_some() && comment_at.is_none() {
                comment_at = Some(i);
            }
            break;
        }
        if content_start.is_none() && !line[i].is_ascii_whitespace() {
            content_start = Some(i);
        }
        if line[i] == b'\\' {
            if let Some(call) = macro_call(codec, line, i) {
                saw_command = true;
                command_end = Some(call.end);
                if is_dialogue_macro(&call.name) {
                    if let Some((start, end, quote)) = call.first_quote {
                        units.push(UnitSpan {
                            seq: units.len() as u32,
                            kind: UnitKind::Macro,
                            name: uppercase_name(&call.name),
                            text_start: start,
                            text_end: end,
                            quote: Some(quote),
                        });
                    }
                }
                i = call.end.max(i + 1);
                continue;
            }
        }
        i += step(codec, line, i);
    }

    if !units.is_empty() {
        return units;
    }
    let Some(first) = content_start else {
        return units;
    };
    if line[first] == b'#' {
        return units;
    }

    let text_start = if saw_command {
        let mut at = command_end.unwrap_or(first);

        loop {
            let next = skip_ascii_space(line, at);
            if line.get(next) == Some(&b'\\') {
                if let Some(call) = macro_call(codec, line, next) {
                    at = call.end;
                    continue;
                }
            }
            at = next;
            break;
        }
        skip_ascii_space(line, at)
    } else {
        first
    };
    if text_start >= line.len() {
        return units;
    }

    let mut end = comment_at.unwrap_or(line.len());
    if end <= text_start {
        return units;
    }
    while end > text_start && line[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    if end > text_start {
        units.push(UnitSpan {
            seq: 0,
            kind: UnitKind::Text,
            name: Vec::new(),
            text_start,
            text_end: end,
            quote: None,
        });
    }
    units
}
