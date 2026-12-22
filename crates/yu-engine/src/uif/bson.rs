use std::collections::BTreeMap;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_format::json::Value;

use crate::uif::api_mask::read_exact;
use crate::uif::api_mask::read_i32;

fn bson_err(detail: impl Into<String>) -> Diag {
    Diag::recoverable(yu_format::code::CODEC_INVALID, Boundary::Format).with_detail(detail)
}

pub(super) fn bson_document(bytes: &[u8], at: usize) -> Result<(Value, usize), Diag> {
    let length = read_i32(bytes, at, bytes.len())?;
    if length < 5 {
        return Err(bson_err(format!("invalid BSON document length {length}")));
    }
    let end = at + length as usize;
    if end > bytes.len() {
        return Err(bson_err("BSON document out of bounds".to_string()));
    }
    if bytes[end - 1] != 0 {
        return Err(bson_err("BSON document missing its trailing 0".to_string()));
    }
    let mut object = BTreeMap::new();
    let mut pos = at + 4;
    while pos < end - 1 {
        let kind = bytes[pos];
        pos += 1;
        let (key, next) = bson_cstring(bytes, pos, end)?;
        pos = next;
        let (value, next) = bson_value(bytes, kind, pos, end)?;
        pos = next;
        object.insert(key, value);
    }
    if pos != end - 1 {
        return Err(bson_err("BSON document elements misaligned".to_string()));
    }
    Ok((Value::Object(object), end))
}

pub(super) fn bson_value(bytes: &[u8], kind: u8, at: usize, end: usize) -> Result<(Value, usize), Diag> {
    match kind {
        0x01 => {
            let value = f64::from_le_bytes(read_exact::<8>(bytes, at, end)?);
            Ok((Value::Number(value), at + 8))
        }
        0x02 | 0x0d | 0x0e => {
            let length = read_i32(bytes, at, end)?;
            if length < 1 || at + 4 + length as usize > end {
                return Err(bson_err("invalid BSON string length".to_string()));
            }
            let start = at + 4;
            let stop = start + length as usize - 1;
            let text = std::str::from_utf8(&bytes[start..stop])
                .map_err(|e| bson_err(format!("BSON string is not UTF-8: {e}")))?;
            Ok((Value::String(text.to_string()), start + length as usize))
        }
        0x03 => bson_document(bytes, at),
        0x04 => {
            let (value, next) = bson_document(bytes, at)?;
            let Value::Object(object) = value else {
                return Err(bson_err("BSON array is not a document".to_string()));
            };
            let mut items = Vec::with_capacity(object.len());
            for (key, value) in object {
                let index: usize = key
                    .parse()
                    .map_err(|_| bson_err(format!("BSON array key `{key}` is not numeric")))?;
                items.push((index, value));
            }
            items.sort_by_key(|(index, _)| *index);
            Ok((Value::Array(items.into_iter().map(|(_, value)| value).collect()), next))
        }
        0x05 => {
            let length = read_i32(bytes, at, end)?;
            if length < 0 || at + 4 + 1 + length as usize > end {
                return Err(bson_err("invalid BSON binary length".to_string()));
            }
            let next = at + 4 + 1 + length as usize;

            Ok((Value::String(format!("<binary {length} bytes>")), next))
        }
        0x06 | 0x0a | 0x7f | 0xff => Ok((Value::Null, at)),
        0x07 => {
            let raw = read_exact::<12>(bytes, at, end)?;
            let text = raw.iter().map(|b| format!("{b:02x}")).collect::<String>();
            Ok((Value::String(text), at + 12))
        }
        0x08 => {
            let raw = read_exact::<1>(bytes, at, end)?;
            Ok((Value::Bool(raw[0] != 0), at + 1))
        }
        0x09 | 0x11 | 0x12 => {
            let value = i64::from_le_bytes(read_exact::<8>(bytes, at, end)?);
            Ok((Value::Number(value as f64), at + 8))
        }
        0x10 => {
            let value = read_i32(bytes, at, end)?;
            Ok((Value::Number(value as f64), at + 4))
        }
        other => Err(bson_err(format!("unsupported BSON type 0x{other:02x}"))),
    }
}

pub(super) fn bson_cstring(bytes: &[u8], at: usize, end: usize) -> Result<(String, usize), Diag> {
    let mut pos = at;
    while pos < end && bytes[pos] != 0 {
        pos += 1;
    }
    if pos >= end {
        return Err(bson_err("BSON cstring out of bounds".to_string()));
    }
    let text = std::str::from_utf8(&bytes[at..pos]).map_err(|e| bson_err(format!("BSON key is not UTF-8: {e}")))?;
    Ok((text.to_string(), pos + 1))
}
