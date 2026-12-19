use crate::perf::plan::ADVANCE;
use crate::perf::plan::Action;
use crate::perf::plan::SCAN_POINTS;
use crate::perf::plan::Scenario;
use crate::perf::plan::scenario;
use crate::perf::plan::warm_game;
use crate::perf::plan::warm_title;

pub(super) fn story_scenarios() -> Vec<Scenario> {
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

pub(crate) fn long_scenario() -> Scenario {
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
