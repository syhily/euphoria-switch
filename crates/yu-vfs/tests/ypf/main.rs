use yu_vfs::ypf::*;

mod compressed_open_prefix_inflates_tests;
mod loose_policy_ignores_arbitrary_tests;
mod name_len_table_is_an_involution_tests;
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
