use yu_format::Codec;

use crate::encoding::Score;
use crate::encoding::TextEncoding;
use crate::encoding::base_points;
use crate::encoding::is_allowed_control;

pub(super) fn scan_utf8(bytes: &[u8]) -> Score {
    let mut score = Score::new(TextEncoding::Utf8);
    let mut controls = 0usize;
    let mut fullwidth_kana = 0usize;
    let mut cjk = 0usize;
    let mut non_ascii = false;

    match std::str::from_utf8(bytes) {
        Ok(text) => {
            for ch in text.chars() {
                let cp = ch as u32;
                match cp {
                    0x3040..=0x30ff => fullwidth_kana += 1,
                    0x31f0..=0x31ff => fullwidth_kana += 1,
                    0xff66..=0xff9f => fullwidth_kana += 1,
                    0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff => cjk += 1,
                    0xac00..=0xd7af => cjk += 1,
                    _ => {}
                }
                if cp < 0x20 && !matches!(ch, '\r' | '\n' | '\t') {
                    controls += 1;
                }
                if cp >= 0x80 {
                    non_ascii = true;
                }
            }
            score.double_bytes = text.chars().filter(|c| (*c as u32) >= 0x80).count();
        }
        Err(err) => {
            score.invalid = 1;
            let valid_up_to = err.valid_up_to();
            if let Ok(prefix) = std::str::from_utf8(&bytes[..valid_up_to]) {
                score.double_bytes = prefix.chars().filter(|c| (*c as u32) >= 0x80).count();
            }
            for &b in &bytes[valid_up_to..] {
                if b < 0x20 && !is_allowed_control(b) {
                    controls += 1;
                } else if b >= 0x80 {
                    score.invalid += 1;
                }
            }
        }
    }

    score.controls = controls;
    score.fullwidth_kana = fullwidth_kana;
    score.cjk = cjk;
    score.points = base_points(bytes, score.invalid, controls)
        + 100
        + 150 * fullwidth_kana as i64
        + 12 * cjk as i64
        + if non_ascii { 200 } else { 0 };
    score
}

pub(super) fn scan_cp932(bytes: &[u8]) -> Score {
    let mut score = Score::new(TextEncoding::Cp932);
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            if b < 0x20 && !is_allowed_control(b) {
                score.controls += 1;
            }
            i += 1;
        } else if (0xa1..=0xdf).contains(&b) {
            score.halfwidth_kana += 1;
            i += 1;
        } else if Codec::Cp932.is_lead(b) && i + 1 < bytes.len() && Codec::Cp932.is_trail(bytes[i + 1]) {
            score.double_bytes += 1;
            if b == 0x82 || b == 0x83 {
                score.fullwidth_kana += 1;
            } else {
                score.cjk += 1;
            }
            i += 2;
        } else {
            score.invalid += 1;
            i += 1;
        }
    }
    score.points = base_points(bytes, score.invalid, score.controls)
        + 60 * score.fullwidth_kana as i64
        + 15 * score.halfwidth_kana as i64
        + 20 * score.cjk as i64
        + if score.fullwidth_kana > 0 { 400 } else { 0 };
    score
}

pub(super) fn scan_gbk(bytes: &[u8]) -> Score {
    let mut score = Score::new(TextEncoding::Gbk);
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            if b < 0x20 && !is_allowed_control(b) {
                score.controls += 1;
            }
            i += 1;
        } else if Codec::Gbk.is_lead(b) && i + 1 < bytes.len() && Codec::Gbk.is_trail(bytes[i + 1]) {
            if (0xb0..=0xf7).contains(&b) && (0xa1..=0xfe).contains(&bytes[i + 1]) {
                score.cjk += 1;
            }
            score.double_bytes += 1;
            i += 2;
        } else {
            score.invalid += 1;
            i += 1;
        }
    }
    score.points =
        base_points(bytes, score.invalid, score.controls) + 35 * score.double_bytes as i64 + 300 * score.cjk as i64;
    score
}

pub(super) fn scan_big5(bytes: &[u8]) -> Score {
    let mut score = Score::new(TextEncoding::Big5);
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            if b < 0x20 && !is_allowed_control(b) {
                score.controls += 1;
            }
            i += 1;
        } else if (0x81..=0xfe).contains(&b)
            && i + 1 < bytes.len()
            && ((0x40..=0x7e).contains(&bytes[i + 1]) || (0xa1..=0xfe).contains(&bytes[i + 1]))
        {
            score.double_bytes += 1;
            if (0xa4..=0xc6).contains(&b) {
                score.cjk += 1;
            }
            i += 2;
        } else {
            score.invalid += 1;
            i += 1;
        }
    }
    score.points =
        base_points(bytes, score.invalid, score.controls) + 35 * score.double_bytes as i64 + 280 * score.cjk as i64;
    score
}
