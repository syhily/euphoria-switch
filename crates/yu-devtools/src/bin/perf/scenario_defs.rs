use super::*;

pub(super) fn scenario_defs() -> Vec<Scenario> {
    vec![
        scenario(
            "boot-title",
            warm_title(),
            vec![
                Action::Wait {
                    name: "title-hold",
                    frames: 240,
                },
                Action::Shot {
                    name: "shot-title",
                    file: "boot-title.png",
                },
                Action::Audit {
                    name: "title",
                    anchor: None,
                },
            ],
        ),
        scenario(
            "title-config",
            warm_title(),
            vec![
                Action::Call {
                    name: "open-0",
                    label: b"ES.TITLE.BTN.CONFIG.ON",
                    frames: 120,
                },
                Action::ClickPoints {
                    name: "tabs-0",
                    points: CONFIG_TABS,
                    frames_each: 40,
                },
                Action::Call {
                    name: "close-0",
                    label: b"ES.CONFIG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle0",
                    anchor: Some("cycle"),
                },
                Action::Call {
                    name: "open-1",
                    label: b"ES.TITLE.BTN.CONFIG.ON",
                    frames: 120,
                },
                Action::Call {
                    name: "close-1",
                    label: b"ES.CONFIG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle1",
                    anchor: Some("cycle"),
                },
            ],
        ),
        scenario(
            "dialogue",
            warm_game(),
            vec![
                Action::Click {
                    name: "advance",
                    frames: 480,
                    every: 8,
                    x: ADVANCE.0,
                    y: ADVANCE.1,
                },
                Action::Hold {
                    name: "fast-forward",
                    button: "KEY_CTRL",
                    frames: 360,
                },
                Action::Click {
                    name: "advance-2",
                    frames: 240,
                    every: 8,
                    x: ADVANCE.0,
                    y: ADVANCE.1,
                },
                Action::Shot {
                    name: "shot-dialogue",
                    file: "dialogue.png",
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        scenario(
            "s139-sprites",
            warm_game(),
            vec![
                Action::Jump {
                    name: "jump-s139",
                    script: 139,
                    pc: 211,
                },
                Action::Click {
                    name: "intro-lines",
                    frames: 240,
                    every: 8,
                    x: ADVANCE.0,
                    y: ADVANCE.1,
                },
                Action::Shot {
                    name: "shot-s139",
                    file: "s139-sprites.png",
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        scenario(
            "log-scale",
            warm_game(),
            vec![
                Action::HoldClick {
                    name: "build-history",
                    button: "KEY_CTRL",
                    frames: 1500,
                    every: 12,
                    points: SCAN_POINTS,
                },
                Action::Audit {
                    name: "mid",
                    anchor: Some("scale"),
                },
                Action::Call {
                    name: "log",
                    label: b"ES.GAMEMAIN.BTN.LOG.ON",
                    frames: 120,
                },
                Action::Wheel {
                    name: "scroll-down",
                    frames: 90,
                    every: 6,
                    down: true,
                },
                Action::Call {
                    name: "back",
                    label: b"ES.LOG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "after",
                    anchor: Some("scale"),
                },
            ],
        ),
        scenario(
            "save-storm",
            warm_game(),
            vec![
                Action::Call {
                    name: "qsave-0",
                    label: b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
                    frames: 90,
                },
                Action::Audit {
                    name: "qs0",
                    anchor: Some("qs"),
                },
                Action::Call {
                    name: "qsave-1",
                    label: b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
                    frames: 90,
                },
                Action::Audit {
                    name: "qs1",
                    anchor: Some("qs"),
                },
                Action::Call {
                    name: "qsave-2",
                    label: b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
                    frames: 90,
                },
                Action::Audit {
                    name: "qs2",
                    anchor: Some("qs"),
                },
                Action::Call {
                    name: "qsave-3",
                    label: b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
                    frames: 90,
                },
                Action::Audit {
                    name: "qs3",
                    anchor: Some("qs"),
                },
            ],
        ),
        scenario(
            "movie",
            warm_game(),
            vec![
                Action::Jump {
                    name: "jump-movie",
                    script: 12,
                    pc: 0,
                },
                Action::Wait {
                    name: "play",
                    frames: 600,
                },
                Action::Shot {
                    name: "shot-movie",
                    file: "movie.png",
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        scenario(
            "menu-config",
            warm_game(),
            vec![
                Action::Call {
                    name: "menu-0",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "config-0",
                    label: b"ES.MENU.BTN.CONFIG.ON",
                    frames: 120,
                },
                Action::ClickPoints {
                    name: "tabs-0",
                    points: CONFIG_TABS,
                    frames_each: 40,
                },
                Action::Wheel {
                    name: "scroll-down",
                    frames: 90,
                    every: 6,
                    down: true,
                },
                Action::Wheel {
                    name: "scroll-up",
                    frames: 90,
                    every: 6,
                    down: false,
                },
                Action::Call {
                    name: "back-0",
                    label: b"ES.CONFIG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-back-0",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle0",
                    anchor: Some("cycle"),
                },
                Action::Call {
                    name: "menu-1",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "config-1",
                    label: b"ES.MENU.BTN.CONFIG.ON",
                    frames: 120,
                },
                Action::Call {
                    name: "back-1",
                    label: b"ES.CONFIG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-back-1",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle1",
                    anchor: Some("cycle"),
                },
                Action::Call {
                    name: "menu-2",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "config-2",
                    label: b"ES.MENU.BTN.CONFIG.ON",
                    frames: 120,
                },
                Action::Call {
                    name: "back-2",
                    label: b"ES.CONFIG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-back-2",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle2",
                    anchor: Some("cycle"),
                },
            ],
        ),
        scenario(
            "save-page",
            warm_game(),
            vec![
                Action::Call {
                    name: "menu-0",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "save-0",
                    label: b"ES.MENU.BTN.SAVE.ON",
                    frames: 120,
                },
                Action::Shot {
                    name: "shot-save",
                    file: "save-page.png",
                },
                Action::Hover {
                    name: "slots-hover",
                    points: SAVE_SLOTS,
                    frames_each: 12,
                },
                Action::Call {
                    name: "page-next-0",
                    label: b"ES.SAVE.BTN.PAGENEXT.ON",
                    frames: 45,
                },
                Action::Call {
                    name: "page-prev-0",
                    label: b"ES.SAVE.BTN.PAGEPREV.ON",
                    frames: 45,
                },
                Action::Call {
                    name: "plate-0",
                    label: b"ES.SAVE.BTN.PLATE.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "back-0",
                    label: b"ES.SAVE.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-back-0",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle0",
                    anchor: Some("cycle"),
                },
                Action::Call {
                    name: "menu-1",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "save-1",
                    label: b"ES.MENU.BTN.SAVE.ON",
                    frames: 120,
                },
                Action::Call {
                    name: "back-1",
                    label: b"ES.SAVE.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-back-1",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle1",
                    anchor: Some("cycle"),
                },
            ],
        ),
        scenario(
            "load-page",
            warm_game(),
            vec![
                Action::Call {
                    name: "qsave",
                    label: b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-0",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "load-0",
                    label: b"ES.MENU.BTN.LOAD.ON",
                    frames: 120,
                },
                Action::Shot {
                    name: "shot-load",
                    file: "load-page.png",
                },
                Action::Call {
                    name: "page-next-0",
                    label: b"ES.LOAD.BTN.PAGENEXT.ON",
                    frames: 45,
                },
                Action::Call {
                    name: "page-prev-0",
                    label: b"ES.LOAD.BTN.PAGEPREV.ON",
                    frames: 45,
                },
                Action::Call {
                    name: "back-0",
                    label: b"ES.LOAD.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-back-0",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "cycle0",
                    anchor: Some("cycle"),
                },
                Action::Call {
                    name: "menu-1",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "load-1",
                    label: b"ES.MENU.BTN.LOAD.ON",
                    frames: 120,
                },
                Action::Call {
                    name: "plate-load",
                    label: b"ES.LOAD.BTN.PLATE.ON",
                    frames: 150,
                },
                Action::Audit {
                    name: "loaded",
                    anchor: None,
                },
            ],
        ),
        scenario(
            "qsave-qload",
            warm_game(),
            vec![
                Action::Call {
                    name: "qsave",
                    label: b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
                    frames: 90,
                },
                Action::Call {
                    name: "qload-dialog",
                    label: b"ES.GAMEMAIN.BTN.QLOADDLG.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "qload-dialog-no",
                    label: b"ES.QLOAD.BTN.NO.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "qload",
                    label: b"ES.GAMEMAIN.BTN.QLOAD.ON.LEnd",
                    frames: 150,
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        scenario(
            "log-page",
            warm_game(),
            vec![
                Action::Call {
                    name: "log",
                    label: b"ES.GAMEMAIN.BTN.LOG.ON",
                    frames: 120,
                },
                Action::Wheel {
                    name: "scroll-down",
                    frames: 90,
                    every: 6,
                    down: true,
                },
                Action::Wheel {
                    name: "scroll-up",
                    frames: 60,
                    every: 6,
                    down: false,
                },
                Action::Call {
                    name: "back",
                    label: b"ES.LOG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        scenario(
            "cgmode",
            warm_game(),
            vec![
                Action::Call {
                    name: "open",
                    label: b"ES.GAMEMAIN.BTN.CGMODE.ON",
                    frames: 120,
                },
                Action::Shot {
                    name: "shot-cgmode",
                    file: "cgmode.png",
                },
                Action::Hover {
                    name: "thumbs",
                    points: CG_THUMBS,
                    frames_each: 15,
                },
                Action::ClickPoints {
                    name: "open-cg",
                    points: &[(560, 360)],
                    frames_each: 120,
                },
                Action::Call {
                    name: "view-back",
                    label: b"ES.CGMODE.BTN.VIEW.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "back",
                    label: b"ES.CGMODE.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        scenario(
            "hover-buttons",
            warm_game(),
            vec![
                Action::Hover {
                    name: "bottom-bar",
                    points: BOTTOM_BUTTONS,
                    frames_each: 20,
                },
                Action::Call {
                    name: "menu",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 45,
                },
                Action::Hover {
                    name: "menu-buttons",
                    points: MENU_BUTTONS,
                    frames_each: 20,
                },
                Action::Call {
                    name: "menu-back",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 60,
                },
                Action::Audit {
                    name: "after",
                    anchor: None,
                },
            ],
        ),
        scenario(
            "full-run",
            warm_title(),
            vec![
                Action::Call {
                    name: "title-config-open",
                    label: b"ES.TITLE.BTN.CONFIG.ON",
                    frames: 120,
                },
                Action::ClickPoints {
                    name: "title-config-tabs",
                    points: CONFIG_TABS,
                    frames_each: 40,
                },
                Action::Call {
                    name: "title-config-close",
                    label: b"ES.CONFIG.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Click {
                    name: "start-game",
                    frames: 520,
                    every: 10,
                    x: ADVANCE.0,
                    y: ADVANCE.1,
                },
                Action::Wait {
                    name: "enter-game",
                    frames: 60,
                },
                Action::Click {
                    name: "dialogue-advance",
                    frames: 480,
                    every: 8,
                    x: ADVANCE.0,
                    y: ADVANCE.1,
                },
                Action::Hold {
                    name: "dialogue-fast-forward",
                    button: "KEY_CTRL",
                    frames: 360,
                },
                Action::Click {
                    name: "dialogue-advance-2",
                    frames: 240,
                    every: 8,
                    x: ADVANCE.0,
                    y: ADVANCE.1,
                },
                Action::Call {
                    name: "cgmode-open",
                    label: b"ES.GAMEMAIN.BTN.CGMODE.ON",
                    frames: 120,
                },
                Action::Hover {
                    name: "cgmode-thumbs",
                    points: CG_THUMBS,
                    frames_each: 15,
                },
                Action::ClickPoints {
                    name: "cgmode-open-cg",
                    points: &[(560, 360)],
                    frames_each: 120,
                },
                Action::Call {
                    name: "cgmode-view-back",
                    label: b"ES.CGMODE.BTN.VIEW.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "cgmode-back",
                    label: b"ES.CGMODE.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-open",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "menu-save-open",
                    label: b"ES.MENU.BTN.SAVE.ON",
                    frames: 120,
                },
                Action::Shot {
                    name: "shot-save",
                    file: "full-run-save.png",
                },
                Action::ClickPoints {
                    name: "save-slot-1",
                    points: &[(130, 190)],
                    frames_each: 140,
                },
                Action::Call {
                    name: "menu-save-back",
                    label: b"ES.SAVE.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-back",
                    label: b"ES.MENU.BTN.BACK.ON",
                    frames: 90,
                },
                Action::Call {
                    name: "qsave",
                    label: b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
                    frames: 90,
                },
                Action::Call {
                    name: "menu-load-open",
                    label: b"ES.GAMEMAIN.BTN.MENU.ON",
                    frames: 60,
                },
                Action::Call {
                    name: "menu-load",
                    label: b"ES.MENU.BTN.LOAD.ON",
                    frames: 120,
                },
                Action::ClickPoints {
                    name: "load-slot-1",
                    points: &[(130, 190)],
                    frames_each: 55,
                },
                Action::ClickPoints {
                    name: "load-confirm",
                    points: &[(410, 382)],
                    frames_each: 260,
                },
                Action::Wait {
                    name: "after-load",
                    frames: 60,
                },
                Action::Audit {
                    name: "full-run",
                    anchor: None,
                },
            ],
        ),
        scenario(
            "idle",
            warm_game(),
            vec![
                Action::Audit {
                    name: "start",
                    anchor: Some("idle"),
                },
                Action::Wait {
                    name: "idle",
                    frames: 900,
                },
                Action::Audit {
                    name: "end",
                    anchor: Some("idle"),
                },
            ],
        ),
    ]
}

pub(super) fn long_scenario() -> Scenario {
    scenario(
        "story-scan",
        warm_game(),
        vec![
            Action::HoldClick {
                name: "fast-scan",
                button: "KEY_CTRL",
                frames: 3000,
                every: 12,
                points: SCAN_POINTS,
            },
            Action::Shot {
                name: "shot-scan",
                file: "story-scan.png",
            },
            Action::Audit {
                name: "after",
                anchor: None,
            },
        ],
    )
}
