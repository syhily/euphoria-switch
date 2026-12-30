#![allow(clippy::unwrap_used)]

use std::path::Path;

use euphoria_switch::display_flow::DisplayFlow;
use euphoria_switch::horizon::pad::InputDevices;
use euphoria_switch::horizon::pad::InputSnapshot;
use euphoria_switch::horizon::pad::PadInput;
use euphoria_switch::horizon::pad::PadIo;
use euphoria_switch::horizon::pad::PadState;
use euphoria_switch::horizon::touch::TouchScreen;
use yu_engine::engine::Engine;
use yu_vm::screen_state::ScreenKind;

struct TestRig {
    engine: Engine,
    devices: InputDevices,
    flow: DisplayFlow,
    save_root: std::path::PathBuf,
    pad_tx: std::sync::mpsc::Sender<u64>,
}

impl TestRig {
    fn boot(tag: &str) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
        let game = yu_test_support::game_root(&root);
        assert!(
            game.join("pac/bn.ypf").exists(),
            "game data required at {}",
            game.display()
        );
        let save_root = root.join(format!("target/switch-input-e2e-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&save_root);
        std::fs::create_dir_all(&save_root).unwrap();
        let options = yu_engine::engine::EngineOptions {
            save_root: Some(save_root.clone()),
            ..Default::default()
        };
        let tuning = options.tuning;
        let project = yu_engine::project::Project::discover(&game, None).unwrap();
        let engine = yu_engine::engine::Engine::with_renderer(project, options, move |store| {
            yu_test_support::soft::SoftRenderer::new_with_tuning(store, tuning)
        })
        .unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<u64>();
        struct ChanPadIo(std::sync::mpsc::Receiver<u64>, u64);
        impl PadIo for ChanPadIo {
            fn update(&mut self, s: &mut PadState) {
                s.buttons_old = s.buttons_cur;
                while let Ok(v) = self.0.try_recv() {
                    self.1 = v;
                }
                s.buttons_cur = self.1;
            }
        }
        let pad = PadInput::with_io(Box::new(ChanPadIo(rx, 0)));
        let devices = InputDevices::with_parts(TouchScreen::default(), pad, true, || true);
        Self {
            engine,
            devices,
            flow: DisplayFlow::new(1024, 768),
            save_root,
            pad_tx: tx,
        }
    }

    fn step(&mut self, buttons_mask: u64) {
        let _ = self.pad_tx.send(buttons_mask);
        let snapshot = self.devices.poll_with(false);
        let snapshot = InputSnapshot {
            buttons: snapshot.buttons,
            axes: snapshot.axes,
            touch: None,
            touch2: None,
            quit: snapshot.quit,
            suspended: snapshot.suspended,
        };
        self.flow.apply_snapshot(snapshot, (1280, 720), &mut self.engine);
        self.engine.tick().unwrap();
    }

    fn hold_and_release_slot(&mut self, slot: u8, hold_ticks: usize, settle_ticks: usize) {
        let mask = slot_mask(slot);
        for _ in 0..hold_ticks {
            self.step(mask);
        }
        self.step(0);
        for _ in 0..settle_ticks {
            self.step(0);
        }
    }

    fn click_game(&mut self, x: i64, y: i64) {
        self.engine.set_cursor(x, y);
        self.engine.set_input("MOUSE_L", true);
        for _ in 0..3 {
            self.step(0);
        }
        self.engine.set_input("MOUSE_L", false);
        for _ in 0..10 {
            self.step(0);
        }
    }

    fn overlay(&self) -> Option<ScreenKind> {
        self.engine.ui_screen_state().and_then(|s| s.overlay())
    }

    fn base(&self) -> ScreenKind {
        self.engine.ui_screen_state().map_or(ScreenKind::Title, |s| s.base())
    }

    fn screen_has(&self, needle: &str) -> bool {
        self.engine.last_frame().is_some_and(|f| {
            f.passes
                .iter()
                .filter(|p| matches!(p.target, yu_gfx::PassTarget::Screen))
                .flat_map(|p| &p.ops)
                .any(|op| match op {
                    yu_gfx::Op::Layer(l) => {
                        l.visible
                            && l.alpha > 0
                            && l.transform.x > -100.0
                            && l.transform.x < 1100.0
                            && l.transform.y > -100.0
                            && l.transform.y < 800.0
                            && l.id.display().contains(needle)
                    }
                    _ => false,
                })
        })
    }

    fn assert_healthy(&self) {
        assert!(!self.engine.lifecycle().is_terminal(), "lifecycle must stay running");
        assert!(
            self.engine.script_errors().is_empty(),
            "{:?}",
            self.engine.script_errors()
        );
    }
}

impl Drop for TestRig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.save_root);
    }
}

