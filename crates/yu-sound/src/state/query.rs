use yu_diag::Diag;
use yu_model::value::Value;

use crate::decode::Codec;
use crate::error;
use crate::error::code;
use crate::state::PlayState;
use crate::state::QUERY_FIELDS_IN_ORDER;
use crate::state::SoundState;
use crate::state::display;
use crate::state::layer::FileType;
use crate::state::layer::Layer;
use crate::state::layer::QueryField;
use crate::state::layer::pcm_data_sample_inner;

#[derive(Clone, Debug)]
pub struct SoundMeta {
    pub(super) file_type: FileType,
    pub(super) codec: Codec,
    pub(super) channels: u16,
    pub(super) bits: u16,
    pub(super) sample_rate: u32,
}

#[derive(Clone, Debug)]
pub struct SoundSnapshot {
    pub id: Vec<u8>,
    pub file: Vec<u8>,
    pub state: PlayState,
    pub time_ms: i64,
    pub total_ms: i64,
    pub loop_setting: i64,
    pub loop_count: i64,
    pub volume: i64,

    pub effective_volume: i64,
    pub pan: i64,
    pub pitch: i64,
    pub enabled: bool,
    pub paused: bool,
    pub container: bool,
}

impl SoundState {
    pub fn snapshot(&self) -> Vec<SoundSnapshot> {
        self.layers
            .iter()
            .map(|(id, l)| SoundSnapshot {
                id: id.clone(),
                file: l.file_arg.clone(),
                state: l.state,
                time_ms: l.position_ms,
                total_ms: l.total_ms,
                loop_setting: l.loop_setting,
                loop_count: l.loop_count,
                volume: l.volume_current,
                effective_volume: self.effective_for_key(id),
                pan: l.pan,
                pitch: l.pitch,
                enabled: l.enabled,
                paused: l.paused,
                container: l.container,
            })
            .collect()
    }

    pub fn query(&mut self, id: &[u8], fields: &[QueryField]) -> Result<Value, Diag> {
        if fields.is_empty() {
            return Err(error::recoverable(
                code::ARG_MISSING,
                "SOUNDINFO missing the query field",
            ));
        }

        let mut requested = [false; QUERY_FIELDS_IN_ORDER.len()];
        for field in fields {
            requested[usize::from(field.order())] = true;
        }

        let mut effective = [false; QUERY_FIELDS_IN_ORDER.len()];
        let effective_count;
        if let Some(first) = (0..=6).find(|&index| requested[index]) {
            effective[first] = true;
            effective_count = 1;
        } else {
            effective = requested;
            effective_count = requested.iter().filter(|&&on| on).count();
        }
        if effective_count > 1 {
            self.report(error::info(
                code::QUERY_MULTI,
                "SOUNDINFO with several fields at once (no short-circuit field): LET is written per field in engine check order; the last one wins",
            ));
        }
        let has_file = requested[usize::from(QueryField::File.order())];

        let Some(norm) = crate::path::normalize(id) else {
            self.report(error::recoverable(
                code::LAYER_INVALID_ID,
                format!(
                    "SOUNDINFO[ID] contains spaces and path characters: official normalization returns -1 ({})",
                    display(id)
                ),
            ));
            return Ok(if has_file {
                Value::Str(Vec::new())
            } else {
                Value::Int(0)
            });
        };
        let Some(layer) = self.layers.get(&norm.key) else {
            return Ok(if has_file {
                Value::Str(Vec::new())
            } else {
                Value::Int(0)
            });
        };
        let mut value: Option<Value> = None;

        let mut query_decode_us = 0u64;
        for (index, &on) in effective.iter().enumerate() {
            if !on {
                continue;
            }
            let field = QUERY_FIELDS_IN_ORDER[index];
            value = Some(match field {
                QueryField::Exist => Value::Int(i64::from(layer.file_type() != FileType::None)),
                QueryField::E => Value::Int(i64::from(layer.enabled)),
                QueryField::Play => Value::Int(i64::from(layer.state.audible())),
                QueryField::Pause => Value::Int(i64::from(layer.paused)),
                QueryField::Volume => Value::Int(layer.volume_current),
                QueryField::Pan => Value::Int(layer.pan),
                QueryField::Pitch => Value::Int(layer.pitch),
                QueryField::FileType => Value::Int(layer.file_type().value()),
                QueryField::File => Value::Str(layer.file_arg.clone()),
                QueryField::Start => Value::Int(layer.start_ms),
                QueryField::Restart => Value::Int(layer.restart_ms),
                QueryField::End => Value::Int(layer.end_ms),
                QueryField::Loop => Value::Int(layer.loop_setting),
                QueryField::LoopCount => Value::Int(layer.loop_count),
                QueryField::Time => Value::Int(layer.position_ms),
                QueryField::TotalTime => Value::Int(layer.total_ms),
                QueryField::Channel => Value::Int(layer.meta.as_ref().map(|m| i64::from(m.channels)).unwrap_or(0)),
                QueryField::Bit => Value::Int(layer.meta.as_ref().map(|m| i64::from(m.bits)).unwrap_or(0)),
                QueryField::Sampling => Value::Int(layer.meta.as_ref().map(|m| i64::from(m.sample_rate)).unwrap_or(0)),
                QueryField::DataLeft | QueryField::DataRight => {
                    let (v, us) = pcm_data_sample(layer, field == QueryField::DataRight);
                    query_decode_us = query_decode_us.saturating_add(us);
                    Value::Int(v)
                }
                QueryField::Codec => Value::Int(layer.meta.as_ref().map(|m| m.codec.value()).unwrap_or(0)),
            });
        }
        self.tick_decode_us = self.tick_decode_us.saturating_add(query_decode_us);
        match value {
            Some(v) => Ok(v),
            None => Ok(Value::Int(0)),
        }
    }
}

fn pcm_data_sample(layer: &Layer, right: bool) -> (i64, u64) {
    let started = std::time::Instant::now();
    let value = pcm_data_sample_inner(layer, right);
    (value, u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX))
}
