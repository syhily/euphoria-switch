use crate::ypf::ENTRY_META_LEN;
use crate::ypf::HEADER_LEN;
use crate::ypf::MAX_INDEX_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HashAlg {
    Crc32,
    Adler32,
}

impl HashAlg {
    pub fn as_str(self) -> &'static str {
        match self {
            HashAlg::Crc32 => "crc32",
            HashAlg::Adler32 => "adler32",
        }
    }

    pub(super) fn hash(self, data: &[u8]) -> u32 {
        match self {
            HashAlg::Crc32 => crate::ypf::crc32(data),
            HashAlg::Adler32 => crate::ypf::adler32(data),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YpfProfile {
    pub name_hash: HashAlg,
    pub data_hash: HashAlg,
    pub name_key: u8,
}

impl YpfProfile {
    pub(crate) fn meta_len(self) -> usize {
        ENTRY_META_LEN
    }

    pub fn describe(self) -> String {
        format!(
            "index=AbsoluteDataStart meta={} name={} data={} key={:#04x}",
            self.meta_len(),
            self.name_hash.as_str(),
            self.data_hash.as_str(),
            self.name_key
        )
    }
}

pub const YPF_PROFILE: YpfProfile = YpfProfile {
    name_hash: HashAlg::Crc32,
    data_hash: HashAlg::Adler32,
    name_key: 0xff,
};

pub(super) fn index_len_for(dir_or_index: u32, file_len: u64) -> Option<usize> {
    let len = (dir_or_index as usize).checked_sub(HEADER_LEN)?;
    if len == 0 || len > MAX_INDEX_BYTES {
        return None;
    }
    if HEADER_LEN as u64 + len as u64 > file_len {
        return None;
    }
    Some(len)
}
