use yu_format::key::DEFAULT_KEY_BYTES;

use crate::Failure;
use crate::keys::KeySource;
use crate::keys::Sample;
use crate::keys::ScriptKey;
use crate::keys::hex4;

pub fn resolve_v2_key(samples: &[Sample], table: &yu_format::script::yscm::CommandTable) -> Result<ScriptKey, Failure> {
    let mut candidates: Vec<([u8; 4], KeySource)> = Vec::new();
    let push = |bytes: [u8; 4], source: KeySource, out: &mut Vec<([u8; 4], KeySource)>| {
        if !out.iter().any(|(key, _)| *key == bytes) {
            out.push((bytes, source));
        }
    };
    push([0u8; 4], KeySource::V2Probe { label: "zero" }, &mut candidates);
    push(DEFAULT_KEY_BYTES, KeySource::Default, &mut candidates);
    push(
        [0x07, 0xb4, 0x02, 0x4a],
        KeySource::V2Probe {
            label: "legacy-07b4024a",
        },
        &mut candidates,
    );
    if let Some(sample) = samples.first() {
        let data = &sample.data;
        if data.len() >= 0x30 {
            push(
                [data[0x2c], data[0x2d], data[0x2e], data[0x2f]],
                KeySource::V2Probe { label: "header-0x2c" },
                &mut candidates,
            );
        }

        if data.len() >= 0x26 {
            let line_cipher = u32::from_le_bytes([data[0x22], data[0x23], data[0x24], data[0x25]]);
            for line in 1..=3u32 {
                push(
                    (line_cipher ^ line).to_le_bytes(),
                    KeySource::V2Probe { label: "first-line" },
                    &mut candidates,
                );
            }
        }
    }

    let mut passed: Vec<([u8; 4], KeySource)> = Vec::new();
    for (key, source) in &candidates {
        let all_ok = samples.iter().all(|sample| {
            yu_format::script::ystb::Segments::decrypt_with_table(&sample.data, key, table, b"key-probe").is_ok()
        });
        if all_ok {
            passed.push((*key, source.clone()));
        }
    }
    match passed.len() {
        1 => {
            let (bytes, source) = passed.pop().expect("length 1");
            Ok(ScriptKey { bytes, source })
        }
        0 => Err(Failure::runtime(format!(
            "V2 key bootstrap failed: all {} candidates failed the structural walk ({})",
            candidates.len(),
            candidates
                .iter()
                .map(|(key, source)| format!("{}={}", hex4(key), source.describe()))
                .collect::<Vec<_>>()
                .join(", ")
        ))),
        _ => Err(Failure::runtime(format!(
            "V2 key not unique: {} candidates passed the structural walk ({}); refusing to guess",
            passed.len(),
            passed
                .iter()
                .map(|(key, source)| format!("{}={}", hex4(key), source.describe()))
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}
