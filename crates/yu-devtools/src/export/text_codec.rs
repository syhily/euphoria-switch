use yu_engine::Failure;
use yu_format::codec::auto;
use yu_format::script::yscm;
use yu_format::script::ystb;
use yu_vfs::DataSource;

use crate::export::AUTO_SAMPLE_BYTES;
use crate::export::AUTO_SAMPLE_SCRIPTS;
use crate::export::ExportOptions;
use crate::export::ExportReport;
use crate::export::TextCodecChoice;
use crate::export::TextCodecDecision;
use crate::export::is_text_sample;
use crate::export::read_optional;
use crate::export::samples_have_text;
use crate::export::scenarios::group_literal_bytes;
use crate::export::scenarios::looks_binary;
use crate::export::scenarios::scenario_text_samples;
use crate::export::word_payload;

pub(super) fn resolve_text_codec(
    source: &dyn DataSource,
    scripts: &[u32],
    table: &yscm::CommandTable,
    key: &[u8; 4],
    options: &ExportOptions,
    report: &mut ExportReport,
) -> Result<TextCodecDecision, Failure> {
    if let TextCodecChoice::Fixed(codec) = options.text_codec {
        return Ok((codec, "cli".into(), None));
    }
    if let Some(codec) = options.text_profile.as_ref().and_then(|profile| profile.codec) {
        return Ok((codec, "profile".into(), None));
    }
    let origin = b"yu-cli export codec";
    let mut samples: Vec<Vec<u8>> = Vec::new();
    let mut bytes = 0usize;

    for sid in scripts.iter().take(AUTO_SAMPLE_SCRIPTS) {
        let name = format!("ysbin/yst{sid:05}.ybn");
        let Ok(Some(data)) = read_optional(source, &name) else {
            continue;
        };
        let Ok(segs) = ystb::Segments::decrypt(&data, key, origin) else {
            continue;
        };
        let Ok(script) = ystb::decode(&segs, *sid, table, yu_format::Codec::Cp932, origin) else {
            continue;
        };
        for group in &script.groups {
            if group.command.as_ref() != "WORD" {
                continue;
            }
            let Some(payload) = word_payload(group, &segs.args_data) else {
                continue;
            };
            if !is_text_sample(payload) {
                continue;
            }
            samples.push(payload.to_vec());
            bytes += payload.len();
            if bytes >= AUTO_SAMPLE_BYTES {
                break;
            }
        }
        if bytes >= AUTO_SAMPLE_BYTES {
            break;
        }
    }

    if !samples_have_text(&samples) {
        for sample in scenario_text_samples(source)? {
            bytes += sample.len();
            samples.push(sample);
            if bytes >= AUTO_SAMPLE_BYTES {
                break;
            }
        }
    }

    if !samples_have_text(&samples) {
        'scripts: for sid in scripts.iter().take(128) {
            let name = format!("ysbin/yst{sid:05}.ybn");
            let Ok(Some(data)) = read_optional(source, &name) else {
                continue;
            };
            let Ok(segs) = ystb::Segments::decrypt(&data, key, origin) else {
                continue;
            };
            let Ok(script) = ystb::decode(&segs, *sid, table, yu_format::Codec::Cp932, origin) else {
                continue;
            };
            for group in &script.groups {
                for (_, _, literal) in group_literal_bytes(group, &segs.args_data, yu_format::Codec::Cp932) {
                    if looks_binary(literal) || !is_text_sample(literal) {
                        continue;
                    }
                    samples.push(literal.to_vec());
                    bytes += literal.len();
                    if bytes >= AUTO_SAMPLE_BYTES {
                        break 'scripts;
                    }
                }
            }
        }
    }

    if samples.is_empty() {
        report
            .warnings
            .push("codec.auto.no_samples: no usable text samples; falling back to CP932".into());
        return Ok((yu_format::Codec::Cp932, "default".into(), None));
    }
    let refs: Vec<&[u8]> = samples.iter().map(Vec::as_slice).collect();
    let detection = auto::detect(&refs);
    let mut codec = detection.codec;

    let kana_ratio = detection.cp932.kana as f64 / detection.cp932.total_bytes.max(1) as f64;
    if codec != yu_format::Codec::Cp932 && codec != yu_format::Codec::Utf8 && kana_ratio >= 0.10 {
        codec = yu_format::Codec::Cp932;
    }
    Ok((
        codec,
        "auto".into(),
        Some((detection.cp932.points, detection.gbk.points)),
    ))
}
