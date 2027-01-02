pub(super) struct PointerState {
    pub(super) mouse_cursor_kind: i64,

    pub(super) mouse_cursor_asset: Vec<u8>,

    pub(super) mouse_cursor_hotspot: (u32, u32),

    pub(super) custom_cursor_bitmap: Option<(u32, u32, Vec<u8>, u32, u32)>,

    pub(super) custom_cursor_dirty: bool,

    pub(super) mouse_warp_req: (Option<i64>, Option<i64>),

    pub(super) pointer: (i64, i64),
}
