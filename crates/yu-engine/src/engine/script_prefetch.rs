pub(crate) struct ScriptPrefetch {
    pub(crate) prefetch_scripts: Vec<u32>,

    pub(crate) prefetch_scripts_scratch: Vec<u32>,

    pub(crate) last_prefetch_scan_frame: u64,
}
