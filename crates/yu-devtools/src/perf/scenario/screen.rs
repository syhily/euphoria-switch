use crate::perf::plan::Action;
use crate::perf::plan::BOTTOM_BUTTONS;
use crate::perf::plan::CG_THUMBS;
use crate::perf::plan::MENU_BUTTONS;
use crate::perf::plan::SCAN_POINTS;
use crate::perf::plan::Scenario;
use crate::perf::plan::scenario;
use crate::perf::plan::warm_game;

pub(super) fn screen_scenarios() -> Vec<Scenario> {
    vec![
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
    ]
}
