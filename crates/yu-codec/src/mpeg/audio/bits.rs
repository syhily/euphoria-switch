pub(crate) struct BitReader<'a> {
    pub(crate) bytes: &'a [u8],

    pub(crate) position: i32,

    pub(crate) limit: i32,
}

impl<'a> BitReader<'a> {
    pub(crate) fn new(bytes: &'a [u8], len: i32) -> BitReader<'a> {
        BitReader {
            bytes,
            position: 0,
            limit: len * 8,
        }
    }

    fn byte(&self, index: usize) -> u32 {
        self.bytes.get(index).copied().unwrap_or(0).into()
    }

    pub(crate) fn read_bits(&mut self, count: i32) -> u32 {
        let bit_offset = (self.position & 7) as u32;
        let mut remaining = count + bit_offset as i32;
        let mut at = (self.position >> 3) as usize;
        self.position += count;
        if self.position > self.limit {
            return 0;
        }
        let mut cache = 0u32;
        let mut next = self.byte(at) & (255 >> bit_offset);
        at += 1;
        loop {
            remaining -= 8;
            if remaining <= 0 {
                break;
            }
            cache |= next.wrapping_shl(remaining as u32);
            next = self.byte(at);
            at += 1;
        }
        cache | (next >> (-remaining) as u32)
    }
}
