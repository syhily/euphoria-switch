use crate::boot;
use crate::click;
use crate::ticks;

#[test]
#[ignore = "requires local game data"]
fn l_hold_key_ctrl_advances_story_text() {
    let (_saves, mut e) = boot("l-fast-forward");
    ticks(&mut e, 540);
    e.set_cursor(820, 405);
    for _ in 0..53 {
        ticks(&mut e, 2);
        e.set_input("MOUSE_L", true);
        ticks(&mut e, 1);
        e.set_input("MOUSE_L", false);
        ticks(&mut e, 7);
    }
    ticks(&mut e, 60);

    let pos0 = e
        .task_positions()
        .into_iter()
        .find(|(task, _, _)| task == "es.ScenarioScript")
        .map(|(_, script, pc)| (e.script_name(script), pc))
        .expect("es.ScenarioScript running");
    ticks(&mut e, 120);
    let pos_idle = e
        .task_positions()
        .into_iter()
        .find(|(task, _, _)| task == "es.ScenarioScript")
        .map(|(_, script, pc)| (e.script_name(script), pc))
        .expect("es.ScenarioScript still running");
    assert_eq!(pos0, pos_idle, "story text waits without input");

    e.set_input("KEY_CTRL", true);
    ticks(&mut e, 10);
    assert!(
        e.input_counter(17).unwrap_or(0) > 0,
        "held KEY_CTRL drives the engine CTRL counter > 0"
    );
    ticks(&mut e, 170);
    e.set_input("KEY_CTRL", false);
    let pos_l = e
        .task_positions()
        .into_iter()
        .find(|(task, _, _)| task == "es.ScenarioScript")
        .map(|(_, script, pc)| (e.script_name(script), pc))
        .expect("es.ScenarioScript still running after L");
    assert_ne!(
        pos_idle, pos_l,
        "holding L (KEY_CTRL) advances past the story text wait"
    );
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
}

#[test]
#[ignore = "requires local game data"]
fn quick_save_label_opens_confirmation_and_writes_qsave_slot() {
    let (saves, mut e) = boot("quick-save-label");
    ticks(&mut e, 540);
    e.set_cursor(820, 405);
    for _ in 0..53 {
        ticks(&mut e, 2);
        e.set_input("MOUSE_L", true);
        ticks(&mut e, 1);
        e.set_input("MOUSE_L", false);
        ticks(&mut e, 7);
    }
    ticks(&mut e, 60);
    assert!(
        e.call_task_at_label("es.IDBtnTask", b"ES.GAMEMAIN.BTN.QSAVE.ON")
            .unwrap()
    );
    ticks(&mut e, 90);
    assert!(
        !saves.0.join("save10001.sd").is_file(),
        "confirmation dialog precedes writing"
    );
    click(&mut e, 425, 373, 180);
    assert!(
        saves.0.join("save10001.sd").is_file(),
        "clicking OK writes the quick-save slot"
    );
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
}

fn tap_key(e: &mut yu_engine::engine::Engine, key: &str) {
    e.set_input(key, true);
    ticks(e, 2);
    e.set_input(key, false);
    ticks(e, 6);
}

fn has_visible_layer(e: &yu_engine::engine::Engine, needle: &str) -> bool {
    e.last_frame().is_some_and(|frame| {
        frame
            .layers
            .iter()
            .any(|layer| layer.visible && layer.alpha > 0 && layer.id.display().contains(needle))
    })
}

fn enter_story(e: &mut yu_engine::engine::Engine) {
    ticks(e, 540);
    e.set_cursor(820, 405);
    for _ in 0..53 {
        ticks(e, 2);
        tap_key(e, "MOUSE_L");
        ticks(e, 7);
    }
    ticks(e, 60);
}

fn var_at(e: &yu_engine::engine::Engine, id: u16) -> Option<i64> {
    e.read_variable(yu_model::value::VarRef::new(yu_model::value::VarSpace::At, id), &[])
        .and_then(|r| r.ok())
        .and_then(|v| v.as_int())
}

#[test]
#[ignore = "requires local game data"]
fn native_hotkey_pulses_toggle_auto_log_and_help() {
    let (_saves, mut e) = boot("hotkey-pulses");
    enter_story(&mut e);
    assert_eq!(var_at(&e, 1121), Some(0), "auto mode starts off in story");

    e.pulse_input("KEY_A");
    ticks(&mut e, 30);
    assert_eq!(
        var_at(&e, 1121),
        Some(1),
        "pulsing KEY_A (R3 binding) enables auto mode"
    );
    e.pulse_input("KEY_A");
    ticks(&mut e, 30);
    assert_eq!(var_at(&e, 1121), Some(0), "pulsing KEY_A again turns auto mode off");

    e.pulse_input("KEY_BS");
    ticks(&mut e, 60);
    assert!(
        has_visible_layer(&e, "LOG.BTN"),
        "pulsing KEY_BS (L3 binding) opens backlog"
    );
    e.pulse_input("KEY_BS");
    ticks(&mut e, 60);
    assert!(!has_visible_layer(&e, "LOG.BTN"), "pulsing KEY_BS again closes backlog");

    e.pulse_input("KEY_H");
    ticks(&mut e, 60);
    assert!(has_visible_layer(&e, "HELP.BG"), "KEY_H opens shortcut help");
    e.set_input("KEY_BS", true);
    ticks(&mut e, 2);
    e.set_input("KEY_BS", false);
    ticks(&mut e, 60);
    assert!(
        !has_visible_layer(&e, "HELP.BG"),
        "KEY_BS (B remapped while help is open) closes shortcut help"
    );

    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
}

