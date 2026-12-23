use yu_font::ENGINE_DEFAULT_FAMILIES;
use yu_font::FontSource;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FaceFallback {
    None,
    Name(Vec<u8>),
}

pub(super) fn font_source_summary(source: &FontSource, elapsed_ms: u128) -> String {
    let head = format!(
        "[font] system fonts: {} faces enumerated in {elapsed_ms}ms",
        source.len()
    );
    match source.default_face() {
        Ok(face) => format!(
            "{head}; engine default family \"{}\" -> {}",
            source.default_family_hit().unwrap_or("<unresolved>"),
            source.describe_face(face)
        ),
        Err(_) => format!(
            "{head}; none of the engine default families is installed: {}",
            ENGINE_DEFAULT_FAMILIES.join(", ")
        ),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FaceKey {
    Name(Vec<u8>),
    No(i64),
    Default,
}

impl FaceKey {
    pub(super) fn of_style(style: &yu_gfx::TextStyle) -> Self {
        if let Some(name) = &style.name {
            FaceKey::Name(name.clone())
        } else if let Some(no) = style.font_no {
            FaceKey::No(no)
        } else {
            FaceKey::Default
        }
    }

    pub(super) fn describe(&self) -> String {
        match self {
            FaceKey::Name(bytes) => {
                let (chars, _) = yu_format::codec::decode_lossy(bytes);
                let text: String = chars.into_iter().collect();
                format!("NAME=\"{text}\"")
            }
            FaceKey::No(no) => format!("NO={no}"),
            FaceKey::Default => "Default(script gave no font)".to_string(),
        }
    }
}
