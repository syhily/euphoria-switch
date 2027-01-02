use crate::mpeg::bits::BitStream;
use crate::mpeg::bits::VlcNode;
use crate::mpeg::video::BLOCKS_PER_MACROBLOCK;
use crate::mpeg::video::INTRA_BLOCK_PATTERN;
use crate::mpeg::video::MACROBLOCK_BACKWARD;
use crate::mpeg::video::MACROBLOCK_ESCAPE;
use crate::mpeg::video::MACROBLOCK_ESCAPE_INCREMENT;
use crate::mpeg::video::MACROBLOCK_FORWARD;
use crate::mpeg::video::MACROBLOCK_INTRA;
use crate::mpeg::video::MACROBLOCK_PATTERN;
use crate::mpeg::video::MACROBLOCK_QUANTIZER;
use crate::mpeg::video::MACROBLOCK_STUFFING;
use crate::mpeg::video::START_EXTENSION;
use crate::mpeg::video::START_SLICE_FIRST;
use crate::mpeg::video::START_SLICE_LAST;
use crate::mpeg::video::START_USER_DATA;
use crate::mpeg::video::Video;
use crate::mpeg::video::tables::CODE_BLOCK_PATTERN;
use crate::mpeg::video::tables::MACROBLOCK_ADDRESS_INCREMENT;
use crate::mpeg::video::tables::MACROBLOCK_TYPE_B;
use crate::mpeg::video::tables::MACROBLOCK_TYPE_INTRA;
use crate::mpeg::video::tables::MACROBLOCK_TYPE_PREDICTIVE;

#[derive(Clone, Copy, Default)]
pub(super) struct Motion {
    pub(super) full_pixel: bool,
    pub(super) is_set: bool,
    pub(super) range: i32,
    pub(super) horizontal: i32,
    pub(super) vertical: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PictureType {
    Intra = 1,
    Predictive = 2,
    Bidirectional = 3,
}

impl PictureType {
    pub(super) fn from_code(code: i32) -> Option<Self> {
        match code {
            1 => Some(Self::Intra),
            2 => Some(Self::Predictive),
            3 => Some(Self::Bidirectional),
            _ => None,
        }
    }

    pub(super) fn is_reference(self) -> bool {
        matches!(self, Self::Intra | Self::Predictive)
    }

    pub(super) fn macroblock_table(self) -> &'static [VlcNode] {
        match self {
            Self::Intra => &MACROBLOCK_TYPE_INTRA,
            Self::Predictive => &MACROBLOCK_TYPE_PREDICTIVE,
            Self::Bidirectional => &MACROBLOCK_TYPE_B,
        }
    }
}

pub(super) struct Picture {
    pub(super) kind: Option<PictureType>,
    pub(super) forward: Motion,
    pub(super) backward: Motion,
    pub(super) quantizer_scale: i32,
    pub(super) slice_begin: bool,
    pub(super) macroblock_address: i32,
    pub(super) macroblock_row: i32,
    pub(super) macroblock_column: i32,
    pub(super) macroblock_type: i32,
    pub(super) intra: bool,
    pub(super) dc_predictor: [i32; 3],
    pub(super) block: [i32; 64],
}

impl Picture {
    pub(super) fn new() -> Picture {
        Picture {
            kind: None,
            forward: Motion::default(),
            backward: Motion::default(),
            quantizer_scale: 0,
            slice_begin: false,
            macroblock_address: 0,
            macroblock_row: 0,
            macroblock_column: 0,
            macroblock_type: 0,
            intra: false,
            dc_predictor: [0; 3],
            block: [0; 64],
        }
    }

    pub(super) fn reset_motion(&mut self) {
        self.forward.horizontal = 0;
        self.forward.vertical = 0;
        self.backward.horizontal = 0;
        self.backward.vertical = 0;
    }
}

impl Video {
    pub(super) fn decode_picture(&mut self, bits: &mut impl BitStream) {
        bits.skip(10);
        let Some(kind) = PictureType::from_code(bits.read_bits(3)) else {
            self.abort_picture();
            return;
        };
        self.picture.kind = Some(kind);
        bits.skip(16);
        if matches!(kind, PictureType::Predictive | PictureType::Bidirectional) {
            self.picture.forward.full_pixel = bits.read_bits(1) != 0;
            let forward_code = bits.read_bits(3);
            if forward_code == 0 {
                self.abort_picture();
                return;
            }
            self.picture.forward.range = forward_code - 1;
        }
        if kind == PictureType::Bidirectional {
            self.picture.backward.full_pixel = bits.read_bits(1) != 0;
            let backward_code = bits.read_bits(3);
            if backward_code == 0 {
                self.abort_picture();
                return;
            }
            self.picture.backward.range = backward_code - 1;
        }
        let reference = kind.is_reference();
        let displaced = self.frame_forward;
        if reference {
            self.frame_forward = self.frame_backward;
        }
        loop {
            self.start_code = bits.next_start_code();
            if self.start_code != Some(START_EXTENSION) && self.start_code != Some(START_USER_DATA) {
                break;
            }
        }
        while let Some(slice) = self.start_code
            && (START_SLICE_FIRST..=START_SLICE_LAST).contains(&slice)
        {
            self.decode_slice(bits, slice);
            if self.picture.macroblock_address >= self.sequence.macroblock_count - 1 {
                break;
            }
            self.start_code = bits.next_start_code();
        }
        if reference {
            self.frame_backward = self.frame_current;
            self.frame_current = displaced;
        }
    }

