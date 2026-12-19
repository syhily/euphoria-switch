use yu_vfs::ypf::*;

pub(crate) const MODERN: YpfProfile = YpfProfile {
    index_size: IndexSizeMode::AbsoluteDataStart,
    entry_width: EntryWidth::Meta22,
    name_hash: HashAlg::Murmur2,
    data_hash: HashAlg::Murmur2,
    name_key: 0xff,
    len_map: LenMap::V000,
};

pub(crate) const LEGACY_CRC: YpfProfile = YpfProfile {
    index_size: IndexSizeMode::AbsoluteDataStart,
    entry_width: EntryWidth::Meta18,
    name_hash: HashAlg::Crc32,
    data_hash: HashAlg::Adler32,
    name_key: 0xff,
    len_map: LenMap::V000,
};
