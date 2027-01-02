use crate::mpeg::bits::BitStream;
use crate::mpeg::video::DC_PRECISION_SHIFT;
use crate::mpeg::video::Video;
use crate::mpeg::video::clamp;
use crate::mpeg::video::tables::DCT_COEFF;
use crate::mpeg::video::tables::DCT_SIZE_CHROMINANCE;
use crate::mpeg::video::tables::DCT_SIZE_LUMINANCE;
use crate::mpeg::video::tables::PREMULTIPLIER_MATRIX;
use crate::mpeg::video::tables::ZIG_ZAG;

impl Video {
    pub(super) fn decode_block(&mut self, bits: &mut impl BitStream, block: i32) {
        let mut count: i32 = 0;
        let intra = self.picture.intra;
        if intra {
            let plane_index = (if block > 3 { block - 3 } else { 0 }) as usize;
            let predictor = self.picture.dc_predictor[plane_index];
            let table = if plane_index == 0 {
                &DCT_SIZE_LUMINANCE
            } else {
                &DCT_SIZE_CHROMINANCE
            };
            let dct_size = bits.read_vlc(table) as i32;
            self.picture.block[0] = if dct_size > 0 {
                let differential = bits.read_bits(dct_size as u32);
                if differential & (1 << (dct_size - 1)) != 0 {
                    predictor + differential
                } else {
                    predictor + (-(1 << dct_size) | (differential + 1))
                }
            } else {
                predictor
            };
            self.picture.dc_predictor[plane_index] = self.picture.block[0];
            self.picture.block[0] <<= DC_PRECISION_SHIFT;
            count = 1;
        }

        loop {
            let run;
            let mut level;
            let coeff = bits.read_vlc(&DCT_COEFF) as u16;
            if coeff == 0x0001 && count > 0 && bits.read_bits(1) == 0 {
                break;
            }
            if coeff == 0xffff {
                run = bits.read_bits(6);
                level = bits.read_bits(8);
                if level == 0 {
                    level = bits.read_bits(8);
                } else if level == 128 {
                    level = bits.read_bits(8) - 256;
                } else if level > 128 {
                    level -= 256;
                }
            } else {
                run = i32::from(coeff >> 8);
                level = i32::from(coeff & 0xff);
                if bits.read_bits(1) != 0 {
                    level = -level;
                }
            }
            count += run;
            if !(0..64).contains(&count) {
                return;
            }
            let de_zig_zagged = usize::from(ZIG_ZAG[count as usize]);
            count += 1;
            level <<= 1;
            if !intra {
                level += if level < 0 { -1 } else { 1 };
            }
            let quant = if intra {
                i32::from(self.sequence.intra_quant_matrix[de_zig_zagged])
            } else {
                i32::from(self.sequence.non_intra_quant_matrix[de_zig_zagged])
            };
            level = (level * self.picture.quantizer_scale * quant) >> 4;
            if (level & 1) == 0 {
                level -= if level > 0 { 1 } else { -1 };
            }
            level = level.clamp(-2048, 2047);
            self.picture.block[de_zig_zagged] = level * i32::from(PREMULTIPLIER_MATRIX[de_zig_zagged]);
        }

        let luma = self.sequence.luma_len();
        let chroma = self.sequence.chroma_len();
        let (plane, stride, dest) = if block < 4 {
            let mut dest =
                (self.picture.macroblock_row * self.sequence.luma_width + self.picture.macroblock_column) << 4;
            if (block & 1) != 0 {
                dest += 8;
            }
            if (block & 2) != 0 {
                dest += self.sequence.luma_width << 3;
            }
            (self.frame_current, self.sequence.luma_width, dest)
        } else {
            let plane = if block == 4 {
                self.frame_current + luma + chroma
            } else {
                self.frame_current + luma
            };
            let dest =
                ((self.picture.macroblock_row * self.sequence.luma_width) << 2) + (self.picture.macroblock_column << 3);
            (plane, self.sequence.chroma_width, dest)
        };

        let dc_only = count == 1;
        if !dc_only {
            idct(&mut self.picture.block);
        }
        let stride = stride as usize;
        let fits = dest >= 0 && plane + dest as usize + 7 * stride + 8 <= self.sequence.frames.len();
        if fits {
            let source = &self.picture.block;
            let frames = &mut self.sequence.frames;
            let mut dest_at = plane + dest as usize;
            let dc = (source[0] + 128) >> 8;
            let mut source_at = 0;
            for _ in 0..8 {
                for _ in 0..8 {
                    let value = if dc_only { dc } else { source[source_at] };
                    frames[dest_at] = if intra {
                        clamp(value)
                    } else {
                        clamp(i32::from(frames[dest_at]) + value)
                    };
                    source_at += 1;
                    dest_at += 1;
                }
                dest_at += stride - 8;
            }
        }
        if dc_only {
            self.picture.block[0] = 0;
        } else {
            self.picture.block = [0; 64];
        }
    }
}

