#[derive(Default)]
pub(crate) struct VmProfiler {
    pub(crate) commands: bool,
    pub(crate) ns: Vec<u64>,
    pub(crate) calls: u64,
    pub(crate) sample: u64,
    pub(crate) hits: Vec<u64>,
    pub(crate) varact_sites: std::collections::BTreeMap<(u32, u32), u64>,
    pub(crate) sites: rustc_hash::FxHashMap<(u8, u32, u32), u64>,
    pub(crate) varact_calls: u64,
    pub(crate) varact_init_calls: u64,
    pub(crate) varact_type_calls: u64,
    pub(crate) varact_ops: [u64; 8],
    pub(crate) varact_bytes: u64,
}
