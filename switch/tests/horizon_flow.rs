#![allow(clippy::unwrap_used)]

use core::ffi::CStr;
use std::sync::Arc;
use std::sync::Mutex;

use euphoria_switch::display_flow::DisplayFlow;
use euphoria_switch::horizon::focus::FOCUS_STATE_IN_FOCUS;
use euphoria_switch::horizon::focus::FocusStateMachine;
use euphoria_switch::horizon::focus::HOOK_ON_FOCUS_STATE;
use euphoria_switch::horizon::focus::HOOK_ON_RESUME;
use euphoria_switch::horizon::pad::InputDevices;
use euphoria_switch::horizon::pad::PadInput;
use euphoria_switch::horizon::pad::PadIo;
use euphoria_switch::horizon::pad::PadState;
use euphoria_switch::horizon::swkbd::SwkbdApi;
use euphoria_switch::horizon::swkbd::run_keyboard;
use euphoria_switch::horizon::swkbd_abi::SwkbdConfig;
use euphoria_switch::horizon::touch::HidTouchScreenState;
use euphoria_switch::horizon::touch::TouchIo;
use euphoria_switch::horizon::touch::TouchSample;
use euphoria_switch::horizon::touch::TouchScreen;
use euphoria_switch::horizon::touch::extract_first_touch;
use euphoria_switch::input::UiFlags;
use euphoria_switch::input::button_names;

