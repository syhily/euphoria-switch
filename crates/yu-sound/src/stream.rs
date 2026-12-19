#[derive(Default)]
pub(crate) struct StreamCountersSnapshot {
    pub(crate) decode_us: u64,
    pub(crate) decoded_frames: u64,
    pub(crate) seeks: u64,
    pub(crate) seek_us: u64,
    pub(crate) slow_seeks: u64,
    pub(crate) underruns: u64,
    pub(crate) decode_errors: u64,
}

mod buffer;
mod seek;
mod window;

pub struct Stream {
    pub(crate) name: Vec<u8>,
    pub(crate) channels: u16,
    pub(crate) bits: u16,
    pub(crate) sample_rate: u32,
    pub(crate) codec: Codec,
    pub(crate) total_frames: u64,
    pub(crate) total_ms: i64,
    pub(crate) kind: Kind,

    pub(crate) window: Vec<i16>,

    pub(crate) window_read: usize,
    pub(crate) window_start: u64,
    pub(crate) eof: bool,
    pub(crate) pending_seek: Option<u64>,
    pub(crate) error: Option<Diag>,

    pub(crate) underrun_note: Option<String>,

    pub(crate) underrun_reported: bool,
    pub(crate) counters: Arc<StreamCounters>,
}

impl Stream {
    pub fn ogg(name: Vec<u8>, bytes: Vec<u8>, meta: &AudioMeta, counters: Arc<StreamCounters>) -> Result<Self, Diag> {
        let bytes: Arc<[u8]> = Arc::from(bytes.into_boxed_slice());
        let kind = if crate::meta::ogg_is_opus(&bytes) {
            let reader = Box::new(OggOpusReader::new(Cursor::new(Arc::clone(&bytes))).map_err(|e| {
                error::recoverable(
                    code::DECODE_FAILED,
                    format!("Ogg Opus header parse failed ({}): {e}", display(&name)),
                )
            })?);
            let head = reader.head().clone();
            let channels = usize::from(head.channel_count);
            let decoder = Box::new(head.decoder(48_000).map_err(|e| {
                error::recoverable(
                    code::DECODE_FAILED,
                    format!("Ogg Opus decoder init failed ({}): {e}", display(&name)),
                )
            })?);
            let trim = Trim::new(&head, 48_000, channels).map_err(|e| {
                error::recoverable(
                    code::DECODE_FAILED,
                    format!("Ogg Opus pre-skip parse failed ({}): {e}", display(&name)),
                )
            })?;
            Kind::Opus {
                reader,
                head,
                decoder,
                trim,
                packet: OggPacket::new(Vec::new(), -1, false),
                block: vec![0i16; opus_pure::MAX_PACKET_SAMPLES * channels],
            }
        } else {
            let reader = Box::new(
                lewton::inside_ogg::OggStreamReader::new(Cursor::new(Arc::clone(&bytes))).map_err(|e| {
                    error::recoverable(
                        code::DECODE_FAILED,
                        format!("OGG header parse failed ({}): {e}", display(&name)),
                    )
                })?,
            );
            Kind::Ogg { bytes, reader }
        };
        Ok(Self {
            name,
            channels: meta.channels,
            bits: meta.bits,
            sample_rate: meta.sample_rate,
            codec: meta.codec,
            total_frames: meta.total_frames.unwrap_or(0),
            total_ms: meta.total_ms().unwrap_or(0),
            kind,
            window: Vec::new(),
            window_read: 0,
            window_start: 0,
            eof: false,
            pending_seek: None,
            error: None,
            underrun_note: None,
            underrun_reported: false,
            counters,
        })
    }

