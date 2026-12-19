use crate::perf::plan::Action;
use crate::perf::plan::CONFIG_TABS;
use crate::perf::plan::Scenario;
use crate::perf::plan::scenario;
use crate::perf::plan::warm_game;
use crate::perf::plan::warm_title;

pub(super) fn menu_scenarios() -> Vec<Scenario> {
    vec![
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
    ]
}
