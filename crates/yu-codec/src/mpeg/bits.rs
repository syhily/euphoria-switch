use crate::mpeg::buffer::BitBuffer;

#[derive(Clone, Copy)]
pub(crate) struct VlcNode {
    pub(crate) next: i16,

    pub(crate) value: i16,
}

pub(crate) trait BitStream {
    fn buffer(&mut self) -> &mut BitBuffer;

    fn refill(&mut self) -> bool;

    fn has_bits(&mut self, count: usize) -> bool {
        if self.buffer().bits_left() >= count {
            return true;
        }
        if self.refill() && self.buffer().bits_left() >= count {
            return true;
        }
        let buffer = self.buffer();
        if buffer.complete {
            buffer.has_ended = true;
        }
        false
    }

    fn read_bits(&mut self, count: u32) -> i32 {
        if !self.has_bits(count as usize) {
            return 0;
        }
        let buffer = self.buffer();
        let mut count = count;
        let mut value: i32 = 0;
        while count != 0 {
            let byte = buffer.bytes[buffer.bit_index >> 3] as i32;
            let remaining = 8 - (buffer.bit_index & 7) as u32;
            let take = remaining.min(count);
            let shift = remaining - take;
            let mask = 0xff >> (8 - take);
            value = (value << take) | ((byte & (mask << shift)) >> shift);
            buffer.bit_index += take as usize;
            count -= take;
        }
        value
    }

    fn align(&mut self) {
        let buffer = self.buffer();
        buffer.bit_index = ((buffer.bit_index + 7) >> 3) << 3;
    }

    fn skip(&mut self, count: usize) {
        if self.has_bits(count) {
            self.buffer().bit_index += count;
        }
    }

    fn skip_bytes(&mut self, byte: u8) -> usize {
        self.align();
        let mut skipped = 0;
        while self.has_bits(8) {
            let buffer = self.buffer();
            if buffer.bytes[buffer.bit_index >> 3] != byte {
                break;
            }
            buffer.bit_index += 8;
            skipped += 1;
        }
        skipped
    }

    fn next_start_code(&mut self) -> Option<i32> {
        self.align();
        while self.has_bits(5 << 3) {
            let buffer = self.buffer();
            let at = buffer.bit_index >> 3;
            if buffer.bytes[at..at + 3] == [0x00, 0x00, 0x01] {
                buffer.bit_index = (at + 4) << 3;
                return Some(i32::from(buffer.bytes[at + 3]));
            }
            buffer.bit_index += 8;
        }
        None
    }

    fn find_start_code(&mut self, code: i32) -> Option<i32> {
        loop {
            let current = self.next_start_code();
            if current.is_none() || current == Some(code) {
                return current;
            }
        }
    }

    fn has_start_code(&mut self, code: i32) -> bool {
        let (bit_index, discard_read_bytes) = {
            let buffer = self.buffer();
            (buffer.bit_index, buffer.discard_read_bytes)
        };
        self.buffer().discard_read_bytes = false;
        let found = self.find_start_code(code).is_some();
        let buffer = self.buffer();
        buffer.bit_index = bit_index;
        buffer.discard_read_bytes = discard_read_bytes;
        found
    }

    fn peek_non_zero(&mut self, count: u32) -> bool {
        if !self.has_bits(count as usize) {
            return false;
        }
        let value = self.read_bits(count);
        self.buffer().bit_index -= count as usize;
        value != 0
    }

    fn read_vlc(&mut self, table: &[VlcNode]) -> i16 {
        let mut node = VlcNode { next: 0, value: 0 };
        loop {
            node = table[(node.next as i32 + self.read_bits(1)) as usize];
            if node.next <= 0 {
                return node.value;
            }
        }
    }
}

impl BitStream for BitBuffer {
    fn buffer(&mut self) -> &mut BitBuffer {
        self
    }

    fn refill(&mut self) -> bool {
        self.pull()
    }
}
