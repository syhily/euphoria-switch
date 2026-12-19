use yu_format::Codec;
use yu_vfs::LookupKey;

use crate::patch::LiteralScore;
use crate::patch::script_id_of_name;
use crate::project::CODEC;
use crate::project::Project;

pub(super) fn probe_codec_by_script_literals(project: &Project, candidates: &[Codec]) -> Option<Codec> {
    const MAX_SCRIPTS: usize = 512;
    const MAX_TOTAL_BYTES: u64 = 32 * 1024 * 1024;
    const MAX_SCRIPT_BYTES: u64 = 8 * 1024 * 1024;
    const MAX_LITERALS: usize = 8192;
    const PER_SCRIPT_LITERALS: usize = 64;
    const MIN_LITERALS: u32 = 8;
    const MIN_NON_ASCII: u64 = 64;

    if candidates.len() < 2 {
        return None;
    }
    let key = project.resolve_script_key(None).ok()?;
    let source = project.open_source().ok()?;
    let dir = LookupKey::new(b"ysbin", CODEC).ok()?;
    let mut names: Vec<(u64, Vec<u8>)> = source
        .list(&dir)
        .ok()?
        .into_iter()
        .filter(|entry| matches!(entry.kind, yu_vfs::EntryKind::File))
        .filter_map(|entry| {
            let size = entry.size?;
            if size > MAX_SCRIPT_BYTES || script_id_of_name(&entry.name).is_none() {
                return None;
            }
            Some((size, entry.name))
        })
        .collect();

    names.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    names.truncate(MAX_SCRIPTS);

    let mut scores = vec![LiteralScore::default(); candidates.len()];
    let mut literals = 0usize;
    let mut total_bytes = 0u64;
    'scripts: for (size, name) in names {
        if total_bytes.saturating_add(size) > MAX_TOTAL_BYTES {
            continue;
        }
        let mut raw = b"ysbin/".to_vec();
        raw.extend_from_slice(&name);
        let Ok(path) = LookupKey::new(&raw, CODEC) else {
            continue;
        };
        let Ok(data) = source.open(&path) else {
            continue;
        };
        let Some(script_id) = script_id_of_name(&name) else {
            continue;
        };
        let Ok(script) = yu_model::tables::ScriptFile::parse(script_id, &data, key.bytes) else {
            continue;
        };
        total_bytes += size;
        let mut script_literals = 0usize;
        'windows: for pc in 0..script.group_count() {
            for rec in script.group_windows(pc) {
                let Some(payload) = script.window_payload(rec) else {
                    continue;
                };
                let mut pos = 0usize;
                while pos + 3 <= payload.len() {
                    let op = payload[pos];
                    let len = u16::from_le_bytes([payload[pos + 1], payload[pos + 2]]) as usize;
                    let Some(end) = pos.checked_add(3 + len) else {
                        break;
                    };
                    if end > payload.len() {
                        break;
                    }
                    if op == 0x4d {
                        for (index, codec) in candidates.iter().enumerate() {
                            scores[index].score_literal(&payload[pos + 3..end], *codec);
                        }
                        literals += 1;
                        script_literals += 1;
                        if script_literals >= PER_SCRIPT_LITERALS {
                            break 'windows;
                        }
                    }
                    pos = end;
                }
                if literals >= MAX_LITERALS {
                    break 'scripts;
                }
            }
        }
    }

    let mut order: Vec<usize> = (0..candidates.len()).collect();
    order.sort_by_key(|&index| scores[index].score);
    let best = scores[order[0]];
    let second = scores[order[1]];
    if best.closed + best.unterminated < MIN_LITERALS || best.non_ascii < MIN_NON_ASCII || best.score + 8 > second.score
    {
        return None;
    }
    Some(candidates[order[0]])
}