#[test]
#[ignore = "requires local game data"]
fn quick_save_and_quick_load_confirm_via_second_action() {
    let (saves, mut e) = boot("quick-load-second-press");
    enter_story(&mut e);

    assert!(
        e.call_task_at_label("es.IDBtnTask", b"ES.GAMEMAIN.BTN.QSAVE.ON")
            .unwrap()
    );
    ticks(&mut e, 60);
    assert!(
        has_visible_layer(&e, "ES.QSAVE.BTN.YES"),
        "QSAVE opens confirmation dialog"
    );
    assert!(e.call_task_at_label("es.IDBtnTask", b"ES.QSAVE.BTN.YES.ON").unwrap());
    ticks(&mut e, 120);
    assert!(
        !has_visible_layer(&e, "ES.QSAVE.BTN.YES"),
        "QSAVE YES label closes dialog"
    );
    assert!(
        saves.0.join("save10001.sd").is_file(),
        "QSAVE YES label writes quick-save slot"
    );

    let qsave_pc = e
        .task_positions()
        .into_iter()
        .find(|(t, _, _)| t == "es.ScenarioScript")
        .map(|(_, _, pc)| pc)
        .expect("ScenarioScript running");
    for _ in 0..6 {
        tap_key(&mut e, "KEY_ENTER");
        ticks(&mut e, 12);
    }
    let later_pc = e
        .task_positions()
        .into_iter()
        .find(|(t, _, _)| t == "es.ScenarioScript")
        .map(|(_, _, pc)| pc)
        .expect("ScenarioScript still running");
    assert!(
        later_pc > qsave_pc,
        "story advanced after quick save: {qsave_pc} -> {later_pc}"
    );

    e.pulse_input("KEY_L");
    ticks(&mut e, 60);
    assert!(
        has_visible_layer(&e, "ES.QLOADCONF.BTN.YES"),
        "pulsing KEY_L (ZL binding) opens quick-load confirmation"
    );

    assert!(
        e.call_task_at_label("es.IDBtnTask", b"ES.QLOADCONF.BTN.YES.ON")
            .unwrap()
    );
    ticks(&mut e, 180);
    assert!(
        !has_visible_layer(&e, "ES.QLOADCONF.BTN.YES"),
        "quick-load confirmation closes after YES"
    );
    let restored_pc = e
        .task_positions()
        .into_iter()
        .find(|(t, _, _)| t == "es.ScenarioScript")
        .map(|(_, _, pc)| pc)
        .expect("ScenarioScript running after quick load");
    assert_eq!(
        restored_pc, qsave_pc,
        "quick load restores quick-saved script PC {qsave_pc}, got {restored_pc}"
    );

    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
}

#[test]
#[ignore = "requires local game data"]
fn skip_prevsel_and_enter_native_hotkeys_fire() {
    let (_saves, mut e) = boot("native-skip-prevsel-enter");
    enter_story(&mut e);

    let trace_path = _saves.0.join("keys.tsv");
    e.set_vm_compact_trace(Some(&trace_path), &[]);
    e.pulse_input("KEY_N");
    ticks(&mut e, 20);
    e.pulse_input("KEY_P");
    ticks(&mut e, 20);
    e.pulse_input("KEY_ENTER");
    ticks(&mut e, 20);
    e.set_vm_compact_trace(None, &[]);

    let trace = std::fs::read_to_string(&trace_path).unwrap_or_default();
    let has_pc = |sno: u32, lo: u32, hi: u32| {
        trace.lines().any(|line| {
            let mut cols = line.split('\t');
            let s: u32 = cols.next().and_then(|v| v.parse().ok()).unwrap_or(u32::MAX);
            let pc: u32 = cols.next().and_then(|v| v.parse().ok()).unwrap_or(u32::MAX);
            s == sno && (lo..=hi).contains(&pc)
        })
    };
    assert!(
        has_pc(56, 507, 508),
        "KEY_N (ZR binding) runs ES.GAMEMAIN.BTN.SKIP.ON (s56 pc 507)"
    );
    assert!(
        has_pc(56, 496, 498),
        "KEY_P (right-stick left binding) runs ES.GAMEMAIN.BTN.PREVSEL.ON (s56 pc 496)"
    );

    if has_visible_layer(&e, "ES.PREVSELCONF.BTN.YES") {
        e.set_input("MOUSE_R", true);
        ticks(&mut e, 2);
        e.set_input("MOUSE_R", false);
        ticks(&mut e, 60);
        assert!(
            !has_visible_layer(&e, "ES.PREVSELCONF.BTN.YES"),
            "B (MOUSE_R) cancels PREVSEL dialog"
        );
    }
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
}
