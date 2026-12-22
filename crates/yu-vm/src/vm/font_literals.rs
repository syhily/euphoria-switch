use std::collections::BTreeSet;

use yu_format::Codec;
use yu_format::script::literal;
use yu_format::text::TunnelTable;

use crate::vm::Vm;

fn encode_alias(text: &str, codec: Codec, tunnel: Option<&TunnelTable>) -> Option<Vec<u8>> {
    if codec == Codec::Utf8 {
        return (!text.is_empty()).then(|| text.as_bytes().to_vec());
    }
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        if let Some(unit) = codec.encode_char(ch) {
            if unit < 0x100 {
                out.push(unit as u8);
            } else {
                out.push((unit & 0xff) as u8);
                out.push((unit >> 8) as u8);
            }
            continue;
        }
        if let Some(pair) = tunnel.and_then(|table| table.encode_char(ch)) {
            out.extend_from_slice(&pair);
            continue;
        }
        return None;
    }
    (!out.is_empty()).then_some(out)
}

impl Vm {
    pub fn apply_default_font_aliases(&mut self, replacement: &str, aliases: &[&str]) -> Result<usize, String> {
        if replacement.trim().is_empty() || aliases.is_empty() {
            return Ok(0);
        }
        let codec = self.script_codec;
        let tunnel = self.display.tunnel.as_ref();
        let Some(encoded) = encode_alias(replacement, codec, tunnel) else {
            return Err(format!(
                "default family {replacement:?} is not encodable in script codec {}",
                codec.as_str()
            ));
        };
        let alias_keys: BTreeSet<Vec<u8>> = aliases
            .iter()
            .filter_map(|alias| encode_alias(alias, codec, tunnel))
            .collect();
        if alias_keys.is_empty() || alias_keys.iter().all(|key| *key == encoded) {
            return Ok(0);
        }

        let preloaded: std::collections::BTreeSet<u32> = self
            .tables
            .scripts
            .iter()
            .enumerate()
            .filter(|(_, s)| s.is_some())
            .map(|(id, _)| id as u32)
            .collect();
        let script_ids: Vec<u32> = self.tables.script_paths.keys().copied().collect();
        let mut table = self.translation.take().unwrap_or_default();
        let mut applied = 0usize;
        for id in script_ids {
            if self.tables.script(id).is_none() && self.tables.load_script(self.src.as_ref(), id).is_err() {
                continue;
            }
            let Some(script) = self.tables.script(id) else {
                continue;
            };
            let mut patches = Vec::new();
            for pc in 0..script.group_count() {
                let mut site = Vec::new();
                for (window_index, window) in script.group_windows(pc).iter().enumerate() {
                    if window.length == 0 || window.slot == 0 {
                        continue;
                    }
                    let Some(payload) = script.window_payload(window) else {
                        continue;
                    };
                    for (segment, text) in literal::segments(payload, codec) {
                        if alias_keys.contains(text) && text != encoded.as_slice() {
                            site.push((
                                u16::try_from(window_index).unwrap_or(u16::MAX),
                                segment,
                                encoded.clone(),
                            ));
                        }
                    }
                }
                if !site.is_empty() {
                    patches.push((u32::try_from(pc).unwrap_or(u32::MAX), site));
                }
            }
            if patches.is_empty() {
                continue;
            }
            #[cfg(yu_aot)]
            self.archive_compatible.take();
            if self.compiled.len() <= id as usize {
                self.compiled.resize_with(id as usize + 1, || None);
            }
            self.compiled[id as usize] = None;
            for (pc, site) in patches {
                for (window, segment, bytes) in site {
                    table.insert_literal(id, pc, window, segment, bytes);
                    applied += 1;
                }
            }
        }
        for (idx, slot) in self.tables.scripts.iter_mut().enumerate() {
            if !preloaded.contains(&(idx as u32)) {
                *slot = None;
            }
        }
        if applied == 0 {
            if table.is_empty() {
                self.translation = None;
            } else {
                self.translation = Some(table);
            }
            return Ok(0);
        }
        self.translation = Some(table);
        self.decode_cache.clear();
        self.decode_cache_entries = 0;
        Ok(applied)
    }
}