    fn decode_slice(&mut self, bits: &mut impl BitStream, slice: i32) {
        self.picture.slice_begin = true;
        self.picture.macroblock_address = (slice - 1) * self.sequence.macroblock_columns - 1;
        self.picture.reset_motion();
        self.picture.dc_predictor = [128; 3];
        self.picture.quantizer_scale = bits.read_bits(5);
        while bits.read_bits(1) != 0 {
            bits.skip(8);
        }
        loop {
            self.decode_macroblock(bits);
            let more = self.picture.macroblock_address < self.sequence.macroblock_count - 1;
            if !(more && bits.peek_non_zero(23)) {
                break;
            }
        }
    }

    fn decode_macroblock(&mut self, bits: &mut impl BitStream) {
        let mut increment = 0;
        let mut code = i32::from(bits.read_vlc(&MACROBLOCK_ADDRESS_INCREMENT));
        while code == MACROBLOCK_STUFFING {
            code = i32::from(bits.read_vlc(&MACROBLOCK_ADDRESS_INCREMENT));
        }
        while code == MACROBLOCK_ESCAPE {
            increment += MACROBLOCK_ESCAPE_INCREMENT;
            code = i32::from(bits.read_vlc(&MACROBLOCK_ADDRESS_INCREMENT));
        }
        increment += code;

        if self.picture.slice_begin {
            self.picture.slice_begin = false;
            self.picture.macroblock_address += increment;
        } else {
            if self.picture.macroblock_address + increment >= self.sequence.macroblock_count {
                return;
            }
            if increment > 1 {
                self.picture.dc_predictor = [128; 3];
                if self.picture.kind == Some(PictureType::Predictive) {
                    self.picture.forward.horizontal = 0;
                    self.picture.forward.vertical = 0;
                }
            }
            while increment > 1 {
                self.picture.macroblock_address += 1;
                self.locate_macroblock();
                self.predict_macroblock();
                increment -= 1;
            }
            self.picture.macroblock_address += 1;
        }

        self.locate_macroblock();
        if self.picture.macroblock_column >= self.sequence.macroblock_columns
            || self.picture.macroblock_row >= self.sequence.macroblock_rows
        {
            return;
        }

        let table = self.picture.kind.unwrap_or(PictureType::Intra).macroblock_table();
        self.picture.macroblock_type = i32::from(bits.read_vlc(table));
        self.picture.intra = self.picture.macroblock_type & MACROBLOCK_INTRA != 0;
        self.picture.forward.is_set = self.picture.macroblock_type & MACROBLOCK_FORWARD != 0;
        self.picture.backward.is_set = self.picture.macroblock_type & MACROBLOCK_BACKWARD != 0;

        if self.picture.macroblock_type & MACROBLOCK_QUANTIZER != 0 {
            self.picture.quantizer_scale = bits.read_bits(5);
        }

        if self.picture.intra {
            self.picture.reset_motion();
        } else {
            self.picture.dc_predictor = [128; 3];
            self.decode_motion_vectors(bits);
            self.predict_macroblock();
        }

        let pattern = if self.picture.macroblock_type & MACROBLOCK_PATTERN != 0 {
            i32::from(bits.read_vlc(&CODE_BLOCK_PATTERN))
        } else if self.picture.intra {
            INTRA_BLOCK_PATTERN
        } else {
            0
        };
        let mut mask = 0x20;
        for block in 0..BLOCKS_PER_MACROBLOCK as i32 {
            if pattern & mask != 0 {
                self.decode_block(bits, block);
            }
            mask >>= 1;
        }
    }

    fn locate_macroblock(&mut self) {
        self.picture.macroblock_row = self.picture.macroblock_address / self.sequence.macroblock_columns;
        self.picture.macroblock_column = self.picture.macroblock_address % self.sequence.macroblock_columns;
    }
}
