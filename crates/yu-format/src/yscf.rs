mod yscf_group;
pub use yscf_group::Yscf;
mod parse_with_layout;
use parse_with_layout::parse_with_layout;

use crate::code;
use crate::container::{read_header, truncated, u16_at, u32_at};
use yu_diag::{Boundary, Diag};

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
