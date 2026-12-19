mod literals;
pub use literals::LiteralScore;
use literals::attach_uif;
pub use literals::is_helper_exe;
use literals::is_literal_quote;
pub use literals::lead_table;
pub use literals::script_id_of_name;
pub use literals::static_codec_for_v555;
pub use literals::static_codec_in_bytes;
use literals::strip_terminator;
mod hooks;
use hooks::HOOK_INI_MAX_BYTES;
pub use hooks::HookFont;
use hooks::attach_patch_font;
use hooks::find_hook_ini;
pub use hooks::parse_hook_font;
mod manifest;
use manifest::has_yuris_tools_signature;
pub use manifest::load_tunnel;
use manifest::read_manifest;
use manifest::read_tunnel;

mod patch_selection;
pub use patch_selection::PatchSelection;
mod detect;
pub use detect::detect;
pub use detect::detect_patch_font;
pub use detect::detect_patch_font_in;
mod probe_codec_by_script_literals;
use std::path::Path;
use std::path::PathBuf;

use probe_codec_by_script_literals::probe_codec_by_script_literals;
use yu_format::Codec;
use yu_format::text::CodecConfig;
use yu_format::text::DisplayConfig;
use yu_format::text::TunnelTable;
use yu_vfs::LookupKey;

use crate::Failure;
use crate::json;
use crate::project::CODEC;
use crate::project::Project;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PatchKind {
    #[default]
    Auto,

    Original,

    Gbk,

    Big5,

    Cp949,

    Cp1252,

    Tunnel,

    Utf8,
}

impl PatchKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            PatchKind::Auto => "auto",
            PatchKind::Original => "original",
            PatchKind::Gbk => "gbk",
            PatchKind::Big5 => "big5",
            PatchKind::Cp949 => "cp949",
            PatchKind::Cp1252 => "cp1252",
            PatchKind::Tunnel => "tunnel",
            PatchKind::Utf8 => "utf8",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Ok(PatchKind::Auto),
            "original" | "off" | "none" | "cp932" | "sjis" | "shift_jis" => Ok(PatchKind::Original),
            "gbk" | "cp936" | "gb2312" => Ok(PatchKind::Gbk),
            "big5" | "cp950" | "big-5" => Ok(PatchKind::Big5),
            "cp949" | "uhc" | "euc-kr" | "euckr" | "kr" | "korean" => Ok(PatchKind::Cp949),
            "cp1252" | "windows-1252" | "win1252" | "es" | "spanish" => Ok(PatchKind::Cp1252),
            "tunnel" | "sjis_ext" => Ok(PatchKind::Tunnel),
            "utf8" | "utf-8" => Ok(PatchKind::Utf8),
            other => Err(format!(
                "unknown patch type `{other}`; available: auto | original | gbk | big5 | cp949 | cp1252 | tunnel | utf8"
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PatchProfile {
    pub kind: PatchKind,

    pub execution: Codec,

    pub text_default: Codec,

    pub name: Codec,

    pub tunnel: Option<TunnelTable>,

    pub font: Option<PatchFont>,

    pub uif: Option<crate::uif::UifProfile>,

    pub source: PatchSource,

    pub evidence: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatchSource {
    Cli,

    Manifest,

    Heuristic,

    Default,
}

impl PatchSource {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            PatchSource::Cli => "cli",
            PatchSource::Manifest => "manifest",
            PatchSource::Heuristic => "heuristic",
            PatchSource::Default => "default",
        }
    }
}

impl Default for PatchProfile {
    fn default() -> Self {
        Self {
            kind: PatchKind::Original,
            execution: Codec::Cp932,
            text_default: Codec::Cp932,
            name: Codec::Cp932,
            tunnel: None,
            font: None,
            uif: None,
            source: PatchSource::Default,
            evidence: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchFont {
    pub path: PathBuf,

    pub declared_name: Option<String>,

    pub source: String,

    pub force: bool,
}

impl PatchFont {
    pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

    pub fn load(&self) -> Result<Vec<u8>, Failure> {
        let meta = std::fs::metadata(&self.path)
            .map_err(|e| Failure::runtime(format!("failed to read patch font {}: {e}", self.path.display())))?;
        if meta.len() == 0 {
            return Err(Failure::runtime(format!(
                "patch font {} is an empty file",
                self.path.display()
            )));
        }
        if meta.len() > Self::MAX_BYTES {
            return Err(Failure::runtime(format!(
                "patch font {} exceeds {}MiB",
                self.path.display(),
                Self::MAX_BYTES / (1024 * 1024)
            )));
        }
        std::fs::read(&self.path)
            .map_err(|e| Failure::runtime(format!("failed to read patch font {}: {e}", self.path.display())))
    }
}

impl PatchProfile {
    #[must_use]
    pub fn codecs(&self) -> CodecConfig {
        CodecConfig {
            script: self.execution,
            text: self.text_default,
            name: self.name,
        }
    }

    #[must_use]
    pub fn display(&self) -> DisplayConfig {
        let transform = self
            .uif
            .as_ref()
            .map(|uif| &uif.render)
            .filter(|transform| !transform.is_empty())
            .map(|transform| std::sync::Arc::new(transform.clone()));
        DisplayConfig {
            default: self.text_default,
            tunnel: self.tunnel.clone(),
            transform,
        }
    }

    #[must_use]
    pub fn summary(&self) -> String {
        format!(
            "kind={} source={} execution={} text={} name={} tunnel={} font={}",
            self.kind.as_str(),
            self.source.as_str(),
            self.execution.as_str(),
            self.text_default.as_str(),
            self.name.as_str(),
            self.tunnel.as_ref().is_some_and(|t| !t.is_empty()),
            self.font
                .as_ref()
                .map_or_else(|| "-".to_string(), |font| font.path.display().to_string())
        )
    }
}

pub fn describe(project: &Project) -> Result<String, Failure> {
    let profile = detect(project)?;
    Ok(format!("{} evidence={:?}", profile.summary(), profile.evidence))
}
