#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JsonError {
    pub offset: usize,
    pub message: String,
}

impl JsonError {
    pub(crate) fn at(offset: usize, message: String) -> Self {
        Self { offset, message }
    }
}

use crate::json::Json;

pub(super) struct Parser<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) src: &'a str,
    pub(super) pos: usize,
}

impl Parser<'_> {
    pub(super) fn err(&self, message: String) -> JsonError {
        JsonError::at(self.pos, message)
    }
    pub(super) fn ws(&mut self) {
        while matches!(self.bytes.get(self.pos), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    pub(super) fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    pub(super) fn expect(&mut self, b: u8) -> Result<(), JsonError> {
        if self.peek() == Some(b) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.err(format!(
                "expected '{}' at byte {}, found {:?}",
                b as char,
                self.pos,
                self.peek().map(|x| x as char)
            )))
        }
    }

    pub(super) fn value(&mut self) -> Result<Json, JsonError> {
        self.ws();
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => self.string().map(Json::Str),
            Some(b't') => {
                self.keyword("true")?;
                Ok(Json::Bool(true))
            }
            Some(b'f') => {
                self.keyword("false")?;
                Ok(Json::Bool(false))
            }
            Some(b'n') => {
                self.keyword("null")?;
                Ok(Json::Null)
            }
            Some(b'-' | b'0'..=b'9') => self.number().map(Json::Int),
            other => Err(self.err(format!(
                "unexpected {:?} at byte {}",
                other.map(|x| x as char),
                self.pos,
            ))),
        }
    }

    pub(super) fn keyword(&mut self, word: &str) -> Result<(), JsonError> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(())
        } else {
            Err(self.err(format!("expected `{word}` at byte {}", self.pos)))
        }
    }

    pub(super) fn number(&mut self) -> Result<i64, JsonError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let digits_start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == digits_start {
            return Err(self.err(format!("expected digits at byte {start}")));
        }
        let text = &self.src[start..self.pos];
        if text.len() > 1 && text.starts_with('0') {
            return Err(self.err(format!("leading zero in number at byte {start}")));
        }
        text.parse::<i64>()
            .map_err(|_| self.err(format!("integer out of range at byte {start}: {text}")))
    }

    pub(super) fn string(&mut self) -> Result<String, JsonError> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let Some(b) = self.peek() else {
                return Err(self.err("unterminated string".to_string()));
            };
            match b {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.pos += 1;
                    self.escape(&mut out)?;
                }
                0x00..=0x1f => {
                    return Err(self.err(format!("raw control byte {b:#04x} in string")));
                }
                0x20..=0x7f => {
                    out.push(b as char);
                    self.pos += 1;
                }
                _ => {
                    let ch = self.src[self.pos..]
                        .chars()
                        .next()
                        .ok_or_else(|| self.err("invalid UTF-8 at string boundary".to_string()))?;
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    pub(super) fn escape(&mut self, out: &mut String) -> Result<(), JsonError> {
        let Some(b) = self.peek() else {
            return Err(self.err("unterminated escape".to_string()));
        };
        self.pos += 1;
        match b {
            b'"' => out.push('"'),
            b'\\' => out.push('\\'),
            b'/' => out.push('/'),
            b'b' => out.push('\u{08}'),
            b'f' => out.push('\u{0c}'),
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b't' => out.push('\t'),
            b'u' => {
                let hi = self.hex4()?;
                let code = if (0xd800..=0xdbff).contains(&hi) {
                    if self.peek() != Some(b'\\') {
                        return Err(self.err("high surrogate without low surrogate".to_string()));
                    }
                    self.pos += 1;
                    self.expect(b'u')?;
                    let lo = self.hex4()?;
                    if !(0xdc00..=0xdfff).contains(&lo) {
                        return Err(self.err(format!("invalid low surrogate {lo:#06x}")));
                    }
                    0x10000 + (((hi as u32 - 0xd800) << 10) | (lo as u32 - 0xdc00))
                } else if (0xdc00..=0xdfff).contains(&hi) {
                    return Err(self.err(format!("lone low surrogate {hi:#06x}")));
                } else {
                    hi as u32
                };
                let ch = char::from_u32(code).ok_or_else(|| self.err(format!("invalid unicode scalar {code:#08x}")))?;
                out.push(ch);
            }
            other => return Err(self.err(format!("unknown escape \\{}", other as char))),
        }
        Ok(())
    }

    pub(super) fn hex4(&mut self) -> Result<u16, JsonError> {
        if self.pos + 4 > self.bytes.len() {
            return Err(self.err("truncated \\u escape".to_string()));
        }
        let bytes = &self.bytes[self.pos..self.pos + 4];
        let mut value = 0u16;
        for &b in bytes {
            let digit = match b {
                b'0'..=b'9' => b - b'0',
                b'a'..=b'f' => b - b'a' + 10,
                b'A'..=b'F' => b - b'A' + 10,
                _ => {
                    return Err(self.err(format!("invalid hex byte {b:#04x} in \\u escape at byte {}", self.pos)));
                }
            };
            value = (value << 4) | u16::from(digit);
        }
        self.pos += 4;
        Ok(value)
    }

    pub(super) fn array(&mut self) -> Result<Json, JsonError> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Json::Arr(items));
        }
        loop {
            items.push(self.value()?);
            self.ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Json::Arr(items));
                }
                other => {
                    return Err(self.err(format!(
                        "expected ',' or ']' at byte {}, found {:?}",
                        self.pos,
                        other.map(|x| x as char)
                    )));
                }
            }
        }
    }

    pub(super) fn object(&mut self) -> Result<Json, JsonError> {
        self.expect(b'{')?;
        let mut items: Vec<(String, Json)> = Vec::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Json::Obj(items));
        }
        loop {
            self.ws();
            let key = self.string()?;
            if items.iter().any(|(k, _)| k == &key) {
                return Err(self.err(format!("duplicate key `{key}`")));
            }
            self.ws();
            self.expect(b':')?;
            let value = self.value()?;
            items.push((key, value));
            self.ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Json::Obj(items));
                }
                other => {
                    return Err(self.err(format!(
                        "expected ',' or '}}' at byte {}, found {:?}",
                        self.pos,
                        other.map(|x| x as char)
                    )));
                }
            }
        }
    }
}