fn slot_mask(slot: u8) -> u64 {
    euphoria_switch::gamepad::PHYSICAL_BUTTONS
        .iter()
        .find(|(s, _)| *s == slot)
        .map_or(0, |(_, m)| *m)
}

#[test]
#[ignore = "requires local game data"]
fn switch_input_pipeline_drives_real_title_config_and_gameplay_script() {
    let mut rig = TestRig::boot("plus-state-machine");
    for _ in 0..600 {
        rig.step(0);
    }
    for _ in 0..40 {
        rig.click_game(820, 405);
        if rig.base() == ScreenKind::Title && rig.screen_has("ES.TITLE.BTN.START") {
            break;
        }
    }
    for _ in 0..120 {
        rig.step(0);
    }
    assert_eq!(rig.base(), ScreenKind::Title);

    for _ in 0..6 {
        rig.hold_and_release_slot(6, 2, 40);
        assert_eq!(rig.overlay(), Some(ScreenKind::Config), "Plus opens title settings");
        rig.hold_and_release_slot(6, 2, 20);
        assert_eq!(
            rig.overlay(),
            Some(ScreenKind::Config),
            "repeated Plus while open is ignored"
        );
        rig.hold_and_release_slot(1, 3, 40);
        assert_eq!(rig.overlay(), None, "B closes title settings via state gate");
        rig.assert_healthy();
        std::thread::sleep(std::time::Duration::from_millis(270));
    }

    for code_slot in [2u8, 3, 10, 15] {
        rig.hold_and_release_slot(code_slot, 3, 30);
        assert_eq!(rig.overlay(), None, "gameplay shortcut suppressed on title");
        rig.assert_healthy();
    }

    rig.click_game(777, 415);
    rig.engine.set_input("KEY_ENTER", true);
    for _ in 0..3 {
        rig.step(0);
    }
    rig.engine.set_input("KEY_ENTER", false);
    for _ in 0..40 {
        rig.step(0);
    }
    for _ in 0..150 {
        if rig.base() == ScreenKind::GameMain && rig.overlay().is_none() && rig.screen_has("BT.ONES.GAMEMAIN.BTN.MENU")
        {
            break;
        }
        rig.click_game(512, 450);
    }
    assert_eq!(rig.base(), ScreenKind::GameMain);
    assert_eq!(rig.overlay(), None);

    for _ in 0..8 {
        for _ in 0..4 {
            rig.hold_and_release_slot(6, 1, 1);
        }
        for _ in 0..40 {
            rig.step(0);
        }
        assert_eq!(rig.overlay(), Some(ScreenKind::Menu), "Plus mash opens menu once");
        rig.assert_healthy();

        rig.hold_and_release_slot(2, 2, 10);
        rig.hold_and_release_slot(3, 2, 10);
        assert_eq!(rig.overlay(), Some(ScreenKind::Menu), "X/Y blocked while menu open");
        rig.assert_healthy();

        rig.hold_and_release_slot(1, 3, 40);
        assert_eq!(rig.overlay(), None, "B closes System Menu");
        rig.assert_healthy();
        std::thread::sleep(std::time::Duration::from_millis(270));
    }

    rig.hold_and_release_slot(10, 3, 40);
    assert_eq!(
        rig.overlay(),
        Some(ScreenKind::QuickSave),
        "R opens quick-save confirmation"
    );
    rig.hold_and_release_slot(1, 3, 40);
    assert_eq!(rig.overlay(), None, "B cancels quick-save confirmation");
    rig.assert_healthy();
}
