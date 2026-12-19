use yu_vfs::ypf::*;

mod loose_policy_tests;
mod name_table_tests;
mod prefix_tests;
const MODERN: YpfProfile = YpfProfile {
    index_size: IndexSizeMode::AbsoluteDataStart,
    entry_width: EntryWidth::Meta22,
    name_hash: HashAlg::Murmur2,
    data_hash: HashAlg::Murmur2,
    name_key: 0xff,
    len_map: LenMap::V000,
};
const LEGACY_CRC: YpfProfile = YpfProfile {
    index_size: IndexSizeMode::AbsoluteDataStart,
    entry_width: EntryWidth::Meta18,
    name_hash: HashAlg::Crc32,
    data_hash: HashAlg::Adler32,
    name_key: 0xff,
    len_map: LenMap::V000,
};
