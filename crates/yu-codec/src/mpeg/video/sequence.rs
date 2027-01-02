use crate::mpeg::bits::BitStream;
use crate::mpeg::video::FRAME_BUFFERS;
use crate::mpeg::video::SEQUENCE_HEADER_BITS;
use crate::mpeg::video::tables::INTRA_QUANT_MATRIX;
use crate::mpeg::video::tables::NON_INTRA_QUANT_MATRIX;
use crate::mpeg::video::tables::PICTURE_RATE;
use crate::mpeg::video::tables::ZIG_ZAG;

pub(super) struct Sequence {
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) framerate: f64,
    pub(super) macroblock_columns: i32,
    pub(super) macroblock_rows: i32,
    pub(super) macroblock_count: i32,
    pub(super) luma_width: i32,
    pub(super) luma_height: i32,
    pub(super) chroma_width: i32,
    pub(super) chroma_height: i32,
    pub(super) frames: Vec<u8>,
    pub(super) frame_size: usize,
    pub(super) intra_quant_matrix: [u8; 64],
    pub(super) non_intra_quant_matrix: [u8; 64],
    pub(super) has_header: bool,
}

impl Sequence {
    pub(super) fn new() -> Sequence {
        Sequence {
            width: 0,
            height: 0,
            framerate: 0.0,
            macroblock_columns: 0,
            macroblock_rows: 0,
            macroblock_count: 0,
            luma_width: 0,
            luma_height: 0,
            chroma_width: 0,
            chroma_height: 0,
            frames: Vec::new(),
            frame_size: 0,
            intra_quant_matrix: [0; 64],
            non_intra_quant_matrix: [0; 64],
            has_header: false,
        }
    }

    pub(super) fn read_header(&mut self, bits: &mut impl BitStream) -> bool {
        if !bits.has_bits(SEQUENCE_HEADER_BITS) {
            return false;
        }
        self.width = bits.read_bits(12);
        self.height = bits.read_bits(12);
        if self.width <= 0 || self.height <= 0 {
            return false;
        }
        bits.skip(4);
        self.framerate = PICTURE_RATE[bits.read_bits(4) as usize];
        bits.skip(18 + 1 + 10 + 1);
        if bits.read_bits(1) != 0 {
            for &index in &ZIG_ZAG {
                self.intra_quant_matrix[usize::from(index)] = bits.read_bits(8) as u8;
            }
        } else {
            self.intra_quant_matrix = INTRA_QUANT_MATRIX;
        }
        if bits.read_bits(1) != 0 {
            for &index in &ZIG_ZAG {
                self.non_intra_quant_matrix[usize::from(index)] = bits.read_bits(8) as u8;
            }
        } else {
            self.non_intra_quant_matrix = NON_INTRA_QUANT_MATRIX;
        }
        self.macroblock_columns = (self.width + 15) >> 4;
        self.macroblock_rows = (self.height + 15) >> 4;
        self.macroblock_count = self.macroblock_columns * self.macroblock_rows;
        self.luma_width = self.macroblock_columns << 4;
        self.luma_height = self.macroblock_rows << 4;
        self.chroma_width = self.macroblock_columns << 3;
        self.chroma_height = self.macroblock_rows << 3;
        let luma = (self.luma_width * self.luma_height) as usize;
        let chroma = (self.chroma_width * self.chroma_height) as usize;
        self.frame_size = luma + 2 * chroma;
        self.frames = vec![0; self.frame_size * FRAME_BUFFERS + self.luma_width as usize + 1];
        self.has_header = true;
        true
    }

    pub(super) fn luma_len(&self) -> usize {
        (self.luma_width * self.luma_height) as usize
    }

    pub(super) fn chroma_len(&self) -> usize {
        (self.chroma_width * self.chroma_height) as usize
    }
}
