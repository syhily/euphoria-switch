use super::*;

pub(super) fn decode_back_map(codec: Codec) -> &'static HashMap<char, u16> {
    static MAPS: [OnceLock<HashMap<char, u16>>; 5] = [const { OnceLock::new() }; 5];
    let index = match codec {
        Codec::Cp932 => 0,
        Codec::Gbk => 1,
        Codec::Big5 => 2,
        Codec::Cp949 => 3,
        Codec::Cp1252 => 4,
        Codec::Utf8 => unreachable!("UTF-8 is never encoded through a code page map"),
    };
    MAPS[index].get_or_init(|| {
        let mut map = HashMap::new();
        for lead in 0x80u8..=0xff {
            if let Some((ch, _)) = codec.next_char(&[lead], 0) {
                map.entry(ch).or_insert(u16::from(lead));
            }
            if !codec.is_lead(lead) {
                continue;
            }
            for trail in 0x00u8..=0xff {
                if let Some((ch, _)) = codec.next_char(&[lead, trail], 0) {
                    map.entry(ch)
                        .or_insert(u16::from(lead) | (u16::from(trail) << 8));
                }
            }
        }
        map
    })
}
