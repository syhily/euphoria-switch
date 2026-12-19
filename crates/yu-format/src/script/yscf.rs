mod parse;

use parse::parse_with_layout;
use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::container::read_header;
use crate::container::truncated;
use crate::container::u16_at;
use crate::container::u32_at;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YscfLayout {
    New,

    Old,

    V292,

    V263,

    V255,

    V500,
}

impl YscfLayout {
    const ALL: [YscfLayout; 6] = [
        YscfLayout::New,
        YscfLayout::Old,
        YscfLayout::V292,
        YscfLayout::V263,
        YscfLayout::V255,
        YscfLayout::V500,
    ];

    fn width_off(self) -> usize {
        match self {
            YscfLayout::New | YscfLayout::Old | YscfLayout::V500 => 0x10,
            YscfLayout::V292 | YscfLayout::V263 | YscfLayout::V255 => 0x14,
        }
    }

    fn height_off(self) -> usize {
        self.width_off() + 4
    }

    fn title_len_off(self) -> usize {
        match self {
            YscfLayout::New => 0x4c,
            YscfLayout::Old | YscfLayout::V292 => 0x40,
            YscfLayout::V263 => 0x3c,
            YscfLayout::V255 => 0x30,
            YscfLayout::V500 => 0x58,
        }
    }

    fn title_off(self) -> usize {
        self.title_len_off() + 2
    }

    #[must_use]
    pub fn has_image_ext_order(self) -> bool {
        !matches!(self, YscfLayout::V255)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            YscfLayout::New => "new",
            YscfLayout::Old => "old",
            YscfLayout::V292 => "v292",
            YscfLayout::V263 => "v263",
            YscfLayout::V255 => "v255",
            YscfLayout::V500 => "v500",
        }
    }
}

fn limit(origin: &[u8], at: u64, what: &str) -> Diag {
    Diag::fatal(code::LIMIT, Boundary::Format)
        .at_data(origin, at)
        .with_detail(format!("{what} exceeds the representable range"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Yscf {
    pub version: u32,

    pub layout: YscfLayout,

    pub width: u32,

    pub height: u32,

    pub flag_18: u32,

    pub image_ext_order: [u8; 8],

    pub sound_ext_order: [u8; 4],

    pub flag_28: u32,

    pub switches: [u8; 8],

    pub file_priority_raw: [u32; 7],

    pub unknown_34: [u8; 0x14],

    pub unknown_48: u32,

    pub title: Vec<u8>,
}

impl Yscf {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        Self::parse_impl(buf, origin, false)
    }

    pub fn parse_lenient(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        Self::parse_impl(buf, origin, true)
    }

    pub(super) fn parse_impl(buf: &[u8], origin: &[u8], lenient: bool) -> Result<Self, Diag> {
        let header = read_header(buf, origin, b"YSCF")?;
        let mut accepted: Vec<Yscf> = Vec::new();
        let mut first_error: Option<Diag> = None;
        for layout in YscfLayout::ALL {
            if layout == YscfLayout::V500 && header.version < 0x1f4 {
                continue;
            }

            match parse_with_layout(buf, origin, header.version, layout, lenient) {
                Ok(y) => accepted.push(y),
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
        if lenient && accepted.len() > 1 {
            let non_empty: Vec<Yscf> = accepted.iter().filter(|y| !y.title.is_empty()).cloned().collect();
            if non_empty.len() == 1 {
                return Ok(non_empty.into_iter().next().expect("length 1"));
            }
        }
        match accepted.len() {
            1 => Ok(accepted.pop().expect("length 1")),
            0 => Err(first_error.unwrap_or_else(|| {
                Diag::fatal(code::YSCF_FIELD, Boundary::Format)
                    .at_data(origin, 0x10)
                    .with_detail("no structurally consistent header layout for yscfg.ybn")
            })),
            _ => {
                let names: Vec<&str> = accepted.iter().map(|y| y.layout.as_str()).collect();
                Err(Diag::fatal(code::YSCF_FIELD, Boundary::Format)
                    .at_data(origin, 0x10)
                    .with_detail(format!(
                        "multiple layouts close for yscfg.ybn ({}); no unique verdict",
                        names.join("/")
                    )))
            }
        }
    }
}
