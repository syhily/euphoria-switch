use yu_format::Codec;

use super::detect_utf8_by_script_literals;
use crate::Failure;
use crate::patch::PatchKind;
use crate::patch::PatchProfile;
use crate::patch::PatchSource;
use crate::patch::hooks::attach_patch_font;
use crate::patch::literals::attach_uif;
use crate::patch::literals::static_codec_for_v555;
use crate::patch::manifest::has_yuris_tools_signature;
use crate::patch::manifest::read_manifest;
use crate::patch::manifest::read_tunnel;
use crate::project::Project;

pub fn detect(project: &Project) -> Result<PatchProfile, Failure> {
    let mut profile = detect_route(project)?;
    attach_patch_font(&mut profile, project)?;
    attach_uif(&mut profile, project)?;
    Ok(profile)
}
pub(crate) fn detect_route(project: &Project) -> Result<PatchProfile, Failure> {
    if let Some(manifest) = read_manifest(project)? {
        return Ok(manifest);
    }
    if let Some(tunnel) = read_tunnel(project, None)? {
        return Ok(PatchProfile {
            kind: PatchKind::Tunnel,
            execution: Codec::Cp932,
            text_default: Codec::Cp932,
            name: Codec::Cp932,
            tunnel: Some(tunnel),
            source: PatchSource::Heuristic,
            evidence: vec!["heuristic: sjis_ext.bin".to_string()],
            ..PatchProfile::default()
        });
    }
    if has_yuris_tools_signature(project) {
        return Ok (PatchProfile { kind : PatchKind :: Gbk , execution : Codec :: Gbk , text_default : Codec :: Gbk , name : Codec :: Cp932 , source : PatchSource :: Heuristic , evidence : vec ! ["heuristic: YURIS_TOOLS signature (MyDll PDB/import);                  prefer explicit --patch gbk for correctness" . to_string () ,] , .. PatchProfile :: default () }) ;
    }
    if let Some((codec, evidence)) = static_codec_for_v555(project) {
        let mut profile = match codec {
            Codec::Gbk => PatchProfile {
                kind: PatchKind::Gbk,
                execution: Codec::Gbk,
                text_default: Codec::Gbk,
                name: Codec::Cp932,
                source: PatchSource::Heuristic,
                ..PatchProfile::default()
            },
            Codec::Big5 => PatchProfile {
                kind: PatchKind::Big5,
                execution: Codec::Big5,
                text_default: Codec::Big5,
                name: Codec::Cp932,
                source: PatchSource::Heuristic,
                ..PatchProfile::default()
            },
            Codec::Cp949 => PatchProfile {
                kind: PatchKind::Cp949,
                execution: Codec::Cp949,
                text_default: Codec::Cp949,
                name: Codec::Cp932,
                source: PatchSource::Heuristic,
                ..PatchProfile::default()
            },
            Codec::Cp1252 => PatchProfile {
                kind: PatchKind::Cp1252,
                execution: Codec::Cp1252,
                text_default: Codec::Cp1252,
                name: Codec::Cp932,
                source: PatchSource::Heuristic,
                ..PatchProfile::default()
            },
            Codec::Cp932 => PatchProfile {
                source: PatchSource::Heuristic,
                ..PatchProfile::default()
            },
            Codec::Utf8 => PatchProfile {
                kind: PatchKind::Utf8,
                execution: Codec::Utf8,
                text_default: Codec::Utf8,
                name: Codec::Cp932,
                source: PatchSource::Heuristic,
                ..PatchProfile::default()
            },
        };
        profile.evidence.push(evidence);
        return Ok(profile);
    }
    if let Some(evidence) = detect_utf8_by_script_literals(project) {
        return Ok(PatchProfile {
            kind: PatchKind::Utf8,
            execution: Codec::Utf8,
            text_default: Codec::Utf8,
            name: Codec::Cp932,
            source: PatchSource::Heuristic,
            evidence: vec![evidence],
            ..PatchProfile::default()
        });
    }
    Ok(PatchProfile::default())
}
