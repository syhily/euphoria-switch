mod menu;
mod probes;
mod save;
mod screen;
mod story;

pub(super) use story::long_scenario;

use crate::perf::plan::Scenario;

pub(super) const VM_TASK_LOOP_NAME: &str = "vm-task-loop";

const SCENARIO_ORDER: &[&str] = &[
    "boot-title",
    "title-config",
    "dialogue",
    "s139-sprites",
    "log-scale",
    "save-storm",
    "movie",
    "menu-config",
    "save-page",
    "load-page",
    "qsave-qload",
    "log-page",
    "cgmode",
    "hover-buttons",
    "full-run",
    "idle",
];

pub(super) fn scenario_defs() -> Vec<Scenario> {
    let mut defs = story::story_scenarios();
    defs.extend(menu::menu_scenarios());
    defs.extend(screen::screen_scenarios());
    defs.extend(save::save_scenarios());
    defs.extend(probes::probes_scenarios());
    defs.push(crate::perf::plan::scenario(
        VM_TASK_LOOP_NAME,
        Vec::new(),
        vec![crate::perf::plan::Action::Wait {
            name: "vm-loop",
            frames: 1,
        }],
    ));
    let rank = |name: &str| SCENARIO_ORDER.iter().position(|n| *n == name).unwrap_or(usize::MAX);
    defs.sort_by_key(|def| rank(def.name));
    defs
}
