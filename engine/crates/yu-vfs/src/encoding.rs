pub use crate::codec::Codec;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TextEncoding {
    Utf8,
    Cp932,
    Gbk,
    Big5,
}

impl TextEncoding {
   
    pub const CANDIDATES: [TextEncoding; 4] = [
        TextEncoding::Utf8,
        TextEncoding::Cp932,
        TextEncoding::Gbk,
        TextEncoding::Big5,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            TextEncoding::Utf8 => "utf-8",
            TextEncoding::Cp932 => "cp932",
            TextEncoding::Gbk => "gbk",
            TextEncoding::Big5 => "big5",
        }
    }

   
   
   
   
    pub const fn as_codec(self) -> Option<Codec> {
        match self {
            TextEncoding::Cp932 => Some(Codec::Cp932),
            TextEncoding::Gbk => Some(Codec::Gbk),
            TextEncoding::Big5 => Some(Codec::Big5),
            TextEncoding::Utf8 => None,
        }
    }
}

impl From<Codec> for TextEncoding {
    fn from(codec: Codec) -> Self {
        match codec {
            Codec::Cp932 => TextEncoding::Cp932,
            Codec::Gbk => TextEncoding::Gbk,
            Codec::Big5 => TextEncoding::Big5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Score {
    pub encoding: TextEncoding,
   
    pub points: i64,
   
    pub double_bytes: usize,
   
    pub fullwidth_kana: usize,
   
    pub halfwidth_kana: usize,
   
    pub cjk: usize,
   
    pub invalid: usize,
   
    pub controls: usize,
}

impl Score {
    fn new(encoding: TextEncoding) -> Self {
        Self {
            encoding,
            points: 0,
            double_bytes: 0,
            fullwidth_kana: 0,
            halfwidth_kana: 0,
            cjk: 0,
            invalid: 0,
            controls: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
   
    pub encoding: TextEncoding,
   
    pub only_candidate: bool,
   
    pub decisive: bool,
   
    pub bom: bool,
   
    pub scores: [Score; 4],
}

impl Decision {
   
   
   
   
    pub fn codec(&self) -> Option<Codec> {
        self.encoding.as_codec()
    }

   
    pub fn evidence_line(&self) -> String {
        let mut out = format!(
            "encoding={} bom={} only={} decisive={}",
            self.encoding.as_str(),
            self.bom,
            self.only_candidate,
            self.decisive
        );
        for score in &self.scores {
            out.push_str(&format!(
                " | {}={} (2B={} kana={}+{} cjk={} bad={} ctl={})",
                score.encoding.as_str(),
                score.points,
                score.double_bytes,
                score.fullwidth_kana,
                score.halfwidth_kana,
                score.cjk,
                score.invalid,
                score.controls
            ));
        }
        out
    }
}

pub fn detect(bytes: &[u8], preferred: Option<TextEncoding>) -> Decision {
    if bytes.starts_with(b"\xef\xbb\xbf") {
        let mut scores = [
            Score::new(TextEncoding::Utf8),
            Score::new(TextEncoding::Cp932),
            Score::new(TextEncoding::Gbk),
            Score::new(TextEncoding::Big5),
        ];
        scores[0].points = 10_000;
        return Decision {
            encoding: TextEncoding::Utf8,
            only_candidate: false,
            decisive: true,
            bom: true,
            scores,
        };
    }

    let scores = [
        scan_utf8(bytes),
        scan_cp932(bytes),
        scan_gbk(bytes),
        scan_big5(bytes),
    ];

    let viable: Vec<usize> = scores
        .iter()
        .enumerate()
        .filter(|(_, s)| s.invalid == 0)
        .map(|(i, _)| i)
        .collect();

    if viable.is_empty() {
        return Decision {
            encoding: preferred.unwrap_or(TextEncoding::Cp932),
            only_candidate: false,
            decisive: false,
            bom: false,
            scores,
        };
    }

   
    let mut ranked: Vec<usize> = viable;
    ranked.sort_by(|&a, &b| scores[b].points.cmp(&scores[a].points));

    let top = ranked[0];
    let runner_up = ranked.get(1).copied();
    let margin = runner_up
        .map(|i| scores[top].points - scores[i].points)
        .unwrap_or(i64::MAX);

    let mut chosen = top;
    if let Some(pref) = preferred {
        if let Some(idx) = TextEncoding::CANDIDATES.iter().position(|e| *e == pref) {
            if scores[idx].invalid == 0 && scores[top].points - scores[idx].points <= 100 {
                chosen = idx;
            }
        }
    } else if scores[top].encoding != TextEncoding::Cp932 {
        let cp = TextEncoding::CANDIDATES
            .iter()
            .position(|e| *e == TextEncoding::Cp932)
            .unwrap();
        if scores[cp].invalid == 0 && scores[top].points - scores[cp].points <= 100 {
            chosen = cp;
        }
    }

    Decision {
        encoding: scores[chosen].encoding,
        only_candidate: ranked.len() == 1,
        decisive: margin >= 100 || ranked.len() == 1,
        bom: false,
        scores,
    }
}

fn base_points(bytes: &[u8], invalid: usize, controls: usize) -> i64 {
    let len = bytes.len().max(1) as i64;
    let printable = bytes
        .iter()
        .filter(|b| **b >= 0x20 && **b != 0x7f)
        .count() as i64;
    100 * printable / len - 400 * invalid as i64 - 800 * controls as i64
}

fn is_allowed_control(b: u8) -> bool {
    matches!(b, b'\r' | b'\n' | b'\t')
}

fn scan_utf8(bytes: &[u8]) -> Score {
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

fn scan_cp932(bytes: &[u8]) -> Score {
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
        } else if Codec::Cp932.is_lead(b) && i + 1 < bytes.len() && Codec::Cp932.is_trail(bytes[i + 1])
        {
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

fn scan_gbk(bytes: &[u8]) -> Score {
    let mut score = Score::new(TextEncoding::Gbk);
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b < 0x80 {
            if b < 0x20 && !is_allowed_control(b) {
                score.controls += 1;
            }
            i += 1;
        } else if Codec::Gbk.is_lead(b) && i + 1 < bytes.len() && Codec::Gbk.is_trail(bytes[i + 1])
        {
           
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
    score.points = base_points(bytes, score.invalid, score.controls)
        + 35 * score.double_bytes as i64
        + 300 * score.cjk as i64;
    score
}

fn scan_big5(bytes: &[u8]) -> Score {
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
    score.points = base_points(bytes, score.invalid, score.controls)
        + 35 * score.double_bytes as i64
        + 280 * score.cjk as i64;
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bom_forces_utf8() {
        let decision = detect("\u{feff}日本語".as_bytes(), None);
        assert_eq!(decision.encoding, TextEncoding::Utf8);
        assert!(decision.bom && decision.decisive);
    }

    #[test]
    fn ascii_is_deterministic_and_defaults_to_cp932() {
        let a = detect(b"ysbin/yst00001.ybn", None);
        let b = detect(b"ysbin/yst00001.ybn", None);
        assert_eq!(a, b, "detection must be deterministic");
        assert_eq!(a.encoding, TextEncoding::Cp932);
       
       
        assert!(!a.only_candidate);
        assert_eq!(a.evidence_line(), b.evidence_line());
    }

    #[test]
    fn utf8_japanese_is_utf8() {
        let decision = detect("こんにちは世界".as_bytes(), None);
        assert_eq!(decision.encoding, TextEncoding::Utf8);
        assert!(decision.decisive);
    }

    #[test]
    fn cp932_fullwidth_kana_wins() {
       
        let bytes = [0x82, 0xb1, 0x82, 0xf1, 0x82, 0xc9, 0x82, 0xbf, 0x82, 0xcd];
        let decision = detect(&bytes, None);
        assert_eq!(decision.encoding, TextEncoding::Cp932);
        let cp = &decision.scores[1];
        assert_eq!(cp.fullwidth_kana, 5);
        assert_eq!(cp.invalid, 0);
    }

    #[test]
    fn gbk_long_hanzi_text_prefers_gbk() {
       
        let bytes = [0xd6, 0xd0, 0xce, 0xc4, 0xb2, 0xe2, 0xca, 0xd4];
        let decision = detect(&bytes, None);
        assert_eq!(decision.encoding, TextEncoding::Gbk);
        let gbk = &decision.scores[2];
        assert_eq!(gbk.invalid, 0);
        assert_eq!(gbk.cjk, 4);
    }

    #[test]
    fn explicit_preference_breaks_near_ties() {
        let bytes = [0xd6, 0xd0, 0xce, 0xc4];
        let with_pref = detect(&bytes, Some(TextEncoding::Gbk));
        assert_eq!(with_pref.encoding, TextEncoding::Gbk);
    }

    #[test]
    fn invalid_sequences_are_counted() {
        let decision = detect(&[0x81, 0x20, 0xff, 0x00], None);
        assert!(decision.scores.iter().any(|s| s.invalid > 0));
        assert!(!decision.decisive);
    }

    #[test]
    fn scores_cover_every_candidate_in_fixed_order() {
        let decision = detect(b"plain text", None);
        let order: Vec<TextEncoding> = decision.scores.iter().map(|s| s.encoding).collect();
        assert_eq!(order, TextEncoding::CANDIDATES.to_vec());
    }

    #[test]
    fn evidence_line_is_stable() {
        let decision = detect(b"abc", None);
        assert_eq!(decision.evidence_line(), detect(b"abc", None).evidence_line());
        assert!(decision.evidence_line().starts_with("encoding=cp932"));
    }
}
