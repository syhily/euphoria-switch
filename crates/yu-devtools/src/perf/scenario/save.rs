use crate::perf::plan::Action;
use crate::perf::plan::SAVE_SLOTS;
use crate::perf::plan::Scenario;
use crate::perf::plan::scenario;
use crate::perf::plan::warm_game;

pub(super) fn save_scenarios() -> Vec<Scenario> {
    vec![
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
    ]
}
