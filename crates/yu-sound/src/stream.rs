mod stream_group;
pub use stream_group::Stream;

use std::io::Cursor;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use opus_pure::{OggOpusReader, OggPacket, OpusDecoder, OpusHead, Trim};
use yu_diag::Diag;

use crate::decode::{Codec, Pcm};
use crate::error::{self, code};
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

    pub(crate) fn take(&self) -> (u64, u64, u64, u64, u64, u64, u64) {
        (
            self.decode_us.swap(0, Ordering::Relaxed),
            self.decoded_frames.swap(0, Ordering::Relaxed),
            self.seeks.swap(0, Ordering::Relaxed),
            self.seek_us.swap(0, Ordering::Relaxed),
            self.slow_seeks.swap(0, Ordering::Relaxed),
            self.underruns.swap(0, Ordering::Relaxed),
            self.errors.swap(0, Ordering::Relaxed),
        )
    }
}

pub enum Kind {
    Ogg {
        bytes: Arc<[u8]>,
        reader: lewton::inside_ogg::OggStreamReader<Cursor<Arc<[u8]>>>,
    },

    Opus {
        reader: OggOpusReader<Cursor<Arc<[u8]>>>,
        head: OpusHead,
        decoder: OpusDecoder,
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
