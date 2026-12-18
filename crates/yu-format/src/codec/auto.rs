use super::Codec;

pub const TIE_THRESHOLD: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Score {
    pub illegal_bytes: usize,

    pub total_bytes: usize,

    pub kana: usize,

    pub half_kana: usize,

    pub han: usize,

    pub jp_punct: usize,

    pub controls: usize,

    pub points: f64,
}

impl Score {
    #[must_use]
    pub fn valid_ratio(&self) -> f64 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        1.0 - self.illegal_bytes as f64 / self.total_bytes as f64
    }

    fn ratio(&self, n: usize) -> f64 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        n as f64 / self.total_bytes as f64
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Detection {
    pub codec: Codec,

    pub cp932: Score,

    pub gbk: Score,

    pub utf8: Score,
}

#[must_use]
pub fn detect(samples: &[&[u8]]) -> Detection {
    let empty = Score {
        illegal_bytes: 0,
        total_bytes: 0,
        kana: 0,
        half_kana: 0,
        han: 0,
        jp_punct: 0,
        controls: 0,
        points: 0.0,
    };
    let mut cp932 = empty;
    let mut gbk = empty;
    let mut utf8 = empty;
    let mut utf8_valid = true;
    let mut utf8_multibyte = false;
    for sample in samples {
        score_one(Codec::Cp932, sample, &mut cp932);
        score_one(Codec::Gbk, sample, &mut gbk);
        score_one(Codec::Utf8, sample, &mut utf8);
        if std::str::from_utf8(sample).is_err() {
            utf8_valid = false;
        }
        if sample.iter().any(|byte| *byte >= 0x80) {
            utf8_multibyte = true;
        }
    }
    cp932.points = points(Codec::Cp932, &cp932);
    gbk.points = points(Codec::Gbk, &gbk);
    utf8.points = points(Codec::Utf8, &utf8);
    let codec = if utf8_valid && utf8_multibyte {
        Codec::Utf8
    } else if gbk.points - cp932.points >= TIE_THRESHOLD {
        Codec::Gbk
    } else {
        Codec::Cp932
    };
    Detection {
        codec,
        cp932,
        gbk,
        utf8,
    }
}

fn points(codec: Codec, s: &Score) -> f64 {
    let hw_weight = if s.kana == 0 { 0.5 } else { 2.0 };
    let mut p = 4.0 * s.valid_ratio() - 8.0 * s.ratio(s.controls)
        + 6.0 * s.ratio(s.kana)
        + hw_weight * s.ratio(s.half_kana)
        + 1.25 * s.ratio(s.jp_punct)
        + 0.3 * s.ratio(s.han);
    if codec == Codec::Gbk {
        p += 4.0 * s.ratio(s.han) - 2.0 * s.ratio(s.kana + s.half_kana);
    }
    p
}

fn score_one(codec: Codec, bytes: &[u8], out: &mut Score) {
    out.total_bytes += bytes.len();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] < 0x80 {
            classify(bytes[i] as char, out);
            i += 1;
            continue;
        }
        let step = match codec {
            Codec::Cp932 => super::CP932_TABLE.step(bytes, i),
            Codec::Gbk => super::GBK_TABLE.step(bytes, i),

            Codec::Big5 => super::BIG5_TABLE.step(bytes, i),
            Codec::Cp949 => super::CP949_TABLE.step(bytes, i),
            Codec::Cp1252 => super::CP1252_TABLE.step(bytes, i),
            Codec::Utf8 => match codec.next_char(bytes, i) {
                Some((ch, width)) => {
                    classify(ch, out);
                    i += width;
                    continue;
                }
                None => {
                    out.illegal_bytes += 1;
                    i += 1;

                    continue;
                }
            },
        };
        match step {
            Some((unit, width)) => {
                if let Some(ch) = char::from_u32(u32::from(unit)) {
                    classify(ch, out);
                }
                i += width;
            }
            None => {
                out.illegal_bytes += 1;
                i += 1;
            }
        }
    }
}

fn classify(ch: char, out: &mut Score) {
    let u = u32::from(ch);
    match u {
        0x3041..=0x30ff => out.kana += 1,
        0xff61..=0xff9f => out.half_kana += 1,
        0x3400..=0x9fff => out.han += 1,
        0x20..=0x7e => {}
        0x09 | 0x0a | 0x0d => {}
        0x00..=0x1f => out.controls += 1,
        _ => {}
    }
    if matches!(
        ch,
        '、' | '「'
            | '」'
            | '。'
            | '『'
            | '』'
            | '【'
            | '】'
            | '・'
            | 'ー'
            | '〜'
            | '…'
            | '！'
            | '？'
            | '　'
    ) {
        out.jp_punct += 1;
    }
}