fn synth_engine(case: &str) -> (std::path::PathBuf, yu_engine::engine::Engine) {
    let root = std::env::temp_dir().join(format!("euphoria-switch-{case}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    yu_test_support::synthetic::write_engine_fixture(&root).unwrap();
    let project = yu_engine::project::Project::discover(&root, None).unwrap();
    let opts = yu_engine::engine::EngineOptions {
        render: true,
        ..Default::default()
    };
    let tuning = opts.tuning;
    let engine = yu_engine::engine::Engine::with_renderer(project, opts, move |store| {
        yu_test_support::soft::SoftRenderer::new_with_tuning(store, tuning)
    })
    .unwrap();
    (root, engine)
}

#[test]
fn focus_state_machine_handles_focus_hooks_and_resume_priority() {
    let f = FocusStateMachine::new(true);
    assert!(f.is_focused());
    assert!(!f.apply_hook(HOOK_ON_FOCUS_STATE, 0));
    assert!(!f.is_focused());
    assert!(f.apply_hook(HOOK_ON_RESUME, 0), "resume hook always restores focus");
    assert!(f.is_focused());
    assert!(!f.apply_hook(HOOK_ON_FOCUS_STATE, 0));
    assert!(
        !f.apply_hook(HOOK_ON_FOCUS_STATE, 2),
        "unknown non-1 focus state treated as unfocused"
    );
    assert!(f.apply_hook(HOOK_ON_FOCUS_STATE, FOCUS_STATE_IN_FOCUS));
    assert!(
        f.apply_hook(99, 0),
        "unrelated applet hook does not clobber focus state"
    );
}

struct ScriptedPadIo {
    frames: Vec<(u64, [i32; 4])>,
    cursor: usize,
}

impl PadIo for ScriptedPadIo {
    fn update(&mut self, state: &mut PadState) {
        if self.cursor >= self.frames.len() {
            state.buttons_old = state.buttons_cur;
            return;
        }
        let (buttons, axes) = self.frames[self.cursor];
        state.buttons_old = state.buttons_cur;
        state.buttons_cur = buttons;
        state.sticks[0].x = axes[0];
        state.sticks[0].y = axes[1];
        state.sticks[1].x = axes[2];
        state.sticks[1].y = axes[3];
        self.cursor += 1;
    }
}

struct ScriptedTouchIo {
    touches: Vec<HidTouchScreenState>,
    cursor: std::sync::atomic::AtomicUsize,
}

impl TouchIo for ScriptedTouchIo {
    fn read(&self) -> HidTouchScreenState {
        let idx = self
            .cursor
            .load(std::sync::atomic::Ordering::Relaxed)
            .min(self.touches.len().saturating_sub(1));
        self.cursor.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.touches[idx]
    }
}

#[test]
fn touch_extraction_respects_count_and_coordinates() {
    let mut s = HidTouchScreenState::default();
    assert_eq!(extract_first_touch(&s), None);
    s.count = -1;
    assert_eq!(extract_first_touch(&s), None);
    s.count = 1;
    s.touches[0].x = 1234;
    s.touches[0].y = 5678;
    assert_eq!(extract_first_touch(&s), Some((1234.0, 5678.0)));
}

#[test]
fn touch_extraction_reports_the_second_finger_only_when_present() {
    use euphoria_switch::horizon::touch::extract_touch_sample;

    let mut s = HidTouchScreenState::default();
    assert_eq!(extract_touch_sample(&s), TouchSample::default());
    s.count = 1;
    s.touches[0].x = 100;
    s.touches[0].y = 200;
    assert_eq!(
        extract_touch_sample(&s),
        TouchSample {
            first: Some((100.0, 200.0)),
            second: None,
        }
    );
    s.count = 2;
    s.touches[1].x = 700;
    s.touches[1].y = 800;
    assert_eq!(
        extract_touch_sample(&s),
        TouchSample {
            first: Some((100.0, 200.0)),
            second: Some((700.0, 800.0)),
        }
    );
    s.count = -1;
    assert_eq!(extract_touch_sample(&s), TouchSample::default());
}

#[test]
fn input_devices_snapshot_carries_both_fingers() {
    let pad = PadInput::with_io(Box::new(ScriptedPadIo {
        frames: vec![(0u64, [0i32; 4])],
        cursor: 0,
    }));
    let mut state = HidTouchScreenState {
        count: 2,
        ..Default::default()
    };
    state.touches[0].x = 640;
    state.touches[0].y = 360;
    state.touches[1].x = 900;
    state.touches[1].y = 360;
    let touch = TouchScreen::with_io(Box::new(ScriptedTouchIo {
        touches: vec![state],
        cursor: std::sync::atomic::AtomicUsize::new(0),
    }));
    let mut devices = InputDevices::with_parts(touch, pad, true, || true);
    let s = devices.poll_with(false);
    assert_eq!(s.touch, Some((640.0, 360.0)));
    assert_eq!(s.touch2, Some((900.0, 360.0)));
}

#[test]
fn input_devices_suspends_when_unfocused_and_resumes_cleanly_without_stuck_buttons() {
    let frames = vec![(0u64, [0i32; 4]), (1u64 << 0, [0i32; 4]), (0u64, [0i32; 4])];
    let pad = PadInput::with_io(Box::new(ScriptedPadIo { frames, cursor: 0 }));
    let mut touch_state = HidTouchScreenState {
        count: 1,
        ..Default::default()
    };
    touch_state.touches[0].x = 640;
    touch_state.touches[0].y = 360;
    let touch = TouchScreen::with_io(Box::new(ScriptedTouchIo {
        touches: vec![touch_state],
        cursor: std::sync::atomic::AtomicUsize::new(0),
    }));
    let mut devices = InputDevices::with_parts(touch, pad, true, || true);

    let s1 = devices.poll_with(false);
    assert!(!s1.suspended && s1.buttons.is_empty() && s1.touch.is_some());

    let s2 = devices.poll_with(false);
    assert_eq!(s2.buttons, vec![(0u8, true)], "A button press emits slot 0 press");

    devices.focus_machine().set_focused(false);
    let s3 = devices.poll_with(false);
    assert!(
        s3.suspended && s3.buttons.is_empty() && s3.touch.is_none(),
        "unfocused poll emits no button/touch events"
    );

    devices.focus_machine().apply_hook(HOOK_ON_RESUME, 0);
    let s4 = devices.poll_with(false);
    assert!(!s4.suspended, "resume restores unfocused flag");
    assert!(
        s4.buttons.iter().all(|&(slot, pressed)| !(slot == 0 && pressed)),
        "held button across focus loss does not phantom-press"
    );
}

#[test]
fn swkbd_run_keyboard_drives_trait_contracts_and_always_closes_after_create() {
    struct MockSwkbd {
        create_result: u32,
        show_result: u32,
        show_payload: Vec<u8>,
        events: Arc<Mutex<Vec<String>>>,
        seen_max_chars: Arc<Mutex<u32>>,
        seen_ret_btn: Arc<Mutex<u16>>,
    }

    impl SwkbdApi for MockSwkbd {
        fn create(&mut self, _: &mut SwkbdConfig) -> u32 {
            self.events.lock().unwrap().push("create".into());
            self.create_result
        }
        fn close(&mut self, _: &mut SwkbdConfig) {
            self.events.lock().unwrap().push("close".into());
        }
        fn preset_default(&mut self, _: &mut SwkbdConfig) {
            self.events.lock().unwrap().push("preset".into());
        }
        fn set_header(&mut self, _: &mut SwkbdConfig, text: &CStr) {
            self.events
                .lock()
                .unwrap()
                .push(format!("header={}", text.to_str().unwrap()));
        }
        fn set_guide(&mut self, _: &mut SwkbdConfig, text: &CStr) {
            self.events
                .lock()
                .unwrap()
                .push(format!("guide={}", text.to_str().unwrap()));
        }
        fn set_initial(&mut self, _: &mut SwkbdConfig, text: &CStr) {
            self.events
                .lock()
                .unwrap()
                .push(format!("initial={}", text.to_str().unwrap()));
        }
        fn show(&mut self, cfg: &mut SwkbdConfig, out: &mut [u8]) -> u32 {
            *self.seen_max_chars.lock().unwrap() = cfg.arg.arg.arg.stringLenMax;
            *self.seen_ret_btn.lock().unwrap() = cfg.arg.arg.arg.returnButtonFlag;
            self.events.lock().unwrap().push("show".into());
            let n = self.show_payload.len().min(out.len());
            out[..n].copy_from_slice(&self.show_payload[..n]);
            self.show_result
        }
    }

    let events = Arc::new(Mutex::new(Vec::new()));
    let max_chars = Arc::new(Mutex::new(0));
    let ret_btn = Arc::new(Mutex::new(1));
    let mut api = MockSwkbd {
        create_result: 0,
        show_result: 0,
        show_payload: b"hello".iter().copied().chain(std::iter::once(0)).collect(),
        events: events.clone(),
        seen_max_chars: max_chars.clone(),
        seen_ret_btn: ret_btn.clone(),
    };
    let res = run_keyboard(&mut api, "H", "G", "init", 25).unwrap();
    assert_eq!(res.as_deref(), Some("hello"));
    assert_eq!(*max_chars.lock().unwrap(), 25);
    assert_eq!(*ret_btn.lock().unwrap(), 0);
    assert_eq!(
        events.lock().unwrap().last().map(String::as_str),
        Some("close"),
        "close always runs after show"
    );

    events.lock().unwrap().clear();
    api.show_payload = vec![0u8];
    assert_eq!(run_keyboard(&mut api, "", "", "", 0).unwrap().as_deref(), Some(""));
    assert_eq!(*max_chars.lock().unwrap(), 64);

    events.lock().unwrap().clear();
    api.show_result = 0x5d59;
    assert_eq!(run_keyboard(&mut api, "H", "G", "I", 10).unwrap(), None);
    assert_eq!(events.lock().unwrap().last().map(String::as_str), Some("close"));

    events.lock().unwrap().clear();
    api.create_result = 0x1234;
    assert!(run_keyboard(&mut api, "H", "G", "I", 10).is_err());
    assert_eq!(events.lock().unwrap().as_slice(), &["create".to_string()]);

    api.create_result = 0;
    api.show_result = 0;
    api.show_payload = vec![b'A'; 5000];
    let mut api2 = MockSwkbd {
        create_result: 0,
        show_result: 0,
        show_payload: vec![b'B'; 4096],
        events: Arc::new(Mutex::new(Vec::new())),
        seen_max_chars: Arc::new(Mutex::new(0)),
        seen_ret_btn: Arc::new(Mutex::new(0)),
    };
    let r2 = run_keyboard(&mut api2, "", "", "", 10).unwrap().unwrap();
    assert_eq!(r2.len(), 4096);
}

#[test]
fn display_flow_dispatches_pad_touch_and_focus_events_into_real_engine() {
    let (root, mut engine) = synth_engine("display-flow");
    for _ in 0..60 {
        engine.tick().unwrap();
    }
    engine.tick().unwrap();
    let mut flow = DisplayFlow::new(1024, 768);

    flow.apply_snapshot(
        euphoria_switch::horizon::pad::InputSnapshot {
            buttons: vec![(0, true)],
            axes: Vec::new(),
            touch: None,
            touch2: None,
            quit: false,
            suspended: false,
        },
        (1280, 720),
        &mut engine,
    );
    engine.tick().unwrap();
    assert!(
        engine.input_counter(1).unwrap_or(0) > 0,
        "A slot press reaches engine MOUSE_L input"
    );

    flow.apply_snapshot(
        euphoria_switch::horizon::pad::InputSnapshot {
            buttons: vec![(0, false)],
            axes: Vec::new(),
            touch: None,
            touch2: None,
            quit: false,
            suspended: false,
        },
        (1280, 720),
        &mut engine,
    );
    engine.tick().unwrap();
    assert!(
        engine.input_counter(1).unwrap_or(0) < 0,
        "A slot release reaches engine"
    );

    flow.apply_snapshot(
        euphoria_switch::horizon::pad::InputSnapshot {
            buttons: Vec::new(),
            axes: Vec::new(),
            touch: Some((640.0, 360.0)),
            touch2: None,
            quit: false,
            suspended: false,
        },
        (1280, 720),
        &mut engine,
    );
    engine.tick().unwrap();

    flow.apply_snapshot(
        euphoria_switch::horizon::pad::InputSnapshot {
            buttons: Vec::new(),
            axes: Vec::new(),
            touch: Some((640.0, 360.0)),
            touch2: None,
            quit: false,
            suspended: false,
        },
        (1280, 720),
        &mut engine,
    );
    engine.tick().unwrap();
    flow.apply_snapshot(
        euphoria_switch::horizon::pad::InputSnapshot {
            buttons: vec![(1, true)],
            axes: Vec::new(),
            touch: None,
            touch2: None,
            quit: false,
            suspended: true,
        },
        (1280, 720),
        &mut engine,
    );
    assert!(flow.suspended());
    engine.tick().unwrap();
    assert!(
        engine.input_counter(1).unwrap_or(0) <= 0,
        "suspend releases MOUSE_L rather than leaving it held"
    );
    assert!(engine.script_errors().is_empty(), "{:?}", engine.script_errors());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn display_flow_touch_matches_cursor_hotspot_in_wide_viewport() {
    use euphoria_switch::cursor_overlay::CursorGeometry;
    use euphoria_switch::cursor_overlay::SWITCH_ARROW_BASE_HEIGHT;
    use euphoria_switch::cursor_overlay::overlay_viewport;

    let (root, mut engine) = synth_engine("display-flow-wide");
    for _ in 0..60 {
        engine.tick().unwrap();
    }
    let wide = yu_gfx::Viewport::new(1280, 768);
    engine.state.as_ref().unwrap().borrow_mut().set_viewport(wide);
    engine.tick().unwrap();
    assert_eq!(engine.viewport(), wide);

    let mut flow = DisplayFlow::new(1024, 768);
    let touch = (1200.0_f32, 650.0_f32);
    flow.apply_snapshot(
        euphoria_switch::horizon::pad::InputSnapshot {
            buttons: Vec::new(),
            axes: Vec::new(),
            touch: Some(touch),
            touch2: None,
            quit: false,
            suspended: false,
        },
        (1280, 720),
        &mut engine,
    );

    let (cx, cy) = engine.cursor();
    let vp = engine.viewport();
    assert_eq!((vp.width, vp.height), (1280, 768));
    let geometry = CursorGeometry {
        src_w: 46,
        src_h: 48,
        base_height: SWITCH_ARROW_BASE_HEIGHT,
        hotspot: (4.0, 4.0),
    };
    let rect = overlay_viewport(geometry, (1280, 720), (vp.width, vp.height), (cx, cy));
    let icon_scale = rect.3 / geometry.src_h as f32;
    let hotspot_screen = (
        rect.0 + geometry.hotspot.0 * icon_scale,
        rect.1 + geometry.hotspot.1 * icon_scale,
    );
    assert!(
        (hotspot_screen.0 - touch.0).abs() < 1.5 && (hotspot_screen.1 - touch.1).abs() < 1.5,
        "cursor hotspot {hotspot_screen:?} should coincide with touch {touch:?}"
    );
    assert!(cx > 1100, "wide right-edge touch should map past x=1024, got {cx}");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn display_flow_pinch_zooms_the_scene_and_suppresses_clicks_until_all_fingers_lift() {
    use euphoria_switch::viewport::PinchZoom;
    use euphoria_switch::viewport::Viewport;

    let (root, mut engine) = synth_engine("display-flow-pinch");
    for _ in 0..60 {
        engine.tick().unwrap();
    }
    let game = engine.viewport();
    let mut flow = DisplayFlow::new(1024, 768);
    let snapshot =
        |touch: Option<(f32, f32)>, touch2: Option<(f32, f32)>| euphoria_switch::horizon::pad::InputSnapshot {
            buttons: Vec::new(),
            axes: Vec::new(),
            touch,
            touch2,
            quit: false,
            suspended: false,
        };
    assert_eq!(flow.zoom(), PinchZoom::FIT);

    flow.apply_snapshot(snapshot(Some((640.0, 360.0)), None), (1280, 720), &mut engine);
    engine.tick().unwrap();
    assert!(engine.input_counter(1).unwrap_or(0) > 0, "one finger presses MOUSE_L");

    flow.apply_snapshot(
        snapshot(Some((540.0, 360.0)), Some((740.0, 360.0))),
        (1280, 720),
        &mut engine,
    );
    engine.tick().unwrap();
    assert!(
        engine.input_counter(1).unwrap_or(0) < 0,
        "the second finger releases MOUSE_L"
    );

    flow.apply_snapshot(
        snapshot(Some((440.0, 360.0)), Some((840.0, 360.0))),
        (1280, 720),
        &mut engine,
    );
    engine.tick().unwrap();
    assert!(
        (flow.zoom().scale - 2.0).abs() < 1e-6,
        "spreading the fingers doubles the zoom"
    );
    let fit = Viewport::new(1280, 720, game.width, game.height);
    let zoomed = flow.scene_viewport((1280, 720));
    assert_eq!(
        (zoomed.width, zoomed.height),
        (fit.width * 2.0, fit.height * 2.0),
        "the zoomed rect is the fit rect scaled by the zoom"
    );
    assert_eq!(
        (zoomed.x, zoomed.y),
        ((1280.0 - zoomed.width) * 0.5, (720.0 - zoomed.height) * 0.5),
        "zooming about the screen-centered centroid stays centered"
    );
    assert!(
        engine.input_counter(1).unwrap_or(0) < 0,
        "the gesture never re-presses MOUSE_L"
    );

    flow.apply_snapshot(snapshot(Some((440.0, 360.0)), None), (1280, 720), &mut engine);
    engine.tick().unwrap();
    assert!(
        engine.input_counter(1).unwrap_or(0) < 0,
        "one finger left after a pinch does not click"
    );

    flow.apply_snapshot(snapshot(None, None), (1280, 720), &mut engine);
    engine.tick().unwrap();
    assert!(
        (flow.zoom().scale - 2.0).abs() < 1e-6,
        "lifting every finger keeps the zoom"
    );

    flow.apply_snapshot(snapshot(Some((640.0, 360.0)), None), (1280, 720), &mut engine);
    engine.tick().unwrap();
    assert!(
        engine.input_counter(1).unwrap_or(0) > 0,
        "a fresh tap after the gesture clicks again"
    );
    let (tx, ty) = engine.cursor();
    assert_eq!(
        Some((tx, ty)),
        zoomed.screen_to_game(640.0, 360.0, game.width, game.height),
        "the tap maps through the zoomed viewport to the game point under the finger"
    );
    assert!(engine.script_errors().is_empty(), "{:?}", engine.script_errors());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn switch_input_distribution_drives_synthetic_engine_labels_and_hotkeys() {
    use euphoria_switch::input::CODE_ENTER;
    use euphoria_switch::input::CODE_QUICK_SAVE;
    use euphoria_switch::input::button_actions;

    let (root, mut engine) = synth_engine("input-labels");
    let tasks = engine.task_positions();
    assert!(
        tasks.iter().any(|(name, _, _)| name == "SYSTEM"),
        "SYSTEM main task exists before ticking: {tasks:?}"
    );

    assert!(
        !engine.call_task_at_label("__no_such_task__", b"SUB").unwrap(),
        "missing task returns Ok(false)"
    );
    assert!(
        engine.call_task_at_label("SYSTEM", b"NO_SUCH_LABEL_XYZ").is_err(),
        "missing label returns Err"
    );

    assert!(
        engine.call_task_at_label("SYSTEM", b"SUB").unwrap(),
        "SUB label in synthetic ysl accepted"
    );

    for _ in 0..10 {
        engine.tick().unwrap();
    }
    assert!(
        engine.script_errors().is_empty(),
        "no script errors executing SUB label: {:?}",
        engine.script_errors()
    );

    let mut flow = DisplayFlow::new(1024, 768);
    for step in 0..8 {
        let slot = 6;
        let buttons = if step == 0 {
            vec![(slot, true)]
        } else if step == 1 {
            vec![(slot, false)]
        } else {
            Vec::new()
        };
        flow.apply_snapshot(
            euphoria_switch::horizon::pad::InputSnapshot {
                buttons,
                axes: Vec::new(),
                touch: None,
                touch2: None,
                quit: false,
                suspended: false,
            },
            (1280, 720),
            &mut engine,
        );
        engine.tick().unwrap();
    }
    assert!(
        engine.script_errors().is_empty(),
        "no script errors after host actions: {:?}",
        engine.script_errors()
    );

    for slot in [8u8, 16] {
        for pressed in [true, false] {
            flow.apply_snapshot(
                euphoria_switch::horizon::pad::InputSnapshot {
                    buttons: vec![(slot, pressed)],
                    axes: Vec::new(),
                    touch: None,
                    touch2: None,
                    quit: false,
                    suspended: false,
                },
                (1280, 720),
                &mut engine,
            );
            engine.tick().unwrap();
        }
    }
    assert!(engine.script_errors().is_empty());

    let quick = button_actions(CODE_QUICK_SAVE, true, UiFlags::default(), false, false, false);
    assert_eq!(quick.iter().count(), 1);
    assert!(matches!(button_names(1), &["MOUSE_L"]));
    assert_eq!(CODE_ENTER, 25);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn app_loop_coordinates_suspension_resume_quit_and_frame_pacing() {
    use euphoria_switch::app_flow::LoopAction;
    use euphoria_switch::app_flow::SUSPENDED_POLL_INTERVAL;
    use euphoria_switch::app_flow::pre_tick;

    let (root, mut engine) = synth_engine("app-loop");
    assert_eq!(pre_tick(&mut engine, false, false), LoopAction::Tick);
    assert!(!engine.is_suspended());

    assert_eq!(
        pre_tick(&mut engine, true, false),
        LoopAction::Sleep(SUSPENDED_POLL_INTERVAL)
    );
    assert!(engine.is_suspended());

    assert_eq!(pre_tick(&mut engine, false, false), LoopAction::Tick);
    assert!(!engine.is_suspended());

    assert_eq!(pre_tick(&mut engine, true, true), LoopAction::Break);

    let (root2, mut engine2) = synth_engine("app-loop-quit");
    assert_eq!(pre_tick(&mut engine2, false, true), LoopAction::Break);
    assert!(!engine2.is_suspended());

    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&root2);
}
