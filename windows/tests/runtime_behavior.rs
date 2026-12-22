#![allow(clippy::unwrap_used)]

use euphoria_windows as _;
use yu_engine::engine::Backend;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::Lifecycle;
use yu_engine::patch::PatchSelection;
use yu_engine::project::Project;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

fn boot(name: &str) -> Engine {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let game = root.join("game");
    let mut proj = Project::discover(&game, None).unwrap();
    proj.clear_update_packs();
    let yusub_path = root.join("target/windows-build/localization.yusub");
    let yusub = std::fs::read(&yusub_path).unwrap_or_else(|e| {
        panic!(
            "missing precompiled yusub at {} (run tools/build/build-windows.sh or yu-yusub): {e}",
            yusub_path.display()
        )
    });
    let opts = EngineOptions {
        backend: Backend::Soft,
        render: false,
        save_root: Some(root.join(format!("target/bt-save-{name}-{}", std::process::id()))),
        script_key: Some(yu_engine::SCRIPT_KEY),
        patch: PatchSelection::parse("tunnel").unwrap(),
        yusub: Some(yusub),
        ..EngineOptions::default()
    };
    let mut e = Engine::new(proj, opts).unwrap();
    reach_story(&mut e);
    e
}

fn ticks(e: &mut Engine, n: usize) {
    for _ in 0..n {
        e.tick().unwrap();
    }
}

fn reach_story(e: &mut Engine) {
    ticks(e, 540);
    e.set_cursor(820, 405);
    for _ in 0..53 {
        ticks(e, 2);
        e.set_input("MOUSE_L", true);
        ticks(e, 1);
        e.set_input("MOUSE_L", false);
        ticks(e, 7);
    }
    ticks(e, 60);
}

fn press(e: &mut Engine, key: &str) {
    e.set_input(key, true);
    ticks(e, 2);
    e.set_input(key, false);
    ticks(e, 8);
}

fn story_pos(e: &Engine) -> Option<(String, u32)> {
    e.task_positions()
        .into_iter()
        .find(|(t, _, _)| t == "es.ScenarioScript")
        .map(|(_, s, pc)| (e.script_name(s), pc))
}

