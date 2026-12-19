use std::borrow::Borrow;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;

use crate::codec::Codec;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LookupKey(Vec<u8>);

impl Borrow<[u8]> for LookupKey {
    fn borrow(&self) -> &[u8] {
        &self.0
    }
}

impl LookupKey {
    pub fn root() -> Self {
        Self(Vec::new())
    }

    pub fn new(raw: &[u8], codec: Codec) -> Result<Self, Diag> {
        let components = split_components(raw, codec)?;
        let mut bytes = Vec::new();
        for (i, component) in components.iter().enumerate() {
            if i > 0 {
                bytes.push(b'/');
            }
            bytes.extend_from_slice(&normalize_component(component, codec));
        }
        Ok(Self(bytes))
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    pub fn components(&self) -> Vec<&[u8]> {
        if self.0.is_empty() {
            Vec::new()
        } else {
            self.0.split(|&b| b == b'/').collect()
        }
    }

    pub fn parent(&self) -> Option<Self> {
        if self.0.is_empty() {
            return None;
        }
        match self.0.iter().rposition(|&b| b == b'/') {
            Some(i) => Some(Self(self.0[..i].to_vec())),
            None => Some(Self::root()),
        }
    }

    pub fn file_name(&self) -> Option<&[u8]> {
        if self.0.is_empty() {
            return None;
        }
        match self.0.iter().rposition(|&b| b == b'/') {
            Some(i) => Some(&self.0[i + 1..]),
            None => Some(&self.0[..]),
        }
    }

    pub fn display(&self) -> String {
        String::from_utf8_lossy(&self.0).into_owned()
    }
}

pub fn split_components(raw: &[u8], _codec: Codec) -> Result<Vec<Vec<u8>>, Diag> {
    let mut out = Vec::new();
    let mut current = Vec::new();
    for &b in raw {
        if b == 0 {
            return Err(path_error(raw, "NUL byte in lookup key"));
        }
        if b == b'\\' || b == b'/' {
            flush_component(&mut out, &mut current, raw)?;
            continue;
        }
        current.push(b);
    }
    flush_component(&mut out, &mut current, raw)?;
    Ok(out)
}

fn flush_component(out: &mut Vec<Vec<u8>>, current: &mut Vec<u8>, raw: &[u8]) -> Result<(), Diag> {
    if current.is_empty() {
        return Ok(());
    }
    let component = std::mem::take(current);
    if component == b"." {
        return Ok(());
    }
    if component == b".." {
        if out.pop().is_none() {
            return Err(path_error(
                raw,
                "`..` escapes the mount root after lexical normalization",
            ));
        }
        return Ok(());
    }
    out.push(component);
    Ok(())
}

pub fn normalize_component(raw: &[u8], codec: Codec) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let b = raw[i];
        if b >= 0x80 && codec.is_lead(b) && i + 1 < raw.len() {
            out.push(b);
            out.push(raw[i + 1]);
            i += 2;
        } else {
            out.push(b.to_ascii_lowercase());
            i += 1;
        }
    }
    out
}

fn path_error(raw: &[u8], detail: &str) -> Diag {
    Diag::recoverable(code::vfs::PATH, Boundary::Data)
        .at_data(raw.to_vec(), 0)
        .with_detail(detail.to_string())
}
