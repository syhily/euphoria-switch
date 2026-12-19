mod sound_state;
pub use sound_state::SoundState;

mod layer;
pub use layer::FileType;
pub use layer::Layer;
pub use layer::QueryField;
use layer::advance_layer;
use layer::pcm_data_sample_inner;
use layer::start_play;
use layer::stop_play;
mod prewarm;
pub use prewarm::PrewarmedStream;
mod advance;
mod clock;
mod diagnostics;
mod load_file;
mod loading;
mod movie_audio;
mod prefetch;
mod query;

use std::cell::RefCell;
use std::cell::RefMut;
use std::collections::BTreeMap;
use std::sync::Arc;

use yu_diag::Diag;
use yu_model::value::Value;

use crate::decode::Codec;
use crate::decode::Pcm;
use crate::decode::decode;
use crate::error::code;
use crate::error::{self};
use crate::loader::SoundLoader;
use crate::meta;
use crate::stream::LEAD_MS;
use crate::stream::Stream;
use crate::stream::StreamCounters;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayState {
    Stopped = 0,
    Loaded = 1,
    Playing = 2,
    Steady = 3,
    FadingOut = 4,
}

impl PlayState {
    pub const fn audible(self) -> bool {
        matches!(self, PlayState::Playing | PlayState::Steady | PlayState::FadingOut)
    }
}

#[derive(Clone, Debug)]
pub struct Fade {
    active: bool,
    start_ms: i64,
    duration_ms: i64,
    from: i64,
    to: i64,
}

