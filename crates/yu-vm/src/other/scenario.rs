#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub code: i64,

    pub text: Vec<u8>,
}

pub const EOL_CODE: i64 = 0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LexState {
    pub block_comment: bool,
}

#[must_use]
pub fn tokenize(line: &[u8], codec: yu_format::Codec) -> Vec<Token> {
    let mut state = LexState::default();
    tokenize_stateful(line, codec, &mut state)
}

#[must_use]
pub fn tokenize_stateful(line: &[u8], codec: yu_format::Codec, state: &mut LexState) -> Vec<Token> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let n = line.len();
    while i < n {
        if state.block_comment {
            while i < n {
                if line[i] == b'\r' {
                    out.push(Token {
                        code: EOL_CODE,
                        text: vec![0x0d],
                    });
                    i += 1;
                    continue;
                }
                if line[i] == b'*' && line.get(i + 1) == Some(&b'/') {
                    state.block_comment = false;
                    i += 2;
                    break;
                }
                i += scan_unit_len(line, i, codec);
            }
            if state.block_comment {
                break;
            }
            continue;
        }
        let b = line[i];
        match b {
            b' ' | b'\t' | b'\n' => i += 1,

            b';' => i += 1,
            b'\r' => {
                out.push(Token {
                    code: EOL_CODE,
                    text: vec![0x0d],
                });
                i += 1;
            }
            b'/' if line.get(i + 1) == Some(&b'/') => {
                out.push(Token {
                    code: EOL_CODE,
                    text: vec![0x0d],
                });
                break;
            }
            b'#' | b'\\' | b'(' | b')' | b',' | b'@' | b'$' => {
                let code = match b {
                    b'\\' => 0x33,
                    b'(' => 0x34,
                    b')' => 0x35,
                    b',' => 0x36,
                    b'@' => 0x37,
                    b'$' => 0x38,
                    _ => 0x39,
                };

                if b == b'#' && line.get(i + 1) == Some(&b'=') {
                    out.push(Token {
                        code,
                        text: vec![b'#'],
                    });
                    i += 2;
                    continue;
                }
                out.push(Token {
                    code,
                    text: vec![b],
                });
                i += 1;
            }
            b'"' => {
                let start = i + 1;
                let mut j = start;
                while j < n && line[j] != b'"' && line[j] != b'\r' {
                    j += scan_unit_len(line, j, codec);
                }
                out.push(Token {
                    code: 0x1f,
                    text: line[start..j.min(n)].to_vec(),
                });
                i = (j + 1).min(n);
            }

            b'/' if line.get(i + 1) == Some(&b'*') => {
                state.block_comment = true;
                i += 2;
            }

            b'-' if line.get(i + 1) == Some(&b'=') => {
                out.push(Token {
                    code: 0x0d,
                    text: b"-=".to_vec(),
                });
                i += 2;
            }

            b'+' | b'*' | b'/' => {
                let next = line.get(i + 1).copied();
                let operator = match (b, next) {
                    (b'+', Some(b'+')) => Some((0x0b, b"++".as_slice())),
                    (b'+', Some(b'=')) => Some((0x0c, b"+=".as_slice())),
                    (b'*', Some(b'=')) => Some((0x0e, b"*=".as_slice())),
                    (b'/', Some(b'=')) => Some((0x0f, b"/=".as_slice())),
                    _ => None,
                };
                if let Some((code, text)) = operator {
                    out.push(Token {
                        code,
                        text: text.to_vec(),
                    });
                    i += 2;
                } else {
                    out.push(Token {
                        code: 0x10,
                        text: vec![b],
                    });
                    i += 1;
                }
            }
            _ => {
                let (j, text) = scan_word(line, i, codec);
                if j > i {
                    out.push(Token { code: 0x20, text });
                    i = j;
                } else {
                    out.push(Token {
                        code: 0x10,
                        text: vec![b],
                    });
                    i += 1;
                }
            }
        }
    }
    out
}

fn scan_unit_len(line: &[u8], at: usize, codec: yu_format::Codec) -> usize {
    if codec == yu_format::Codec::Utf8 {
        codec.unit_len_at(line, at).max(1)
    } else {
        1 + usize::from(codec.is_lead(line[at]))
    }
}

fn scan_word(line: &[u8], start: usize, codec: yu_format::Codec) -> (usize, Vec<u8>) {
    let n = line.len();
    let is_lead = |b: u8| codec.is_lead(b);
    let mut j = start;
    if line.get(j) == Some(&b'-') {
        j += 1;
    }
    while j < n {
        let c = line[j];
        if !(c.is_ascii_alphanumeric() || c == b'_' || c == b'.' || c == b'/' || is_lead(c)) {
            break;
        }
        j += scan_unit_len(line, j, codec);
    }
    (j, line[start..j.min(n)].to_vec())
}
