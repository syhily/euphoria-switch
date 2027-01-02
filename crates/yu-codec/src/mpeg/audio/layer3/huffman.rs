use crate::mpeg::audio::bits::BitReader;
use crate::mpeg::audio::layer3::GranuleInfo;
use crate::mpeg::audio::layer3::scalefactors::pow_43;
use crate::mpeg::audio::tables::LINBITS;
use crate::mpeg::audio::tables::POW43;
use crate::mpeg::audio::tables::TAB32;
use crate::mpeg::audio::tables::TAB33;
use crate::mpeg::audio::tables::TABINDEX;
use crate::mpeg::audio::tables::TABS;

struct HuffReader<'a> {
    bytes: &'a [u8],
    next: usize,
    cache: u32,
    sh: i32,
}

impl HuffReader<'_> {
    fn byte(&self, index: usize) -> u32 {
        self.bytes.get(index).copied().unwrap_or(0) as u32
    }

    fn peek(&self, n: i32) -> u32 {
        self.cache.checked_shr((32 - n) as u32).unwrap_or(0)
    }

    fn flush(&mut self, n: i32) {
        self.cache = self.cache.wrapping_shl(n as u32);
        self.sh += n;
    }

    fn check(&mut self) {
        while self.sh >= 0 {
            self.cache |= self.byte(self.next).wrapping_shl(self.sh as u32);
            self.next += 1;
            self.sh -= 8;
        }
    }

    fn pos(&self) -> i32 {
        self.next as i32 * 8 - 24 + self.sh
    }

    fn negative(&self) -> bool {
        (self.cache as i32) < 0
    }
}

fn store(dst: &mut [f32], index: usize, value: f32) {
    if let Some(slot) = dst.get_mut(index) {
        *slot = value;
    }
}

pub(super) fn huffman(
    dst: &mut [f32],
    bits: &mut BitReader,
    granule: &GranuleInfo,
    scalefactors: &[f32; 40],
    granule_limit: i32,
) {
    let mut one = 0.0f32;
    let mut ireg = 0usize;
    let mut big_val_cnt = granule.big_values as i32;
    let bands = granule.scalefactor_bands;
    let sfb_at = |i: usize| bands.get(i).copied().unwrap_or(0) as i32;
    let scf_at = |i: usize| scalefactors.get(i).copied().unwrap_or(0.0);
    let mut sfb_i = 0usize;
    let mut scf_i = 0usize;
    let start = (bits.position / 8) as usize;
    let mut r = HuffReader {
        bytes: bits.bytes,
        next: start,
        cache: 0,
        sh: (bits.position & 7) - 8,
    };
    r.cache = ((((r.byte(start) * 256 + r.byte(start + 1)) * 256 + r.byte(start + 2)) * 256)
        .wrapping_add(r.byte(start + 3)))
    .wrapping_shl((bits.position & 7) as u32);
    r.next += 4;
    let mut d = 0usize;

    'big: while big_val_cnt > 0 {
        let tab_num = granule.table_select[ireg.min(2)] as usize;
        let mut sfb_cnt = granule.region_count[ireg.min(2)] as i32;
        ireg += 1;
        let codebook = TABINDEX[tab_num] as i32;
        let linbits = LINBITS[tab_num] as i32;
        loop {
            let np = sfb_at(sfb_i) / 2;
            sfb_i += 1;
            if np == 0 {
                break 'big;
            }
            let mut pairs_to_decode = big_val_cnt.min(np);
            one = scf_at(scf_i);
            scf_i += 1;
            loop {
                let mut w = 5;
                let mut leaf = TABS[(codebook + r.peek(w) as i32) as usize] as i32;
                while leaf < 0 {
                    r.flush(w);
                    w = leaf & 7;
                    leaf = TABS[(codebook + r.peek(w) as i32 - (leaf >> 3)) as usize] as i32;
                }
                r.flush(leaf >> 8);
                for _ in 0..2 {
                    let mut lsb = leaf & 0x0f;
                    if linbits != 0 && lsb == 15 {
                        lsb += r.peek(linbits) as i32;
                        r.flush(linbits);
                        r.check();
                        let sign = if r.negative() { -1.0 } else { 1.0 };
                        store(dst, d, one * pow_43(lsb) * sign);
                    } else {
                        let index = 16 + lsb - 16 * (r.cache >> 31) as i32;
                        store(dst, d, POW43[index as usize] * one);
                    }
                    r.flush(if lsb != 0 { 1 } else { 0 });
                    d += 1;
                    leaf >>= 4;
                }
                r.check();
                pairs_to_decode -= 1;
                if pairs_to_decode == 0 {
                    break;
                }
            }
            big_val_cnt -= np;
            if big_val_cnt <= 0 {
                break;
            }
            sfb_cnt -= 1;
            if sfb_cnt < 0 {
                break;
            }
        }
    }

    let mut np = 1 - big_val_cnt;
    let codebook_count1: &[u8] = if granule.count1_table != 0 { &TAB33 } else { &TAB32 };
    'count1: loop {
        let mut leaf = codebook_count1[r.peek(4) as usize] as i32;
        if leaf & 8 == 0 {
            let extra = (r.cache << 4).checked_shr((32 - (leaf & 3)) as u32).unwrap_or(0);
            leaf = codebook_count1[((leaf >> 3) + extra as i32) as usize] as i32;
        }
        r.flush(leaf & 7);
        if r.pos() > granule_limit {
            break;
        }
        for half in 0..2 {
            np -= 1;
            if np == 0 {
                np = sfb_at(sfb_i) / 2;
                sfb_i += 1;
                if np == 0 {
                    break 'count1;
                }
                one = scf_at(scf_i);
                scf_i += 1;
            }
            for s in 2 * half..2 * half + 2 {
                if leaf & (128 >> s) != 0 {
                    store(dst, d + s, if r.negative() { -one } else { one });
                    r.flush(1);
                }
            }
        }
        r.check();
        d += 4;
    }

    bits.position = granule_limit;
}