fn decode_text(e: &Engine, bytes: &[u8]) -> String {
    if let Some(t) = e.text_tunnel() {
        let (chars, _) = yu_format::text::TextCodec::with_tunnel(yu_format::Codec::Cp932, &t).decode_lossy(bytes);
        return chars.into_iter().collect();
    }
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
#[ignore = "requires local game data"]
fn windows_story_shortcuts_and_alt_enter_match_original() {
    let mut e = boot("story");
    let p0 = story_pos(&e).expect("in story");
    ticks(&mut e, 60);
    assert_eq!(story_pos(&e), Some(p0.clone()), "story waits without input");
    press(&mut e, "KEY_ENTER");
    ticks(&mut e, 30);
    assert_ne!(story_pos(&e), Some(p0), "KEY_ENTER advances story");

    let p0 = story_pos(&e).unwrap();
    e.set_input("KEY_CTRL", true);
    ticks(&mut e, 40);
    assert!(e.input_counter(17).unwrap_or(0) > 0, "CTRL counter > 0");
    e.set_input("KEY_CTRL", false);
    ticks(&mut e, 20);
    assert_ne!(story_pos(&e), Some(p0), "Ctrl hold advances story");

    press(&mut e, "KEY_H");
    ticks(&mut e, 40);
    let help_open = e
        .gfx_state()
        .unwrap()
        .layer(&yu_gfx::LayerId::new(b":/W0/HELP.BG"))
        .is_some()
        || e.task_positions()
            .iter()
            .any(|(_, s, p)| *s == 18 && (465..501).contains(p));
    assert!(help_open, "H opens help screen");
    press(&mut e, "KEY_H");
    ticks(&mut e, 30);
    let help_open2 = e
        .gfx_state()
        .unwrap()
        .layer(&yu_gfx::LayerId::new(b":/W0/HELP.BG"))
        .is_some()
        || e.task_positions()
            .iter()
            .any(|(_, s, p)| *s == 18 && (474..501).contains(p));
    assert!(!help_open2, "H closes help screen");

    press(&mut e, "KEY_F12");
    ticks(&mut e, 30);
    let help_open3 = e
        .gfx_state()
        .unwrap()
        .layer(&yu_gfx::LayerId::new(b":/W0/HELP.BG"))
        .is_some()
        || e.task_positions()
            .iter()
            .any(|(_, s, p)| *s == 18 && (474..501).contains(p));
    assert!(help_open3, "F12 opens help screen");
    press(&mut e, "KEY_BS");
    ticks(&mut e, 30);
    let help_open4 = e
        .gfx_state()
        .unwrap()
        .layer(&yu_gfx::LayerId::new(b":/W0/HELP.BG"))
        .is_some();
    assert!(!help_open4, "BS closes help screen");

    press(&mut e, "KEY_C");
    ticks(&mut e, 120);
    assert!(yu_host::config_visible(&e), "C opens config screen");
    press(&mut e, "MOUSE_R");
    ticks(&mut e, 120);
    assert!(!yu_host::config_visible(&e), "right click closes config screen");

    let fs0 = e.last_frame().unwrap().windows[0].fullscreen;
    e.set_input("KEY_ALT", true);
    e.set_input("KEY_ENTER", true);
    ticks(&mut e, 3);
    e.set_input("KEY_ENTER", false);
    e.set_input("KEY_ALT", false);
    ticks(&mut e, 80);
    let fs1 = e.last_frame().unwrap().windows[0].fullscreen;
    assert_ne!(fs0, fs1, "Alt+Enter toggles fullscreen via original script");
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
}

#[test]
#[ignore = "requires local game data"]
fn windows_default_esc_tray_restore_and_quit_match_original() {
    let mut e = boot("esc0");
    let em = VarRef::new(VarSpace::At, 0x0474);
    assert_eq!(
        e.read_variable(em, &[115, 17]).and_then(Result::ok),
        Some(Value::Int(0))
    );
    let tunnel_len = e.text_tunnel().map_or(0, |t| t.len());
    assert!(tunnel_len > 500, "tunnel table contains dynamic chars");

    press(&mut e, "KEY_ESC");
    ticks(&mut e, 40);
    assert!(e.tray_state().expect("tray state present").enabled);
    assert!(e.last_frame().unwrap().windows[0].minimized, "window is minimized");
    assert!(e.background_exec_enabled(), "tray mode enables BACKGROUNDEXEC");
    let items = e.menu_items_for(b"MIN/");
    assert_eq!(items.len(), 3, "tray menu has 3 items: {items:?}");
    assert!(items[1].is_separator, "middle item is separator");

    e.set_menu_code(1001);
    ticks(&mut e, 15);
    assert!(
        !e.pending_dialogs().is_empty(),
        "code 1001 opens restore confirmation dialog"
    );
    let d = e.pending_dialogs().first().cloned().unwrap();
    assert_eq!(decode_text(&e, &d.caption), "确认");
    assert_eq!(decode_text(&e, &d.text), "要恢复原来的大小吗？");
    e.answer_dialog(d.id, 1, None).unwrap();
    ticks(&mut e, 30);
    assert!(!e.tray_state().unwrap().enabled, "tray icon removed after menu restore");
    assert!(
        !e.last_frame().unwrap().windows[0].minimized,
        "window restored after menu restore"
    );

    e.request_window_minimize();
    ticks(&mut e, 30);
    assert!(e.tray_state().unwrap().enabled);
    let ok = e
        .call_task_at_label("es.IDSubTask", b"es.WindowMinimumTasktray2")
        .unwrap();
    assert!(ok);
    ticks(&mut e, 30);
    assert!(
        !e.tray_state().unwrap().enabled,
        "direct tray action restores and removes tray icon"
    );
    assert!(!e.last_frame().unwrap().windows[0].minimized);

    e.request_window_minimize();
    ticks(&mut e, 30);
    e.set_menu_code(1003);
    ticks(&mut e, 15);
    let d = e.pending_dialogs().first().cloned().unwrap();
    assert_eq!(decode_text(&e, &d.caption), "确认");
    assert_eq!(decode_text(&e, &d.text), "要退出游戏吗？");
    e.answer_dialog(d.id, 2, None).unwrap();
    ticks(&mut e, 30);
    assert_eq!(e.lifecycle(), Lifecycle::Running, "No keeps game running");

    e.request_window_minimize();
    ticks(&mut e, 30);
    e.set_menu_code(1003);
    ticks(&mut e, 15);
    let d = e.pending_dialogs().first().cloned().unwrap();
    e.answer_dialog(d.id, 1, None).unwrap();
    ticks(&mut e, 30);
    assert!(e.lifecycle().is_terminal(), "tray quit confirms and exits");
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
}

#[test]
#[ignore = "requires local game data"]
fn windows_camouflage_escmode_and_window_close_dialog() {
    let mut e = boot("esc1");
    let em = VarRef::new(VarSpace::At, 0x0474);
    let _ = e.write_variable(em, &[115, 17], &Value::Int(1)).unwrap();
    press(&mut e, "KEY_ESC");
    ticks(&mut e, 30);
    assert!(
        e.gfx_state()
            .unwrap()
            .layer(&yu_gfx::LayerId::new(b":/W0/CAMOUFLAGE"))
            .is_some()
    );
    assert!(e.tray_state().is_none_or(|t| !t.enabled));
    press(&mut e, "KEY_ESC");
    ticks(&mut e, 30);
    assert!(
        e.gfx_state()
            .unwrap()
            .layer(&yu_gfx::LayerId::new(b":/W0/CAMOUFLAGE"))
            .is_none()
    );
    let cap_after = yu_format::Codec::Cp932
        .decode(&e.last_frame().unwrap().windows[0].caption, b"t")
        .unwrap();
    assert_eq!(cap_after, "euphoria ＨＤリマスター");
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());

    let mut e = boot("close");
    e.request_window_close();
    ticks(&mut e, 20);
    assert!(!e.pending_dialogs().is_empty(), "window close opens confirmation");
    let d = e.pending_dialogs().first().cloned().unwrap();
    assert_eq!(decode_text(&e, &d.caption), "确认");
    assert_eq!(decode_text(&e, &d.text), "要退出游戏吗？");
    assert!(e.script_errors().is_empty(), "{:?}", e.script_errors());
}

#[test]
#[ignore = "requires local game data"]
fn windows_save_timestamp_uses_local_clock() {
    let base = yu_engine::host_clock::local_now().expect("host local_now");
    assert!(
        base.year >= 2020,
        "local_now year must be real wall clock, got {base:?}"
    );
    let year = yu_vm::sysvar::time_field_local(base, 0, 0).unwrap();
    assert_eq!(year, Value::Int(base.year));
}
