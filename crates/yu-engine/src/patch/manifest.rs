use yu_format::Codec;
use yu_format::text::CodecConfig;
use yu_format::text::TunnelTable;
use yu_vfs::LookupKey;

use crate::Failure;
use crate::json;
use crate::patch::PatchKind;
use crate::patch::PatchProfile;
use crate::patch::PatchSource;
use crate::project::CODEC;
use crate::project::Project;
pub(super) fn read_manifest(project: &Project) -> Result<Option<PatchProfile>, Failure> {
    let Some(bytes) = read_any(project, b"codecs.json", "codecs.json")? else {
        return Ok(None);
    };
    let text = std::str::from_utf8(&bytes).map_err(|e| Failure::runtime(format!("codecs.json is not UTF-8: {e}")))?;
    let value = json::parse(text).map_err(|e| Failure::runtime(format!("codecs.json parse failed: {e}")))?;
    let object = value
        .as_object()
        .ok_or_else(|| Failure::runtime("the codecs.json top level must be an object"))?;

    let mut profile = PatchProfile {
        kind: PatchKind::Gbk,
        source: PatchSource::Manifest,
        evidence: vec!["manifest: codecs.json".to_string()],
        ..PatchProfile::default()
    };
    if let Some(default) = object.get("default") {
        let cfg = parse_codec_object(default)?;
        profile.execution = cfg.script;
        profile.text_default = cfg.text;
        profile.name = cfg.name;
    }

    if profile.execution == Codec::Cp932
        && profile.text_default == Codec::Cp932
        && profile.name == Codec::Cp932
        && object.get("tunnel").is_none()
    {
        profile.kind = PatchKind::Original;
    } else if object.get("tunnel").is_none() {
        profile.kind = match profile.execution {
            Codec::Gbk => PatchKind::Gbk,
            Codec::Big5 => PatchKind::Big5,
            Codec::Cp949 => PatchKind::Cp949,
            Codec::Cp1252 => PatchKind::Cp1252,
            Codec::Utf8 => PatchKind::Utf8,

            Codec::Cp932 => PatchKind::Gbk,
        };
    }
    if let Some(tunnel) = object.get("tunnel") {
        let obj = tunnel
            .as_object()
            .ok_or_else(|| Failure::runtime("codecs.json `tunnel` must be an object"))?;
        let path = obj
            .get("path")
            .and_then(json::Value::as_str)
            .ok_or_else(|| Failure::runtime("codecs.json tunnel.path is missing"))?;
        let table = read_tunnel(project, Some(path))?
            .ok_or_else(|| Failure::runtime(format!("the tunnel table does not exist: {path}")))?;
        profile.tunnel = Some(table);
        profile.kind = PatchKind::Tunnel;
        profile.execution = Codec::Cp932;
        profile.text_default = Codec::Cp932;
    }
    Ok(Some(profile))
}

pub(super) fn parse_codec_object(value: &json::Value) -> Result<CodecConfig, Failure> {
    let object = value
        .as_object()
        .ok_or_else(|| Failure::runtime("codec config entries must be objects"))?;
    let mut cfg = CodecConfig::default();
    for (key, value) in object {
        let name = value
            .as_str()
            .ok_or_else(|| Failure::runtime(format!("codec field `{key}` must be a string")))?;
        let codec = Codec::from_name(name.trim())
            .map_err(|d| Failure::runtime(format!("codec field `{key}` is invalid: {d}")))?;
        match key.as_str() {
            "script" => cfg.script = codec,
            "text" => cfg.text = codec,
            "name" => cfg.name = codec,
            _ => {}
        }
    }
    Ok(cfg)
}

pub(super) fn has_yuris_tools_signature(project: &Project) -> bool {
    let Ok(entries) = std::fs::read_dir(project.root()) else {
        return false;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !matches!(ext.to_ascii_lowercase().as_str(), "dll" | "exe") {
            continue;
        }
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if meta.len() > 16 * 1024 * 1024 {
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if bytes
            .windows(b"yuris_tools\\ChangeFont".len())
            .any(|w| w == b"yuris_tools\\ChangeFont")
            || bytes.windows(b"MyDll.pdb".len()).any(|w| w == b"MyDll.pdb")
        {
            return true;
        }
    }
    false
}

pub fn load_tunnel(project: &Project) -> Result<Option<TunnelTable>, Failure> {
    read_tunnel(project, None)
}

pub(super) fn read_tunnel(project: &Project, path: Option<&str>) -> Result<Option<TunnelTable>, Failure> {
    let path = path.unwrap_or("sjis_ext.bin");
    let Some(bytes) = read_any(project, path.as_bytes(), path)? else {
        return Ok(None);
    };
    if bytes.len() > 1024 * 1024 {
        return Err(Failure::runtime(format!("{path} exceeds 1MiB")));
    }
    let table =
        TunnelTable::from_bytes(&bytes).map_err(|d| Failure::runtime(format!("failed to parse {path}: {d}")))?;
    Ok((!table.is_empty()).then_some(table))
}

pub(super) fn read_any(project: &Project, key: &[u8], root_name: &str) -> Result<Option<Vec<u8>>, Failure> {
    let source = project.open_source()?;
    if let Ok(key) = LookupKey::new(key, CODEC) {
        if let Ok(bytes) = source.open(&key) {
            return Ok(Some(bytes));
        }
    }
    let path = project.root().join(root_name);
    if path.is_file() {
        return std::fs::read(&path)
            .map(Some)
            .map_err(|e| Failure::runtime(format!("failed to read {}: {e}", path.display())));
    }
    if let Some(patch_root) = project.patch_root() {
        let fallback = patch_root.join(root_name);
        if fallback.is_file() {
            return std::fs::read(&fallback)
                .map(Some)
                .map_err(|e| Failure::runtime(format!("failed to read {}: {e}", fallback.display())));
        }
    }
    Ok(None)
}
