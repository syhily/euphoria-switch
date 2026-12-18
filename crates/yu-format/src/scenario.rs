mod scan_units;
pub use scan_units::scan_units;

use crate::Codec;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnitKind {
    Macro,

    Text,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitSpan {
    pub seq: u32,
    pub kind: UnitKind,

    pub name: Vec<u8>,

    pub text_start: usize,

    pub text_end: usize,

    pub quote: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineState {
    pub in_block_comment: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Replacement<'a> {
    pub seq: u32,
    pub kind: UnitKind,
    pub name: &'a [u8],
    pub bytes: &'a [u8],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RewriteError {
    MissingSpan { seq: u32 },

    LineBreak { seq: u32 },

    Syntax { seq: u32 },
}

impl std::fmt::Display for RewriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingSpan { seq } => {
                write!(f, "replacement unit {seq} has no matching span in the line")
            }
            Self::LineBreak { seq } => write!(f, "translation {seq} contains a newline"),
            Self::Syntax { seq } => {
                write!(
                    f,
                    "inline translation {seq} would introduce a comment/scene marker/command prefix"
                )
            }
        }
    }
}

fn step(codec: Codec, bytes: &[u8], at: usize) -> usize {
    if at >= bytes.len() {
        return 1;
    }
    if bytes[at] < 0x80 {
        1
    } else {
        codec.char_len_at(bytes, at).max(1)
    }
}

fn skip_ascii_space(bytes: &[u8], mut at: usize) -> usize {
    while at < bytes.len() && bytes[at].is_ascii_whitespace() {
        at += 1;
    }
    at
}

fn quoted(codec: Codec, bytes: &[u8], at: usize) -> Option<(usize, usize, usize)> {
    let quote = *bytes.get(at)?;
    if !matches!(quote, b'"' | b'`' | b'\'') {
        return None;
    }
    let mut i = at + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() && bytes[i] < 0x80 {
            i += 2;
            continue;
        }
        if bytes[i] == quote {
            return Some((at + 1, i, i + 1));
        }
        i += step(codec, bytes, i);
    }
    None
}

struct MacroCall {
    name: Vec<u8>,
    end: usize,

    first_quote: Option<(usize, usize, u8)>,
}

fn macro_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.'
}

fn macro_call(codec: Codec, bytes: &[u8], at: usize) -> Option<MacroCall> {
    if bytes.get(at) != Some(&b'\\') {
        return None;
    }
    let mut i = at + 1;
    let name_start = i;
    while i < bytes.len() && macro_name_byte(bytes[i]) {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    let name = bytes[name_start..i].to_vec();
    let after_name = i;
    i = skip_ascii_space(bytes, i);
    if bytes.get(i) != Some(&b'(') {
        return Some(MacroCall {
            name,
            end: after_name,
            first_quote: None,
        });
    }
    let open = i;
    let mut depth = 0i32;
    let mut first_quote = None;
    let arg_start = skip_ascii_space(bytes, open + 1);
    while i < bytes.len() {
        let byte = bytes[i];
        if byte == b'"' || byte == b'`' || byte == b'\'' {
            let Some((inner_start, inner_end, after)) = quoted(codec, bytes, i) else {
                return Some(MacroCall {
                    name,
                    end: bytes.len(),
                    first_quote,
                });
            };
            if first_quote.is_none() && i == arg_start {
                first_quote = Some((inner_start, inner_end, byte));
            }
            i = after;
            continue;
        }
        match byte {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(MacroCall {
                        name,
                        end: i + 1,
                        first_quote,
                    });
                }
            }
            _ => {}
        }
        i += step(codec, bytes, i);
    }
    Some(MacroCall {
        name,
        end: bytes.len(),
        first_quote,
    })
}

fn is_dialogue_macro(name: &[u8]) -> bool {
    (1..=3).contains(&name.len())
        && name.iter().all(u8::is_ascii_alphabetic)
        && name.first().is_some_and(|b| b.eq_ignore_ascii_case(&b'L'))
}

fn uppercase_name(name: &[u8]) -> Vec<u8> {
    name.iter().map(u8::to_ascii_uppercase).collect()
}

pub fn rewrite_line(
    codec: Codec,
    line: &[u8],
    state: &mut LineState,
    replacements: &[Replacement<'_>],
) -> Result<Vec<u8>, RewriteError> {
    let units = scan_units(codec, line, state);
    let mut edits: Vec<(usize, usize, Vec<u8>)> = Vec::new();
    for replacement in replacements {
        if replacement.bytes.is_empty() {
            continue;
        }
        if replacement.bytes.iter().any(|b| *b == b'\r' || *b == b'\n') {
            return Err(RewriteError::LineBreak {
                seq: replacement.seq,
            });
        }
        let Some(unit) = units.iter().find(|unit| {
            unit.seq == replacement.seq
                && unit.kind == replacement.kind
                && (unit.kind == UnitKind::Text || unit.name == uppercase_name(replacement.name))
        }) else {
            return Err(RewriteError::MissingSpan {
                seq: replacement.seq,
            });
        };
        if unit.kind == UnitKind::Text {
            let trimmed = replacement
                .bytes
                .iter()
                .position(|b| !b.is_ascii_whitespace())
                .map_or(replacement.bytes, |at| &replacement.bytes[at..]);
            let comment = replacement
                .bytes
                .windows(2)
                .any(|pair| pair == b"//" || pair == b"/*");
            if comment || matches!(trimmed.first(), Some(b'#') | Some(b'\\')) {
                return Err(RewriteError::Syntax {
                    seq: replacement.seq,
                });
            }
        }
        let mut bytes = replacement.bytes.to_vec();
        if let Some(quote) = unit.quote {
            let mut escaped = Vec::with_capacity(bytes.len() + 4);
            let mut at = 0usize;
            while at < bytes.len() {
                let width = step(codec, &bytes, at).min(bytes.len() - at);
                if width == 1 && (bytes[at] == quote || bytes[at] == b'\\') {
                    escaped.push(b'\\');
                }
                escaped.extend_from_slice(&bytes[at..at + width]);
                at += width;
            }
            bytes = escaped;
        }
        edits.push((unit.text_start, unit.text_end, bytes));
    }
    edits.sort_by_key(|(start, _, _)| *start);
    let mut out = Vec::with_capacity(line.len());
    let mut cursor = 0usize;
    for (start, end, bytes) in edits {
        if start < cursor || end > line.len() {
            continue;
        }
        out.extend_from_slice(&line[cursor..start]);
        out.extend_from_slice(&bytes);
        cursor = end;
    }
    out.extend_from_slice(&line[cursor..]);
    Ok(out)
}
