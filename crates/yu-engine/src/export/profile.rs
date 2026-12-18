use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextCodecChoice {
    Auto,

    Fixed(yu_format::Codec),
}

impl TextCodecChoice {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(Self::Auto),
            "cp932" | "sjis" | "shift_jis" | "" => Ok(Self::Fixed(yu_format::Codec::Cp932)),
            "gbk" | "cp936" => Ok(Self::Fixed(yu_format::Codec::Gbk)),
            "big5" | "cp950" => Ok(Self::Fixed(yu_format::Codec::Big5)),
            "cp949" | "uhc" | "euc-kr" | "euckr" | "kr" => Ok(Self::Fixed(yu_format::Codec::Cp949)),
            "cp1252" | "windows-1252" | "win1252" => Ok(Self::Fixed(yu_format::Codec::Cp1252)),
            "utf8" | "utf-8" => Ok(Self::Fixed(yu_format::Codec::Utf8)),
            other => Err(format!(
                "text-codec accepts only auto|cp932|gbk|big5|cp949|cp1252|utf8, got `{other}`"
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportFormat {
    #[default]
    Csv,

    TranslateJson,
}

impl ExportFormat {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "csv" | "" => Ok(Self::Csv),
            "translate-json" | "translate" | "json" => Ok(Self::TranslateJson),
            other => Err(format!(
                "format accepts only csv|translate-json, got `{other}`"
            )),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct TextProfile {
    pub adapter: Option<String>,
    pub codec: Option<yu_format::Codec>,
    pub script_codec: Option<yu_format::Codec>,
    pub char_def: Option<String>,
    pub text_define: Option<String>,
    pub name_api: Option<String>,
    pub mark_api: Option<String>,
    pub match_arg: Option<usize>,
    pub name_arg: Option<usize>,
    pub marks: Vec<String>,
    pub ruby: Option<RubyMarkers>,
    pub two_part_separator: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RubyMarkers {
    pub open: String,
    pub mid: String,
    pub close: String,
}

pub(super) fn parse_profile_codec(value: &str) -> Option<yu_format::Codec> {
    match value.trim().to_ascii_lowercase().as_str() {
        "cp932" => Some(yu_format::Codec::Cp932),
        "gbk" => Some(yu_format::Codec::Gbk),
        "big5" => Some(yu_format::Codec::Big5),
        "cp949" => Some(yu_format::Codec::Cp949),
        "cp1252" => Some(yu_format::Codec::Cp1252),
        "utf8" | "utf-8" => Some(yu_format::Codec::Utf8),
        _ => None,
    }
}

impl TextProfile {
    pub fn from_json(value: &Value) -> Result<Self, Failure> {
        let object = value
            .as_object()
            .ok_or_else(|| Failure::runtime("text profile root must be an object".to_string()))?;
        let text = |key: &str| {
            object
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        let marks = object
            .get("marks")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|mark| !mark.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let ruby = object
            .get("ruby")
            .and_then(Value::as_object)
            .and_then(|ruby| {
                let open = ruby.get("open").and_then(Value::as_str)?.to_string();
                let mid = ruby.get("mid").and_then(Value::as_str)?.to_string();
                let close = ruby.get("close").and_then(Value::as_str)?.to_string();
                if open.is_empty() || mid.is_empty() || close.is_empty() {
                    None
                } else {
                    Some(RubyMarkers { open, mid, close })
                }
            });
        let two_part_separator = object
            .get("two_part")
            .and_then(|two| {
                two.as_str().map(str::to_string).or_else(|| {
                    two.as_object()
                        .and_then(|two| two.get("separator"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
            })
            .or_else(|| text("two_part_separator"))
            .filter(|separator| !separator.is_empty());
        let arg_mapping = object.get("arg_mapping").and_then(Value::as_object);
        let arg_index = |key: &str| {
            arg_mapping
                .and_then(|mapping| mapping.get(key))
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
        };
        let parse_codec = |key: &str| -> Result<Option<yu_format::Codec>, Failure> {
            match object.get(key).and_then(Value::as_str) {
                Some(value) if !value.trim().is_empty() => {
                    Ok(Some(parse_profile_codec(value).ok_or_else(|| {
                        Failure::runtime(format!("unsupported text profile {key}: `{value}`"))
                    })?))
                }
                _ => Ok(None),
            }
        };
        let codec = parse_codec("codec")?;
        let script_codec = parse_codec("script_codec")?;
        Ok(Self {
            adapter: text("adapter"),
            codec,
            script_codec,
            char_def: text("char_def"),
            text_define: text("text_define"),
            name_api: text("name_api"),
            mark_api: text("mark_api"),
            match_arg: arg_index("match"),
            name_arg: arg_index("name"),
            marks,
            ruby,
            two_part_separator,
        })
    }
}

#[derive(Clone, Debug)]
pub struct ExportOptions {
    pub text_codec: TextCodecChoice,

    pub script_key: Option<[u8; 4]>,

    pub include_literals: bool,

    pub format: ExportFormat,

    pub runtime_characters: bool,

    pub runtime_ticks: u32,

    pub text_profile: Option<TextProfile>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            text_codec: TextCodecChoice::Auto,
            script_key: None,
            include_literals: true,
            format: ExportFormat::Csv,
            runtime_characters: false,
            runtime_ticks: 600,
            text_profile: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportReport {
    pub text_codec: yu_format::Codec,
    pub text_codec_source: String,
    pub text_codec_scores: Option<(f64, f64)>,

    pub text_tunnel: bool,
    pub script_key_hex: String,
    pub script_key_source: String,
    pub scripts: u32,
    pub text_units: u64,
    pub literal_units: u64,
    pub literal_skipped: u64,
    pub scenario_files: u32,
    pub scenario_units: u64,
    pub character_variants: u32,
    pub characters: u64,

    pub choices: u64,

    pub runtime_character_slots: u32,
    pub runtime_character_values: u64,
    pub skipped: Vec<String>,
    pub warnings: Vec<String>,
}

impl Default for ExportReport {
    fn default() -> Self {
        Self {
            text_codec: yu_format::Codec::Cp932,
            text_codec_source: String::new(),
            text_codec_scores: None,
            text_tunnel: false,
            script_key_hex: String::new(),
            script_key_source: String::new(),
            scripts: 0,
            text_units: 0,
            literal_units: 0,
            literal_skipped: 0,
            scenario_files: 0,
            scenario_units: 0,
            character_variants: 0,
            characters: 0,
            choices: 0,
            runtime_character_slots: 0,
            runtime_character_values: 0,
            skipped: Vec::new(),
            warnings: Vec::new(),
        }
    }
}
