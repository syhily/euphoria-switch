use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenKind {
    Title,
    GameMain,
    Menu,
    Config,
    FontSelect,
    Save,
    Load,
    QuickSave,
    QuickLoad,
    PrevSelect,
    Log,
    TitleConfirm,
    EndConfirm,
}

impl ScreenKind {
    pub(crate) fn is_overlay(self) -> bool {
        !matches!(self, Self::Title | Self::GameMain)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenTransition {
    Active(ScreenKind),
    Return,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenState {
    base: ScreenKind,
    overlay: Option<ScreenKind>,
    last_frame: u64,
}

impl Default for ScreenState {
    fn default() -> Self {
        Self {
            base: ScreenKind::Title,
            overlay: None,
            last_frame: 0,
        }
    }
}

impl ScreenState {
    pub fn base(&self) -> ScreenKind {
        self.base
    }

    pub fn overlay(&self) -> Option<ScreenKind> {
        self.overlay
    }

    pub fn current(&self) -> Option<ScreenKind> {
        self.overlay.or(Some(self.base)).filter(|s| s.is_overlay())
    }

    pub fn apply(&mut self, event: ScreenTransition, frame: u64) {
        self.last_frame = frame;
        match event {
            ScreenTransition::Active(ScreenKind::Title) => {
                self.base = ScreenKind::Title;
                self.overlay = None;
            }
            ScreenTransition::Active(ScreenKind::GameMain) => {
                self.base = ScreenKind::GameMain;
                self.overlay = None;
            }
            ScreenTransition::Active(kind) => {
                self.overlay = Some(kind);
            }
            ScreenTransition::Return => {
                self.overlay = None;
            }
        }
    }

    pub fn expire_stale(&mut self, frame: u64) {
        if self.overlay.is_some() && frame.saturating_sub(self.last_frame) > 180 {
            self.overlay = None;
        }
    }

    pub fn reset(&mut self) {
        self.base = ScreenKind::Title;
        self.overlay = None;
        self.last_frame = 0;
    }
}

const ACTIVE_LABELS: &[(&[u8], ScreenKind)] = &[
    (b"ES.TITLE.LOOP", ScreenKind::Title),
    (b"ES.GAMEMAIN.LOOP", ScreenKind::GameMain),
    (b"ES.MENU.LOOP", ScreenKind::Menu),
    (b"ES.CONFIG.LOOP", ScreenKind::Config),
    (b"ES.CONFIGSELFONT.LOOP", ScreenKind::FontSelect),
    (b"ES.SAVE.LOOP", ScreenKind::Save),
    (b"ES.LOAD.LOOP", ScreenKind::Load),
    (b"ES.QSAVE.LOOP", ScreenKind::QuickSave),
    (b"ES.QLOADCONF.LOOP", ScreenKind::QuickLoad),
    (b"ES.PREVSELCONF.LOOP", ScreenKind::PrevSelect),
    (b"ES.LOG.LOOP", ScreenKind::Log),
    (b"ES.TITLECONF.LOOP", ScreenKind::TitleConfirm),
    (b"ES.ENDCONF.LOOP", ScreenKind::EndConfirm),
];

const RETURN_LABELS: &[&[u8]] = &[b"es.S.RETURN", b"es.S.RETURN.NUM", b"es.S.RETURN.LBL"];

pub fn screen_transition_labels() -> Vec<(&'static [u8], ScreenTransition)> {
    let mut out = Vec::new();
    for &(name, kind) in ACTIVE_LABELS {
        out.push((name, ScreenTransition::Active(kind)));
    }
    for &name in RETURN_LABELS {
        out.push((name, ScreenTransition::Return));
    }
    out
}

pub fn build_screen_label_map(
    mut resolve: impl FnMut(&[u8]) -> Option<(u32, u32)>,
) -> BTreeMap<(u32, u32), ScreenTransition> {
    let mut map = BTreeMap::new();
    for (name, event) in screen_transition_labels() {
        if let Some(site) = resolve(name) {
            map.entry(site).or_insert(event);
        }
    }
    map
}

impl crate::vm::Vm {
    pub fn screen_state(&self) -> &ScreenState {
        &self.screens.screen_state
    }

    pub(crate) fn note_screen_frame(&mut self, frame: u64) {
        self.screens.screen_state.expire_stale(frame);
    }

    pub fn note_screen_site(&mut self, script_id: u32, pc: u32) {
        self.note_screen_site_at(script_id, pc, self.scheduler().frame());
    }

    pub(crate) fn note_screen_site_at(&mut self, script_id: u32, pc: u32, frame: u64) {
        let site = (script_id, pc);
        if self.screens.last_screen_site == Some(site) {
            return;
        }
        self.screens.last_screen_site = Some(site);
        if let Some(&event) = self.screens.screen_label_map.get(&site) {
            self.screens.screen_state.apply(event, frame);
        }
    }
}
