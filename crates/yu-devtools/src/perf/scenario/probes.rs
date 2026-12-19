use crate::perf::plan::ADVANCE;
use crate::perf::plan::Action;
use crate::perf::plan::CG_THUMBS;
use crate::perf::plan::CONFIG_TABS;
use crate::perf::plan::Scenario;
use crate::perf::plan::scenario;
use crate::perf::plan::warm_game;
use crate::perf::plan::warm_title;

pub(super) fn probes_scenarios() -> Vec<Scenario> {
    vec![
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
    ]
}
