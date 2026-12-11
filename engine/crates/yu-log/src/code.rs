pub mod vfs {
   
    pub const MISSING: &str = "vfs.missing";
   
    pub const NOT_DIR: &str = "vfs.not_dir";
   
    pub const PATH: &str = "vfs.path";
   
    pub const PATH_COLLISION: &str = "vfs.path.collision";
   
    pub const IO: &str = "vfs.io";

   
    pub const YPF_BAD_MAGIC: &str = "vfs.ypf.bad_magic";
   
    pub const YPF_BAD_VERSION: &str = "vfs.ypf.bad_version";
   
    pub const YPF_BAD_HEADER: &str = "vfs.ypf.bad_header";
   
    pub const YPF_BAD_INDEX: &str = "vfs.ypf.bad_index";
   
    pub const YPF_UNKNOWN_DIALECT: &str = "vfs.ypf.unknown_dialect";
   
    pub const YPF_UNSUPPORTED: &str = "vfs.ypf.unsupported";
   
    pub const YPF_DECOMPRESS: &str = "vfs.ypf.decompress";
   
    pub const YPF_BAD_ENTRY: &str = "vfs.ypf.bad_entry";
   
    pub const YPF_HASH_MISMATCH: &str = "vfs.ypf.hash_mismatch";
   
    pub const YPF_CHECKSUM: &str = "vfs.ypf.checksum";
   
    pub const YPF_AMBIGUOUS_KEY: &str = "vfs.ypf.ambiguous_key";
   
    pub const YPF_DUPLICATE_NAME: &str = "vfs.ypf.duplicate_name";
   
    pub const YPF_ALIAS_COLLISION: &str = "vfs.ypf.alias_collision";
}

pub mod log {
   
    pub const IO: &str = "log.io";
   
    pub const JSON: &str = "log.json";
}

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
    log::IO,
    log::JSON,
];

pub fn is_registered(code: &str) -> bool {
    ALL_CODES.contains(&code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn codes_are_unique() {
        let mut seen = BTreeSet::new();
        for code in ALL_CODES {
            assert!(seen.insert(*code), "duplicate code: {code}");
        }
    }

    #[test]
    fn codes_have_namespace_prefix() {
        for code in ALL_CODES {
            assert!(
                code.starts_with("vfs.") || code.starts_with("log."),
                "code lacks registered namespace: {code}"
            );
        }
    }
}
