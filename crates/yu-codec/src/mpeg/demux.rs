mod probe;

use crate::mpeg::bits::BitStream;
use crate::mpeg::buffer::BitBuffer;

pub(crate) const PACKET_PRIVATE: i32 = 0xbd;
pub(crate) const PACKET_AUDIO_FIRST: i32 = 0xc0;
pub(crate) const PACKET_AUDIO_LAST: i32 = 0xc3;
pub(crate) const PACKET_VIDEO: i32 = 0xe0;
pub(crate) const INVALID_TIMESTAMP: f64 = -1.0;
const START_PACK: i32 = 0xba;
const START_SYSTEM: i32 = 0xbb;
const MPEG1_PACK_VERSION: i32 = 0b0010;
const PES_MPEG2_EXTENSION: i32 = 0b01;
const PES_NO_TIMESTAMP: i32 = 0b00;
const PES_PTS_ONLY: i32 = 0b10;
const PES_PTS_AND_DTS: i32 = 0b11;
const PACK_HEADER_BITS: usize = 64;
const SYSTEM_HEADER_BITS: usize = 56;
const PES_LENGTH_BITS: usize = 16 << 3;
#[derive(Clone, Copy, Default)]
pub(crate) struct Packet {
    pub(crate) stream: i32,

    pub(crate) pts: f64,

    pub(crate) len: usize,

    pub(crate) start: usize,
}
pub(crate) fn is_audio(stream: i32) -> bool {
    (PACKET_AUDIO_FIRST..=PACKET_AUDIO_LAST).contains(&stream)
}
pub(crate) struct Demux {
    buffer: BitBuffer,

    probed_file_size: usize,

    start_pts: f64,

    duration: f64,

    start_code: Option<i32>,

    has_pack_header: bool,

    has_system_header: bool,

    has_headers: bool,

    audio_streams: i32,

    video_streams: i32,

    current_packet: Packet,

    next_packet: Packet,
}
impl Demux {
    pub(crate) fn new(buffer: BitBuffer) -> Demux {
        let mut demux = Demux {
            buffer,
            probed_file_size: 0,
            start_pts: INVALID_TIMESTAMP,
            duration: INVALID_TIMESTAMP,
            start_code: None,
            has_pack_header: false,
            has_system_header: false,
            has_headers: false,
            audio_streams: 0,
            video_streams: 0,
            current_packet: Packet::default(),
            next_packet: Packet::default(),
        };
        demux.has_headers();
        demux
    }

    pub(crate) fn buffer_capacity(&self) -> usize {
        self.buffer.capacity()
    }

    pub(crate) fn has_io_error(&self) -> bool {
        self.buffer.has_io_error
    }

    pub(crate) fn has_ended(&self) -> bool {
        self.buffer.has_ended
    }

    pub(crate) fn data(&self, packet: &Packet) -> &[u8] {
        &self.buffer.bytes()[packet.start..packet.start + packet.len]
    }

    pub(crate) fn has_headers(&mut self) -> bool {
        if self.has_headers {
            return true;
        }
        if !self.has_pack_header {
            if self.start_code != Some(START_PACK) && self.buffer.find_start_code(START_PACK).is_none() {
                return false;
            }
            self.start_code = Some(START_PACK);
            if !self.buffer.has_bits(PACK_HEADER_BITS) {
                return false;
            }
            self.start_code = None;
            if self.buffer.read_bits(4) != MPEG1_PACK_VERSION {
                return false;
            }
            self.read_timestamp();
            self.buffer.skip(1 + 22 + 1);
            self.has_pack_header = true;
        }
        if !self.has_system_header {
            if self.start_code != Some(START_SYSTEM) && self.buffer.find_start_code(START_SYSTEM).is_none() {
                return false;
            }
            self.start_code = Some(START_SYSTEM);
            if !self.buffer.has_bits(SYSTEM_HEADER_BITS) {
                return false;
            }
            self.start_code = None;
            self.buffer.skip(16 + 24);
            self.audio_streams = self.buffer.read_bits(6);
            self.buffer.skip(5);
            self.video_streams = self.buffer.read_bits(5);
            self.has_system_header = true;
        }
        self.has_headers = true;
        true
    }

    pub(crate) fn num_video_streams(&mut self) -> i32 {
        if self.has_headers() { self.video_streams } else { 0 }
    }

    pub(crate) fn num_audio_streams(&mut self) -> i32 {
        if self.has_headers() { self.audio_streams } else { 0 }
    }

    pub(crate) fn rewind(&mut self) {
        self.buffer.rewind();
        self.reset_packets();
    }

    fn reset_packets(&mut self) {
        self.current_packet.len = 0;
        self.next_packet.len = 0;
        self.start_code = None;
    }

    pub(super) fn seek_to(&mut self, position: usize) {
        self.buffer.seek(position);
        self.reset_packets();
    }

    pub(crate) fn decode(&mut self) -> Option<Packet> {
        if !self.has_headers() {
            return None;
        }
        if self.current_packet.len != 0 {
            let bits_till_next_packet = self.current_packet.len << 3;
            if !self.buffer.has_bits(bits_till_next_packet) {
                return None;
            }
            self.buffer.skip(bits_till_next_packet);
            self.current_packet.len = 0;
        }
        if self.next_packet.len != 0 {
            return self.get_packet();
        }
        if let Some(code) = self.start_code {
            return self.read_packet_header(code);
        }
        loop {
            let code = self.buffer.next_start_code()?;
            if code == PACKET_VIDEO || code == PACKET_PRIVATE || is_audio(code) {
                self.start_code = Some(code);
                return self.read_packet_header(code);
            }
        }
    }

    fn read_timestamp(&mut self) -> f64 {
        let mut clock = (self.buffer.read_bits(3) << 30) as i64;
        self.buffer.skip(1);
        clock |= (self.buffer.read_bits(15) << 15) as i64;
        self.buffer.skip(1);
        clock |= self.buffer.read_bits(15) as i64;
        self.buffer.skip(1);
        clock as f64 / 90_000.0
    }

    fn read_packet_header(&mut self, stream: i32) -> Option<Packet> {
        if !self.buffer.has_bits(PES_LENGTH_BITS) {
            return None;
        }
        self.start_code = None;
        self.next_packet.stream = stream;
        self.next_packet.pts = INVALID_TIMESTAMP;
        let mut len = self.buffer.read_bits(16) as usize;
        len = len.saturating_sub(self.buffer.skip_bytes(0xff));
        if self.buffer.read_bits(2) == PES_MPEG2_EXTENSION {
            self.buffer.skip(16);
            len = len.saturating_sub(2);
        }
        match self.buffer.read_bits(2) {
            PES_PTS_AND_DTS => {
                self.next_packet.pts = self.read_timestamp();
                self.buffer.skip(40);
                len = len.saturating_sub(10);
            }
            PES_PTS_ONLY => {
                self.next_packet.pts = self.read_timestamp();
                len = len.saturating_sub(5);
            }
            PES_NO_TIMESTAMP => {
                self.buffer.skip(4);
                len = len.saturating_sub(1);
            }
            _ => return None,
        }
        self.next_packet.len = len;
        self.get_packet()
    }

    fn get_packet(&mut self) -> Option<Packet> {
        if !self.buffer.has_bits(self.next_packet.len << 3) {
            return None;
        }
        self.current_packet = Packet {
            stream: self.next_packet.stream,
            pts: self.next_packet.pts,
            len: self.next_packet.len,
            start: self.buffer.byte_position(),
        };
        self.next_packet.len = 0;
        Some(self.current_packet)
    }
}
