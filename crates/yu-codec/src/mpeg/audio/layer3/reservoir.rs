use crate::mpeg::audio::bits::BitReader;

pub(crate) const MAX_BITRESERVOIR_BYTES: usize = 511;

pub(crate) const MAX_FRAME_PAYLOAD_BYTES: usize = 2304;

pub(crate) const MAIN_DATA_BYTES: usize = MAX_BITRESERVOIR_BYTES + MAX_FRAME_PAYLOAD_BYTES;

pub(crate) struct Reservoir {
    len: i32,

    bytes: [u8; MAX_BITRESERVOIR_BYTES],
}

impl Reservoir {
    pub(crate) fn new() -> Reservoir {
        Reservoir {
            len: 0,
            bytes: [0; MAX_BITRESERVOIR_BYTES],
        }
    }
}

impl Reservoir {
    pub(crate) fn save(&mut self, main_data: &[u8], bit_position: i32, bit_limit: i32) {
        let mut at = ((bit_position + 7) as u32 / 8) as i32;
        let mut remains = (bit_limit as u32 / 8) as i32 - at;
        if remains > MAX_BITRESERVOIR_BYTES as i32 {
            at += remains - MAX_BITRESERVOIR_BYTES as i32;
            remains = MAX_BITRESERVOIR_BYTES as i32;
        }
        if remains > 0 {
            let (at, remains) = (at as usize, remains as usize);
            self.bytes[..remains].copy_from_slice(&main_data[at..at + remains]);
        }
        self.len = remains;
    }

    pub(crate) fn restore(&self, frame: &BitReader, main_data: &mut [u8], main_data_begin: i32) -> (bool, i32) {
        let stored = self.len;
        let frame_bytes = ((frame.limit - frame.position) / 8).max(0) as usize;
        let from_reservoir = stored.min(main_data_begin).max(0) as usize;
        let from = (stored - main_data_begin).max(0) as usize;
        main_data[..from_reservoir].copy_from_slice(&self.bytes[from..from + from_reservoir]);
        let src = (frame.position / 8) as usize;
        let frame_bytes = frame_bytes
            .min(main_data.len() - from_reservoir)
            .min(frame.bytes.len().saturating_sub(src));
        main_data[from_reservoir..from_reservoir + frame_bytes].copy_from_slice(&frame.bytes[src..src + frame_bytes]);
        (stored >= main_data_begin, (from_reservoir + frame_bytes) as i32)
    }
}