    pub fn pcm(name: Vec<u8>, pcm: Arc<Pcm>, counters: Arc<StreamCounters>) -> Self {
        let channels = pcm.channels;
        let bits = pcm.bits;
        let sample_rate = pcm.sample_rate;
        let codec = pcm.codec;
        let total_ms = pcm.total_ms();
        let total_frames = pcm.frames();
        Self {
            name,
            channels,
            bits,
            sample_rate,
            codec,
            total_frames,
            total_ms,
            kind: Kind::Pcm(pcm),
            window: Vec::new(),
            window_read: 0,
            window_start: 0,
            eof: false,
            pending_seek: None,
            error: None,
            underrun_note: None,
            underrun_reported: false,
            counters,
        }
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    pub fn bits(&self) -> u16 {
        self.bits
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn codec(&self) -> Codec {
        self.codec
    }

    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    pub fn total_ms(&self) -> i64 {
        self.total_ms
    }

    pub fn take_error(&mut self) -> Option<Diag> {
        self.error.take()
    }

    pub(crate) fn rebind_counters(&mut self, counters: Arc<StreamCounters>) {
        self.counters = counters;
    }
}

use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use opus_pure::OggOpusReader;
use opus_pure::OggPacket;
use opus_pure::OpusDecoder;
use opus_pure::OpusHead;
use opus_pure::Trim;
use yu_diag::Diag;

use crate::decode::Codec;
use crate::decode::Pcm;
use crate::error::code;
use crate::error::{self};
use crate::meta::AudioMeta;

pub const LEAD_MS: i64 = 1500;

#[derive(Default)]
pub struct StreamCounters {
    decode_us: AtomicU64,
    decoded_frames: AtomicU64,
    seeks: AtomicU64,
    seek_us: AtomicU64,
    slow_seeks: AtomicU64,
    underruns: AtomicU64,
    errors: AtomicU64,
}

impl StreamCounters {
    fn add_us(&self, us: u64) {
        self.decode_us.fetch_add(us, Ordering::Relaxed);
    }

    pub(crate) fn add_us_direct(&self, us: u64) {
        self.decode_us.fetch_add(us, Ordering::Relaxed);
    }

    fn add_frames(&self, frames: u64) {
        self.decoded_frames.fetch_add(frames, Ordering::Relaxed);
    }

    fn add_seek(&self, us: u64) {
        self.seeks.fetch_add(1, Ordering::Relaxed);
        self.seek_us.fetch_add(us, Ordering::Relaxed);
        if us > 2_000 {
            self.slow_seeks.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn add_underrun(&self) {
        self.underruns.fetch_add(1, Ordering::Relaxed);
    }

    fn add_error(&self) {
        self.errors.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn take(&self) -> StreamCountersSnapshot {
        StreamCountersSnapshot {
            decode_us: self.decode_us.swap(0, Ordering::Relaxed),
            decoded_frames: self.decoded_frames.swap(0, Ordering::Relaxed),
            seeks: self.seeks.swap(0, Ordering::Relaxed),
            seek_us: self.seek_us.swap(0, Ordering::Relaxed),
            slow_seeks: self.slow_seeks.swap(0, Ordering::Relaxed),
            underruns: self.underruns.swap(0, Ordering::Relaxed),
            decode_errors: self.errors.swap(0, Ordering::Relaxed),
        }
    }
}

pub enum Kind {
    Ogg {
        bytes: Arc<[u8]>,
        reader: Box<lewton::inside_ogg::OggStreamReader<Cursor<Arc<[u8]>>>>,
    },

    Opus {
        reader: Box<OggOpusReader<Cursor<Arc<[u8]>>>>,
        head: OpusHead,
        decoder: Box<OpusDecoder>,
        trim: Trim,

        packet: OggPacket,

        block: Vec<i16>,
    },

    Pcm(Arc<Pcm>),
}

impl std::fmt::Debug for Stream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stream")
            .field("name", &String::from_utf8_lossy(&self.name))
            .field("channels", &self.channels)
            .field("sample_rate", &self.sample_rate)
            .field("total_ms", &self.total_ms)
            .field("window_frames", &self.window_frames())
            .field("eof", &self.eof)
            .finish()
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
