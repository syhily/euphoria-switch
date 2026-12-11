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

   
    pub(crate) fn to_format(self) -> yu_format::Codec {
        match self {
            Codec::Cp932 => yu_format::Codec::Cp932,
            Codec::Gbk => yu_format::Codec::Gbk,
            Codec::Big5 => yu_format::Codec::Big5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cp932_halfwidth_kana_is_not_a_lead() {
        assert!(!Codec::Cp932.is_lead(0xa1));
        assert!(!Codec::Cp932.is_lead(0xdf));
        assert!(Codec::Cp932.is_lead(0x81));
        assert!(Codec::Cp932.is_lead(0xe0));
        assert!(!Codec::Cp932.is_lead(0xfd));
    }

    #[test]
    fn gbk_covers_0x81_through_0xfe() {
        assert!(Codec::Gbk.is_lead(0x81));
        assert!(Codec::Gbk.is_lead(0xfe));
        assert!(!Codec::Gbk.is_lead(0x80));
        assert!(!Codec::Gbk.is_lead(0xff));
    }

    #[test]
    fn cp932_backslash_can_be_a_trail_byte() {
        assert!(Codec::Cp932.is_trail(0x5c));
        assert!(Codec::Gbk.is_trail(0x5c));
        assert!(Codec::Big5.is_trail(0x5c), "Big5 trail bytes include 0x40..=0x7E");
    }

    #[test]
    fn big5_shares_gbk_lead_range_but_not_trail_holes() {
        assert!(Codec::Big5.is_lead(0x81));
        assert!(Codec::Big5.is_lead(0xfe));
        assert!(!Codec::Big5.is_lead(0x80));
       
        assert!(!Codec::Big5.is_trail(0x80));
        assert!(!Codec::Big5.is_trail(0xa0));
        assert!(Codec::Big5.is_trail(0xa1));
        assert!(Codec::Big5.is_trail(0xfe));
        assert_eq!(Codec::Big5.to_format(), yu_format::Codec::Big5);
    }
}
