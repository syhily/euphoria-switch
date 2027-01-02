mod block;
mod frame;
mod motion;
mod picture;
mod sequence;
pub(crate) mod tables;

use crate::mpeg::bits::BitStream;
pub use crate::mpeg::video::frame::Frame;
pub use crate::mpeg::video::frame::Plane;
use crate::mpeg::video::picture::Picture;
use crate::mpeg::video::picture::PictureType;
use crate::mpeg::video::sequence::Sequence;

const START_SEQUENCE: i32 = 0xb3;

const START_SLICE_FIRST: i32 = 0x01;

const START_SLICE_LAST: i32 = 0xaf;

const START_PICTURE: i32 = 0x00;

const START_EXTENSION: i32 = 0xb5;

const START_USER_DATA: i32 = 0xb2;

const SEQUENCE_HEADER_BITS: usize = 64 + 2 * 64 * 8;

const FRAME_BUFFERS: usize = 3;

const MACROBLOCK_STUFFING: i32 = 34;

const MACROBLOCK_ESCAPE: i32 = 35;

const MACROBLOCK_ESCAPE_INCREMENT: i32 = 33;

const MACROBLOCK_INTRA: i32 = 0x01;

const MACROBLOCK_PATTERN: i32 = 0x02;

const MACROBLOCK_BACKWARD: i32 = 0x04;

const MACROBLOCK_FORWARD: i32 = 0x08;

const MACROBLOCK_QUANTIZER: i32 = 0x10;

const INTRA_BLOCK_PATTERN: i32 = 0x3f;

const BLOCKS_PER_MACROBLOCK: usize = 6;

const DC_PRECISION_SHIFT: i32 = 3 + 5;

fn clamp(n: i32) -> u8 {
    n.clamp(0, 255) as u8
}

pub(crate) struct Video {
    sequence: Sequence,
    picture: Picture,
    start_code: Option<i32>,
    time: f64,
    frames_decoded: i32,
    frame_current: usize,
    frame_forward: usize,
    frame_backward: usize,
    has_reference_frame: bool,
}

impl Video {
    pub(crate) fn new(bits: &mut impl BitStream) -> Video {
        let mut video = Video {
            sequence: Sequence::new(),
            picture: Picture::new(),
            start_code: bits.find_start_code(START_SEQUENCE),
            time: 0.0,
            frames_decoded: 0,
            frame_current: 0,
            frame_forward: 0,
            frame_backward: 0,
            has_reference_frame: false,
        };
        if video.start_code.is_some() {
            video.read_sequence_header(bits);
        }
        video
    }

    fn read_sequence_header(&mut self, bits: &mut impl BitStream) -> bool {
        if !self.sequence.read_header(bits) {
            return false;
        }
        self.frame_current = 0;
        self.frame_forward = self.sequence.frame_size;
        self.frame_backward = self.sequence.frame_size * 2;
        true
    }

    pub(crate) fn width(&self) -> i32 {
        self.sequence.width
    }

    pub(crate) fn height(&self) -> i32 {
        self.sequence.height
    }

    pub(crate) fn framerate(&self) -> f64 {
        self.sequence.framerate
    }

    pub(crate) fn resident_bytes(&self) -> usize {
        size_of::<Self>() + self.sequence.frames.len()
    }

    pub(crate) fn rewind(&mut self) {
        self.time = 0.0;
        self.frames_decoded = 0;
        self.has_reference_frame = false;
        self.start_code = None;
    }

    pub(crate) fn frame(&self, base: usize, time: f64) -> Frame<'_> {
        let luma = self.sequence.luma_len();
        let chroma = self.sequence.chroma_len();
        let plane = |start: usize, len: usize, width: i32, height: i32| Plane {
            width: width as usize,
            height: height as usize,
            data: &self.sequence.frames[start..start + len],
        };
        Frame {
            time,
            width: self.sequence.width as usize,
            height: self.sequence.height as usize,
            y: plane(base, luma, self.sequence.luma_width, self.sequence.luma_height),
            cr: plane(
                base + luma,
                chroma,
                self.sequence.chroma_width,
                self.sequence.chroma_height,
            ),
            cb: plane(
                base + luma + chroma,
                chroma,
                self.sequence.chroma_width,
                self.sequence.chroma_height,
            ),
        }
    }

    pub(crate) fn has_header(&mut self, bits: &mut impl BitStream) -> bool {
        if self.sequence.has_header {
            return true;
        }
        if self.start_code != Some(START_SEQUENCE) {
            self.start_code = bits.find_start_code(START_SEQUENCE);
        }
        self.start_code.is_some() && self.read_sequence_header(bits)
    }

    pub(crate) fn decode(&mut self, bits: &mut impl BitStream) -> Option<(usize, f64)> {
        if !self.has_header(bits) {
            return None;
        }
        let frame = loop {
            if self.start_code != Some(START_PICTURE) {
                self.start_code = bits.find_start_code(START_PICTURE);
                let flush_reference = self.has_reference_frame
                    && bits.buffer().has_ended
                    && self.picture.kind.is_some_and(PictureType::is_reference);
                if self.start_code.is_none() {
                    if flush_reference {
                        self.has_reference_frame = false;
                        break self.frame_backward;
                    }
                    return None;
                }
            }
            if !bits.has_start_code(START_PICTURE) && !bits.buffer().has_ended {
                return None;
            }
            bits.buffer().discard_read();
            self.decode_picture(bits);
            match self.picture.kind {
                Some(PictureType::Bidirectional) => break self.frame_current,
                Some(_) if self.has_reference_frame => break self.frame_forward,
                Some(_) => self.has_reference_frame = true,
                None => {}
            }
        };
        let time = self.time;
        self.frames_decoded += 1;
        self.time = f64::from(self.frames_decoded) / self.sequence.framerate;
        Some((frame, time))
    }

    fn abort_picture(&mut self) {
        self.start_code = None;
        self.picture.kind = None;
    }
}
