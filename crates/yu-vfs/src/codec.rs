#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Cp932,
    Gbk,

    Big5,
}

impl Codec {
    pub const fn as_str(self) -> &'static str {
        match self {
            Codec::Cp932 => "cp932",
            Codec::Gbk => "gbk",
            Codec::Big5 => "big5",
        }
    }

    pub const fn is_lead(self, b: u8) -> bool {
        match self {
            Codec::Cp932 => (b >= 0x81 && b <= 0x9f) || (b >= 0xe0 && b <= 0xfc),
            Codec::Gbk | Codec::Big5 => b >= 0x81 && b <= 0xfe,
        }
    }

    pub const fn is_trail(self, b: u8) -> bool {
        match self {
            Codec::Cp932 => (b >= 0x40 && b <= 0x7e) || (b >= 0x80 && b <= 0xfc),
            Codec::Gbk => b >= 0x40 && b <= 0xfe && b != 0x7f,

            Codec::Big5 => (b >= 0x40 && b <= 0x7e) || (b >= 0xa1 && b <= 0xfe),
        }
    }

    pub fn to_format(self) -> yu_format::Codec {
        match self {
            Codec::Cp932 => yu_format::Codec::Cp932,
            Codec::Gbk => yu_format::Codec::Gbk,
            Codec::Big5 => yu_format::Codec::Big5,
        }
    }
}
