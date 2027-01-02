pub struct Screens {
    pub(crate) screen: (u32, u32),

    pub(crate) menu_code: i64,

    pub(crate) screen_state: crate::screen_state::ScreenState,

    pub(crate) screen_label_map: std::collections::BTreeMap<(u32, u32), crate::screen_state::ScreenTransition>,

    pub(crate) last_screen_site: Option<(u32, u32)>,
}

impl Screens {
    pub fn screen(&self) -> (u32, u32) {
        self.screen
    }
    pub fn set_screen(&mut self, width: u32, height: u32) {
        self.screen = (width, height);
    }
    pub(crate) fn menu_code(&self) -> i64 {
        self.menu_code
    }
    pub fn set_menu_code(&mut self, code: i64) {
        self.menu_code = code;
    }
}
