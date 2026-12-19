#[derive(Clone)]
pub(super) enum Action {
    Wait {
        name: &'static str,
        frames: u32,
    },

    Click {
        name: &'static str,
        frames: u32,
        every: u32,
        x: i64,
        y: i64,
    },

    ClickPoints {
        name: &'static str,
        points: &'static [(i64, i64)],
        frames_each: u32,
    },

    Hover {
        name: &'static str,
        points: &'static [(i64, i64)],
        frames_each: u32,
    },

    Wheel {
        name: &'static str,
        frames: u32,
        every: u32,
        down: bool,
    },

    Hold {
        name: &'static str,
        button: &'static str,
        frames: u32,
    },

    HoldClick {
        name: &'static str,
        button: &'static str,
        frames: u32,
        every: u32,
        points: &'static [(i64, i64)],
    },

    Call {
        name: &'static str,
        label: &'static [u8],
        frames: u32,
    },

    Jump {
        name: &'static str,
        script: u32,
        pc: u32,
    },

    Shot {
        name: &'static str,
        file: &'static str,
    },

    Audit {
        name: &'static str,
        anchor: Option<&'static str>,
    },
}

pub(super) struct StepDef {
    pub(super) action: Action,

    pub(super) transition: bool,
    pub(super) warm: bool,
}

pub(super) struct Scenario {
    pub(super) name: &'static str,
    pub(super) steps: Vec<StepDef>,
}

pub(super) fn step(action: Action) -> StepDef {
    let transition = matches!(action, Action::Call { .. });
    StepDef {
        action,
        transition,
        warm: false,
    }
}

pub(super) fn scenario(name: &'static str, warm: Vec<Action>, steps: Vec<Action>) -> Scenario {
    let mut all = Vec::with_capacity(warm.len() + steps.len());
    all.extend(warm.into_iter().map(|action| {
        let transition = matches!(action, Action::Call { .. });
        StepDef {
            action,
            transition,
            warm: true,
        }
    }));
    all.extend(steps.into_iter().map(step));
    Scenario { name, steps: all }
}

pub(super) const ADVANCE: (i64, i64) = (820, 405);
pub(super) const CONFIG_TABS: &[(i64, i64)] = &[(240, 45), (392, 45), (548, 45), (724, 45)];
pub(super) const BOTTOM_BUTTONS: &[(i64, i64)] = &[
    (320, 740),
    (420, 740),
    (520, 740),
    (620, 740),
    (720, 740),
    (820, 740),
    (920, 740),
];

pub(super) const SCAN_POINTS: &[(i64, i64)] = &[ADVANCE, (500, 287), (500, 363)];

pub(super) const SAVE_SLOTS: &[(i64, i64)] = &[
    (130, 190),
    (610, 190),
    (130, 285),
    (610, 285),
    (130, 385),
    (610, 385),
    (130, 480),
    (610, 480),
    (130, 570),
    (610, 570),
];
pub(super) const CG_THUMBS: &[(i64, i64)] = &[
    (160, 190),
    (360, 190),
    (560, 190),
    (760, 190),
    (160, 360),
    (360, 360),
    (560, 360),
    (760, 360),
    (160, 530),
    (360, 530),
    (560, 530),
    (760, 530),
];
pub(super) const MENU_BUTTONS: &[(i64, i64)] = &[(760, 390), (760, 440), (760, 490), (760, 550), (760, 610)];

pub(super) fn warm_title() -> Vec<Action> {
    vec![
        Action::Wait {
            name: "warm-boot",
            frames: 420,
        },
        Action::Wait {
            name: "warm-title-idle",
            frames: 120,
        },
    ]
}

pub(super) fn warm_game() -> Vec<Action> {
    let mut warm = warm_title();
    warm.push(Action::Click {
        name: "warm-start",
        frames: 520,
        every: 10,
        x: ADVANCE.0,
        y: ADVANCE.1,
    });
    warm.push(Action::Wait {
        name: "warm-enter",
        frames: 60,
    });
    warm
}