fn idct(block: &mut [i32; 64]) {
    for i in 0..8 {
        let b1 = block[4 * 8 + i];
        let b3 = block[2 * 8 + i] + block[6 * 8 + i];
        let b4 = block[5 * 8 + i] - block[3 * 8 + i];
        let tmp1 = block[8 + i] + block[7 * 8 + i];
        let tmp2 = block[3 * 8 + i] + block[5 * 8 + i];
        let b6 = block[8 + i] - block[7 * 8 + i];
        let b7 = tmp1 + tmp2;
        let m0 = block[i];
        let x4 = ((b6 * 473 - b4 * 196 + 128) >> 8) - b7;
        let x0 = x4 - (((tmp1 - tmp2) * 362 + 128) >> 8);
        let x1 = m0 - b1;
        let x2 = (((block[2 * 8 + i] - block[6 * 8 + i]) * 362 + 128) >> 8) - b3;
        let x3 = m0 + b1;
        let y3 = x1 + x2;
        let y4 = x3 + b3;
        let y5 = x1 - x2;
        let y6 = x3 - b3;
        let y7 = -x0 - ((b4 * 473 + b6 * 196 + 128) >> 8);
        block[i] = b7 + y4;
        block[8 + i] = x4 + y3;
        block[2 * 8 + i] = y5 - x0;
        block[3 * 8 + i] = y6 - y7;
        block[4 * 8 + i] = y6 + y7;
        block[5 * 8 + i] = x0 + y5;
        block[6 * 8 + i] = y3 - x4;
        block[7 * 8 + i] = y4 - b7;
    }
    for i in (0..64).step_by(8) {
        let b1 = block[4 + i];
        let b3 = block[2 + i] + block[6 + i];
        let b4 = block[5 + i] - block[3 + i];
        let tmp1 = block[1 + i] + block[7 + i];
        let tmp2 = block[3 + i] + block[5 + i];
        let b6 = block[1 + i] - block[7 + i];
        let b7 = tmp1 + tmp2;
        let m0 = block[i];
        let x4 = ((b6 * 473 - b4 * 196 + 128) >> 8) - b7;
        let x0 = x4 - (((tmp1 - tmp2) * 362 + 128) >> 8);
        let x1 = m0 - b1;
        let x2 = (((block[2 + i] - block[6 + i]) * 362 + 128) >> 8) - b3;
        let x3 = m0 + b1;
        let y3 = x1 + x2;
        let y4 = x3 + b3;
        let y5 = x1 - x2;
        let y6 = x3 - b3;
        let y7 = -x0 - ((b4 * 473 + b6 * 196 + 128) >> 8);
        block[i] = (b7 + y4 + 128) >> 8;
        block[1 + i] = (x4 + y3 + 128) >> 8;
        block[2 + i] = (y5 - x0 + 128) >> 8;
        block[3 + i] = (y6 - y7 + 128) >> 8;
        block[4 + i] = (y6 + y7 + 128) >> 8;
        block[5 + i] = (x0 + y5 + 128) >> 8;
        block[6 + i] = (y3 - x4 + 128) >> 8;
        block[7 + i] = (y4 - b7 + 128) >> 8;
    }
}
