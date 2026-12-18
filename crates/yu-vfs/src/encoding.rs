mod scan;
use scan::{scan_big5, scan_cp932, scan_gbk, scan_utf8};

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
    let printable = bytes.iter().filter(|b| **b >= 0x20 && **b != 0x7f).count() as i64;
    100 * printable / len - 400 * invalid as i64 - 800 * controls as i64
}

fn is_allowed_control(b: u8) -> bool {
    matches!(b, b'\r' | b'\n' | b'\t')
}
