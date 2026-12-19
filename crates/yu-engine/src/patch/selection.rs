use yu_format::Codec;

use crate::Failure;
use crate::patch::PatchKind;
use crate::patch::PatchProfile;
use crate::patch::PatchSource;
use crate::patch::detect;
use crate::patch::hooks::attach_patch_font;
use crate::patch::literals::attach_uif;
use crate::patch::manifest::read_tunnel;
use crate::project::Project;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PatchSelection {
    pub kind: PatchKind,
}

impl PatchSelection {
    #[must_use]
    pub const fn new(kind: PatchKind) -> Self {
        Self { kind }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        PatchKind::parse(value).map(Self::new)
    }

    pub fn profile(self, project: &Project) -> Result<PatchProfile, Failure> {
        let mut profile = match self.kind {
            PatchKind::Original => PatchProfile {
                kind: PatchKind::Original,
                source: PatchSource::Cli,
                evidence: vec!["cli: original".to_string()],
                ..PatchProfile::default()
            },
            PatchKind::Gbk => PatchProfile {
                kind: PatchKind::Gbk,
                execution: Codec::Gbk,
                text_default: Codec::Gbk,
                name: Codec::Cp932,
                source: PatchSource::Cli,
                evidence: vec!["cli: gbk".to_string()],
                ..PatchProfile::default()
            },
            PatchKind::Big5 => PatchProfile {
                kind: PatchKind::Big5,
                execution: Codec::Big5,
                text_default: Codec::Big5,
                name: Codec::Cp932,
                source: PatchSource::Cli,
                evidence: vec!["cli: big5".to_string()],
                ..PatchProfile::default()
            },
            PatchKind::Cp949 => PatchProfile {
                kind: PatchKind::Cp949,
                execution: Codec::Cp949,
                text_default: Codec::Cp949,
                name: Codec::Cp932,
                source: PatchSource::Cli,
                evidence: vec!["cli: cp949".to_string()],
                ..PatchProfile::default()
            },
            PatchKind::Cp1252 => PatchProfile {
                kind: PatchKind::Cp1252,
                execution: Codec::Cp1252,
                text_default: Codec::Cp1252,
                name: Codec::Cp932,
                source: PatchSource::Cli,
                evidence: vec!["cli: cp1252".to_string()],
                ..PatchProfile::default()
            },
            PatchKind::Utf8 => PatchProfile {
                kind: PatchKind::Utf8,
                execution: Codec::Utf8,
                text_default: Codec::Utf8,
                name: Codec::Cp932,
                source: PatchSource::Cli,
                evidence: vec!["cli: utf8".to_string()],
                ..PatchProfile::default()
            },
            PatchKind::Tunnel => {
                let tunnel = read_tunnel(project, None)?.ok_or_else(|| {
                    Failure::runtime("patch type tunnel needs the game root's sjis_ext.bin (not found)")
                })?;
                PatchProfile {
                    kind: PatchKind::Tunnel,
                    execution: Codec::Cp932,
                    text_default: Codec::Cp932,
                    name: Codec::Cp932,
                    tunnel: Some(tunnel),
                    source: PatchSource::Cli,
                    evidence: vec!["cli: tunnel".to_string()],
                    ..PatchProfile::default()
                }
            }
            PatchKind::Auto => return detect(project),
        };
        attach_patch_font(&mut profile, project)?;
        attach_uif(&mut profile, project)?;
        Ok(profile)
    }
}
