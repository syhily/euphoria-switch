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
        let engine =
            yu_host::create_engine_at(&game, &save_root, None, None, false, yu_engine::host_clock::local_now())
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

    fn step(&mut self, buttons_mask: u64, touch: Option<(f32, f32)>) {
        let _ = self.pad_tx.send(buttons_mask);
        let snapshot = self.devices.poll_with(false);
        let snapshot = InputSnapshot {
            buttons: snapshot.buttons,
            axes: snapshot.axes,
            touch,
            quit: snapshot.quit,
            suspended: snapshot.suspended,
        };
        self.flow.apply_snapshot(snapshot, (1280, 720), &mut self.engine);
        self.engine.tick().unwrap();
    }

    fn hold_and_release_slot(&mut self, slot: u8, hold_ticks: usize, settle_ticks: usize) {
        let mask = slot_mask(slot);
        for _ in 0..hold_ticks {
            self.step(mask, None);
        }
        self.step(0, None);
        for _ in 0..settle_ticks {
            self.step(0, None);
        }
    }

    fn visible_has(&self, needle: &str) -> bool {
        self.engine.last_frame().is_some_and(|f| {
            f.layers
                .iter()
                .any(|l| l.visible && l.alpha > 0 && l.id.display().contains(needle))
        })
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

fn screen_for_game_point(gx: f64, gy: f64, game_w: u32, game_h: u32, screen: (u32, u32)) -> (f32, f32) {
    let vp = euphoria_switch::viewport::Viewport::new(screen.0, screen.1, game_w, game_h);
    let nx = if game_w > 1 {
        (gx / (game_w - 1) as f64) as f32
    } else {
        0.5
    };
    let ny = if game_h > 1 {
        (gy / (game_h - 1) as f64) as f32
    } else {
        0.5
    };
    let sx = vp.x as f32 + nx * vp.width as f32;
    let sy = vp.y as f32 + ny * vp.height as f32;
    (sx, sy)
}

#[test]
#[ignore = "requires local game data"]
fn switch_input_pipeline_drives_real_title_config_and_gameplay_script() {
    let mut rig = TestRig::boot("title");
    for _ in 0..1250 {
        rig.step(0, None);
        if rig.visible_has("ES.TITLE.BTN.START") && rig.engine.script_running("scenario_start.txt") {
            break;
        }
    }
    assert!(
        rig.engine.script_running("scenario_start.txt"),
        "reached title scenario_start.txt"
    );
    assert!(rig.visible_has("ES.TITLE.BTN.CONFIG"), "title buttons visible");

    rig.hold_and_release_slot(6, 3, 120);
    assert!(
        yu_host::config_visible(&rig.engine),
        "Plus on title opened settings via es.IDSubTask"
    );
    assert!(
        rig.engine.script_running("scenario_start.txt"),
        "title script still running under settings"
    );

    rig.hold_and_release_slot(1, 3, 120);
    assert!(
        !yu_host::config_visible(&rig.engine),
        "B closed settings via es.IDSubTask"
    );
    assert!(rig.visible_has("ES.TITLE.BTN.CONFIG"), "returned to title screen");
    assert!(
        rig.engine.script_errors().is_empty(),
        "{:?}",
        rig.engine.script_errors()
    );

    rig.hold_and_release_slot(2, 3, 60);
    assert!(
        !rig.visible_has("ES.SAVE.BTN.PAGE"),
        "X save action suppressed on title"
    );
    assert!(rig.engine.script_errors().is_empty());

    let vp = rig.engine.viewport();
    let (gx, gy) = {
        let snap = rig.engine.gfx_state().unwrap().layer_snapshot();
        let found = snap.into_iter().find(|(id, ..)| id.contains("ES.TITLE.BTN.START"));
        match found {
            Some((_, _, _, _, x, y)) => (x + 80.0, y + 20.0),
            None => (128.0, 640.0),
        }
    };
    let (tx, ty) = screen_for_game_point(gx, gy, vp.width.max(1), vp.height.max(1), (1280, 720));
    rig.step(0, Some((tx, ty)));
    rig.step(0, Some((tx, ty)));
    rig.step(0, None);
    for _ in 0..240 {
        rig.step(0, None);
        if !rig.engine.script_running("scenario_start.txt") {
            break;
        }
    }
    assert!(
        !rig.engine.script_running("scenario_start.txt"),
        "touch click on title START entered gameplay"
    );
    assert!(
        rig.engine.script_errors().is_empty(),
        "{:?}",
        rig.engine.script_errors()
    );

    for _ in 0..60 {
        rig.step(0, None);
    }
    rig.hold_and_release_slot(6, 3, 90);
    assert!(
        rig.visible_has("ES.MENU."),
        "in-game Plus opened System Menu via es.IDBtnTask"
    );
    assert!(
        rig.engine.script_errors().is_empty(),
        "{:?}",
        rig.engine.script_errors()
    );
}
