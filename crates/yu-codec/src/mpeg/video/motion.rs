use crate::mpeg::bits::BitStream;
use crate::mpeg::video::Video;
use crate::mpeg::video::picture::PictureType;
use crate::mpeg::video::tables::MOTION;

impl Video {
    pub(super) fn decode_motion_vectors(&mut self, bits: &mut impl BitStream) {
        if self.picture.forward.is_set {
            let range = self.picture.forward.range;
            self.picture.forward.horizontal = decode_motion_vector(bits, range, self.picture.forward.horizontal);
            self.picture.forward.vertical = decode_motion_vector(bits, range, self.picture.forward.vertical);
        } else if self.picture.kind == Some(PictureType::Predictive) {
            self.picture.forward.horizontal = 0;
            self.picture.forward.vertical = 0;
        }
        if self.picture.backward.is_set {
            let range = self.picture.backward.range;
            self.picture.backward.horizontal = decode_motion_vector(bits, range, self.picture.backward.horizontal);
            self.picture.backward.vertical = decode_motion_vector(bits, range, self.picture.backward.vertical);
        }
    }

    pub(super) fn predict_macroblock(&mut self) {
        let mut forward_h = self.picture.forward.horizontal;
        let mut forward_v = self.picture.forward.vertical;
        if self.picture.forward.full_pixel {
            forward_h <<= 1;
            forward_v <<= 1;
        }
        if self.picture.kind == Some(PictureType::Bidirectional) {
            let mut backward_h = self.picture.backward.horizontal;
            let mut backward_v = self.picture.backward.vertical;
            if self.picture.backward.full_pixel {
                backward_h <<= 1;
                backward_v <<= 1;
            }
            if self.picture.forward.is_set {
                self.copy_macroblock(self.frame_forward, forward_h, forward_v, false);
                if self.picture.backward.is_set {
                    self.copy_macroblock(self.frame_backward, backward_h, backward_v, true);
                }
            } else {
                self.copy_macroblock(self.frame_backward, backward_h, backward_v, false);
            }
        } else {
            self.copy_macroblock(self.frame_forward, forward_h, forward_v, false);
        }
    }

    fn copy_macroblock(&mut self, source: usize, motion_h: i32, motion_v: i32, interpolate: bool) {
        let luma = self.sequence.luma_len();
        let chroma = self.sequence.chroma_len();
        let dest = self.frame_current;
        self.motion_compensate(source, dest, motion_h, motion_v, 16, interpolate);
        self.motion_compensate(source + luma, dest + luma, motion_h / 2, motion_v / 2, 8, interpolate);
        self.motion_compensate(
            source + luma + chroma,
            dest + luma + chroma,
            motion_h / 2,
            motion_v / 2,
            8,
            interpolate,
        );
    }

    fn motion_compensate(
        &mut self,
        source: usize,
        dest: usize,
        motion_h: i32,
        motion_v: i32,
        block_size: i32,
        interpolate: bool,
    ) {
        let stride = self.sequence.macroblock_columns * block_size;
        let half_h = motion_h >> 1;
        let half_v = motion_v >> 1;
        let odd_h = (motion_h & 1) == 1;
        let odd_v = (motion_v & 1) == 1;
        let source_index = (((self.picture.macroblock_row * block_size) + half_v) * stride
            + (self.picture.macroblock_column * block_size)
            + half_h) as u32;
        let dest_index = ((self.picture.macroblock_row * stride + self.picture.macroblock_column) * block_size) as u32;
        let max_address = (stride * (self.sequence.macroblock_rows * block_size - block_size + 1) - block_size) as u32;
        if source_index > max_address || dest_index > max_address {
            return;
        }
        let stride = stride as usize;
        let block = block_size as usize;
        let scan = stride - block;
        let mut source_at = source + source_index as usize;
        let mut dest_at = dest + dest_index as usize;
        let frames = &mut self.sequence.frames;
        for _ in 0..block {
            for _ in 0..block {
                let pixel = match (odd_h, odd_v) {
                    (false, false) => u32::from(frames[source_at]),
                    (false, true) => (u32::from(frames[source_at]) + u32::from(frames[source_at + stride]) + 1) >> 1,
                    (true, false) => (u32::from(frames[source_at]) + u32::from(frames[source_at + 1]) + 1) >> 1,
                    (true, true) => {
                        (u32::from(frames[source_at])
                            + u32::from(frames[source_at + 1])
                            + u32::from(frames[source_at + stride])
                            + u32::from(frames[source_at + stride + 1])
                            + 2)
                            >> 2
                    }
                };
                frames[dest_at] = if interpolate {
                    ((u32::from(frames[dest_at]) + pixel + 1) >> 1) as u8
                } else {
                    pixel as u8
                };
                source_at += 1;
                dest_at += 1;
            }
            source_at += scan;
            dest_at += scan;
        }
    }
}

fn decode_motion_vector(bits: &mut impl BitStream, range: i32, motion: i32) -> i32 {
    let full_scale = 1 << range;
    let motion_code = i32::from(bits.read_vlc(&MOTION));
    let delta = if motion_code != 0 && full_scale != 1 {
        let residual = bits.read_bits(range as u32);
        let delta = ((motion_code.abs() - 1) << range) + residual + 1;
        if motion_code < 0 { -delta } else { delta }
    } else {
        motion_code
    };
    let mut motion = motion + delta;
    if motion > (full_scale << 4) - 1 {
        motion -= full_scale << 5;
    } else if motion < (-full_scale) << 4 {
        motion += full_scale << 5;
    }
    motion
}
