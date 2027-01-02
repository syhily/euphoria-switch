pub struct PointerState {
    pub(super) mouse_cursor_kind: i64,

    pub(super) mouse_cursor_asset: Vec<u8>,

    pub(super) mouse_cursor_hotspot: (u32, u32),

    pub(super) custom_cursor_bitmap: Option<(u32, u32, Vec<u8>, u32, u32)>,

    pub(super) custom_cursor_dirty: bool,

    pub(super) mouse_warp_req: (Option<i64>, Option<i64>),

    pub(super) pointer: (i64, i64),
}

impl PointerState {
    pub(crate) fn pointer(&self) -> (i64, i64) {
        self.pointer
    }
    pub fn set_pointer(&mut self, x: i64, y: i64) {
        self.pointer = (x, y);
    }
    pub fn mouse_cursor_info(&self) -> (i64, &[u8], (u32, u32)) {
        (
            self.mouse_cursor_kind,
            &self.mouse_cursor_asset,
            self.mouse_cursor_hotspot,
        )
    }
    pub fn take_mouse_warp(&mut self) -> (Option<i64>, Option<i64>) {
        std::mem::take(&mut self.mouse_warp_req)
    }
    pub fn custom_cursor_snapshot(&self) -> Option<(u32, u32, Vec<u8>, u32, u32)> {
        self.custom_cursor_bitmap.clone()
    }
    pub fn custom_cursor_dirty(&self) -> bool {
        self.custom_cursor_dirty
    }
    pub fn clear_custom_cursor_dirty(&mut self) {
        self.custom_cursor_dirty = false;
    }
}