impl Fade {
    const fn none() -> Self {
        Self {
            active: false,
            start_ms: 0,
            duration_ms: 0,
            from: 0,
            to: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SoundMeta {
    file_type: FileType,
    codec: Codec,
    channels: u16,
    bits: u16,
    sample_rate: u32,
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

#[derive(Clone, Debug, Default)]
pub struct SoundCommand {
    pub id: Vec<u8>,

    pub file: Option<Vec<u8>>,

    pub file_present: bool,
    pub e: Option<i64>,
    pub play: Option<i64>,
    pub pause: Option<i64>,
    pub fade: Option<i64>,
    pub start: Option<i64>,
    pub restart: Option<i64>,
    pub end: Option<i64>,
    pub loop_: Option<i64>,
    pub volume: Option<i64>,
    pub pan: Option<i64>,
    pub pitch: Option<i64>,
}

pub const QUERY_FIELDS_IN_ORDER: [QueryField; 22] = [
    QueryField::Exist,
    QueryField::E,
    QueryField::Play,
    QueryField::Pause,
    QueryField::Volume,
    QueryField::Pan,
    QueryField::Pitch,
    QueryField::FileType,
    QueryField::File,
    QueryField::Start,
    QueryField::Restart,
    QueryField::End,
    QueryField::Loop,
    QueryField::LoopCount,
    QueryField::Time,
    QueryField::TotalTime,
    QueryField::Channel,
    QueryField::Bit,
    QueryField::Sampling,
    QueryField::DataLeft,
    QueryField::DataRight,
    QueryField::Codec,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DecodeStats {
    pub full_decodes: u64,

    pub decode_us: u64,

    pub tick_decode_us: u64,

    pub decoded_frames: u64,

    pub seeks: u64,
    pub seek_us: u64,

    pub slow_seeks: u64,

    pub underruns: u64,

    pub decode_errors: u64,
}

const DIAG_CAP: usize = 4096;

const PCM_CACHE_CAP: usize = 96 * 1024 * 1024;

const RESOLVE_CACHE_CAP: usize = 4096;

const PREWARMED_STREAM_CAP: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    NotFound,

    Loaded,
}

fn release_layer(layers: &mut BTreeMap<Vec<u8>, Layer>, key: &[u8]) {
    let Some(layer) = layers.get_mut(key) else {
        return;
    };
    if layer.state == PlayState::Stopped {
        return;
    }
    layer.file_arg.clear();
    layer.resolved.clear();
    layer.stream.replace(None);
    layer.start_ms = 0;
    layer.restart_ms = 0;
    layer.fade = Fade::none();
    layer.state = PlayState::Stopped;
}

fn reset_for_load(layer: &mut Layer) {
    layer.pan = 256;
    layer.pitch = 256;
    layer.start_ms = 0;
    layer.restart_ms = 0;
    layer.end_ms = 0;
    layer.set_position(0);
    layer.delay_ms = 0.0;
    layer.fade = Fade::none();
}

fn install_stream(layer: &mut Layer, stream: Stream) {
    layer.meta = Some(SoundMeta {
        file_type: match stream.codec() {
            Codec::Ogg => FileType::Ogg,
            Codec::Wav | Codec::Acm => FileType::Wav,
        },
        codec: stream.codec(),
        channels: stream.channels(),
        bits: stream.bits(),
        sample_rate: stream.sample_rate(),
    });
    layer.total_ms = stream.total_ms();
    layer.end_ms = layer.total_ms;
    layer.set_position(0);
    layer.state = PlayState::Loaded;
    layer.stream.replace(Some(Box::new(stream)));
}

fn fail_load(layer: &mut Layer, prev: (Option<SoundMeta>, i64)) {
    layer.meta = prev.0;
    layer.total_ms = prev.1;
    layer.stream.replace(None);
    layer.end_ms = 0;
    layer.set_position(0);
    layer.state = PlayState::Stopped;
}

fn div_round(num: i64, den: i64) -> i64 {
    if den == 0 {
        return 0;
    }
    if num >= 0 {
        (num + den / 2) / den
    } else {
        -((-num + den / 2) / den)
    }
}

fn pcm_data_sample(layer: &Layer, right: bool) -> (i64, u64) {
    let started = std::time::Instant::now();
    let value = pcm_data_sample_inner(layer, right);
    (value, u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX))
}

pub fn normalize_name(file: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(file.len());
    let mut i = 0;
    while i < file.len() {
        let step = yu_model::cp932_text::char_len_at(file, i);
        if step == 2 {
            out.extend_from_slice(&file[i..i + step]);
            i += step;
            continue;
        }
        let b = file[i];
        out.push(match b {
            b'\\' => b'/',
            b'A'..=b'Z' => b + 0x20,
            other => other,
        });
        i += 1;
    }
    out
}

fn ends_with_ascii_ci(name: &[u8], suffix: &[u8]) -> bool {
    name.len() >= suffix.len() && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

pub fn probe_names(file: &[u8]) -> Vec<Vec<u8>> {
    let mut out = vec![file.to_vec()];
    if !(ends_with_ascii_ci(file, b".ogg") || ends_with_ascii_ci(file, b".wav") || ends_with_ascii_ci(file, b".opus")) {
        let mut ogg = file.to_vec();
        ogg.extend_from_slice(b".ogg");
        out.push(ogg);
        let mut wav = file.to_vec();
        wav.extend_from_slice(b".wav");
        out.push(wav);
    }
    out
}

pub fn probe_names_opus(file: &[u8]) -> Vec<Vec<u8>> {
    let mut out = vec![file.to_vec()];
    if !(ends_with_ascii_ci(file, b".ogg") || ends_with_ascii_ci(file, b".wav") || ends_with_ascii_ci(file, b".opus")) {
        for ext in [b".wav".as_slice(), b".ogg", b".opus"] {
            let mut name = file.to_vec();
            name.extend_from_slice(ext);
            out.push(name);
        }
    }
    out
}

fn load_candidates(file: &[u8], opus: bool) -> Vec<Vec<u8>> {
    let file = normalize_name(file);
    if opus {
        probe_names_opus(&file)
    } else {
        probe_names(&file)
    }
}

fn prefetch_stream(layer: &Layer, position_ms: i64) -> u64 {
    let started = std::time::Instant::now();
    if let Some(stream) = layer.stream.borrow_mut().as_mut() {
        stream.prefetch(position_ms, LEAD_MS);
    }
    u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX)
}

fn normalize_start(value: i64, total_ms: i64) -> i64 {
    if value < 0 {
        value
    } else if value >= total_ms {
        0
    } else {
        value
    }
}

fn display(bytes: &[u8]) -> String {
    let mut s = String::new();
    for &b in bytes {
        if (0x20..0x7f).contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("\\x{b:02x}"));
        }
    }
    s
}
