pub mod vfs;

pub const ALL_CODES: &[&str] = &[
    vfs::MISSING,
    vfs::NOT_DIR,
    vfs::PATH,
    vfs::PATH_COLLISION,
    vfs::IO,
    vfs::YPF_BAD_MAGIC,
    vfs::YPF_BAD_VERSION,
    vfs::YPF_BAD_HEADER,
    vfs::YPF_BAD_INDEX,
    vfs::YPF_UNKNOWN_DIALECT,
    vfs::YPF_UNSUPPORTED,
    vfs::YPF_DECOMPRESS,
    vfs::YPF_BAD_ENTRY,
    vfs::YPF_HASH_MISMATCH,
    vfs::YPF_CHECKSUM,
    vfs::YPF_AMBIGUOUS_KEY,
    vfs::YPF_DUPLICATE_NAME,
    vfs::YPF_ALIAS_COLLISION,
];

pub fn is_registered(code: &str) -> bool {
    ALL_CODES.contains(&code)
}
