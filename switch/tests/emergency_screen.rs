#![allow(clippy::unwrap_used)]

use std::path::Path;

use euphoria_switch::display_flow::DisplayFlow;
use euphoria_switch::gamepad::PHYSICAL_BUTTONS;
use euphoria_switch::horizon::pad::InputDevices;
use euphoria_switch::horizon::pad::PadInput;
use euphoria_switch::horizon::pad::PadIo;
use euphoria_switch::horizon::pad::PadState;
use euphoria_switch::horizon::touch::TouchScreen;
use euphoria_switch::install_host_assets;
use yu_engine::engine::Engine;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;
use yu_host::EmergencyEscape;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

const ESC_MODE_VAR: VarRef = VarRef::new(VarSpace::At, 0x0474);
const ESC_MODE_INDICES: [i64; 2] = [115, 17];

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

struct Rig {
    engine: Engine,
    escape: EmergencyEscape,
    devices: InputDevices,
    flow: DisplayFlow,
    tx: std::sync::mpsc::Sender<u64>,
    save_root: std::path::PathBuf,
    minus_mask: u64,
}

impl Rig {
    fn boot(tag: &str) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
        let game = yu_test_support::game_root(&root);
        assert!(
            game.join("pac/bn.ypf").exists(),
            "game data required at {}",
            game.display()
        );
        let save_root = root.join(format!("target/switch-emergency-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&save_root);
        let font_bytes = euphoria_switch::host_fonts();
        let options = yu_engine::engine::EngineOptions {
            font: yu_engine::engine::preferred_host_font_choice(&font_bytes),
            font_bytes,
            yusub: euphoria_switch::yusub_bytes(),
            tuning: yu_render::core::RenderTuning {
                prefetch_mb: 64,
                asset_cache_mb: 128,
                ..Default::default()
            },
            save_root: Some(save_root.clone()),
            ..Default::default()
        };
        let tuning = options.tuning;
        let project = yu_engine::project::Project::discover(&game, None).unwrap();
        let engine = yu_engine::engine::Engine::with_renderer(project, options, move |store| {
            yu_test_support::soft::SoftRenderer::new_with_tuning(store, tuning)
        })
        .unwrap();
        install_host_assets(engine.project()).unwrap();

        let (tx, rx) = std::sync::mpsc::channel::<u64>();
        let pad = PadInput::with_io(Box::new(ChanPadIo(rx, 0)));
        let devices = InputDevices::with_parts(TouchScreen::default(), pad, true, || true);
        let minus_mask = PHYSICAL_BUTTONS
            .iter()
            .find(|(slot, _)| *slot == 4)
            .map(|(_, mask)| *mask)
            .expect("minus button slot 4");
        Self {
            engine,
            escape: EmergencyEscape::new(),
            devices,
            flow: DisplayFlow::new(1024, 768),
            tx,
            save_root,
            minus_mask,
        }
    }

    fn step(&mut self, buttons: u64, ticks: usize) {
        for _ in 0..ticks {
            let _ = self.tx.send(buttons);
            let snapshot = self.devices.poll_with(false);
            self.flow.apply_snapshot(snapshot, (1280, 720), &mut self.engine);
            self.escape.sync(&mut self.engine);
            self.engine.tick().unwrap();
            self.escape.sync(&mut self.engine);
        }
    }

    fn press_minus(&mut self) {
        self.step(self.minus_mask, 3);
        self.step(0, 45);
    }

    fn set_esc_mode(&mut self, mode: i64) {
        assert!(matches!(
            self.engine
                .write_variable(ESC_MODE_VAR, &ESC_MODE_INDICES, &Value::Int(mode)),
            Some(Ok(()))
        ));
        assert_eq!(self.esc_mode(), Some(mode));
    }

    fn esc_mode(&self) -> Option<i64> {
        self.engine
            .read_variable(ESC_MODE_VAR, &ESC_MODE_INDICES)
            .and_then(Result::ok)
            .and_then(|v| v.as_int())
    }

    fn nonblack_ratio(&self) -> f64 {
        let surface = self.engine.render.last_surface.as_deref().expect("rendered surface");
        let total = (surface.width * surface.height) as usize;
        let nonblack = surface
            .rgba
            .chunks_exact(4)
            .filter(|px| px[0] > 16 || px[1] > 16 || px[2] > 16)
            .count();
        nonblack as f64 / total as f64
    }

    fn assert_camouflage_matches_png(&self, expected_asset: &str, expected_png: &[u8]) {
        let camou = LayerId::new(b":/W0/CAMOUFLAGE");
        let camou_base = LayerId::new(b":/W0/CAMOUFLAGE_BASE");
        {
            let gfx = self.engine.gfx_state().expect("gfx state");
            let layer = gfx.tree.layer(&camou).expect("CAMOUFLAGE layer present");
            assert!(layer.visible, "CAMOUFLAGE layer visible");
            assert_eq!(
                layer.texture,
                TextureRef::Asset(std::sync::Arc::from(expected_asset.as_bytes())),
                "CAMOUFLAGE texture key matches the selected mode"
            );
            assert_eq!((layer.transform.x, layer.transform.y), (0.0, 0.0), "drawn at origin");
            assert_eq!(
                layer.affine_scale(),
                (1.0, 1.0),
                "drawn without scaling, native 1024x768 size"
            );
            assert!(gfx.tree.layer(&camou_base).is_some(), "CAMOUFLAGE_BASE layer present");
        }
        let report = self.engine.render_report().expect("render report");
        assert!(
            report.skipped.iter().all(|s| s.target != ":/W0/CAMOUFLAGE"),
            "CAMOUFLAGE must draw without asset/decode skips: {:?}",
            report.skipped
        );

        let expected =
            yu_render::core::texture::decode_asset(expected_png, yu_render::core::RenderTuning::default()).unwrap();
        assert_eq!((expected.width, expected.height), (1024, 768));
        let surface = self.engine.render.last_surface.as_deref().unwrap();
        assert_eq!((surface.width, surface.height), (1024, 768));
        let mut matching = 0usize;
        let mut checked = 0usize;
        for (x, y) in [(128, 64), (400, 300), (700, 200), (850, 600), (512, 120), (300, 560)] {
            let i = ((y * 1024 + x) * 4) as usize;
            checked += 3;
            for c in 0..3 {
                if (i32::from(surface.rgba[i + c]) - i32::from(expected.rgba[i + c])).abs() <= 2 {
                    matching += 1;
                }
            }
        }
        assert!(
            matching >= checked * 9 / 10,
            "rendered pixels match the 1024x768 PNG directly ({matching}/{checked} channels within tolerance)"
        );
        assert!(
            self.engine.script_errors().is_empty(),
            "{:?}",
            self.engine.script_errors()
        );
    }

    fn assert_story_restored(&mut self) {
        assert!(
            self.engine
                .gfx_state()
                .unwrap()
                .tree
                .layer(&LayerId::new(b":/W0/CAMOUFLAGE"))
                .is_none(),
            "CAMOUFLAGE layer removed"
        );
        self.step(0, 60);
        let ratio = self.nonblack_ratio();
        assert!(ratio > 0.5, "original scene restored ({ratio})");
        assert!(
            self.engine.script_errors().is_empty(),
            "{:?}",
            self.engine.script_errors()
        );
    }
}

fn asset_png(index: i64) -> &'static [u8] {
    euphoria_switch::HOST_ASSETS[(index - 1) as usize].1
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.save_root);
    }
}

#[test]
fn host_emergency_assets_are_ascii_1024x768_pngs() {
    for (path, bytes) in euphoria_switch::HOST_ASSETS {
        let text = std::str::from_utf8(path).expect("utf-8 asset path");
        assert!(text.is_ascii(), "asset path must be pure ASCII: {text}");
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "{text} is a PNG");
        let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
        assert_eq!((width, height), (1024, 768), "{text} fills the game viewport");
    }
}

#[test]
#[ignore = "requires local game data"]
fn minus_follows_settings_esc_mode_and_restores_on_second_press() {
    let mut rig = Rig::boot("minus-camouflage");
    rig.step(0, 600);
    assert!(
        rig.nonblack_ratio() > 0.5,
        "scene is visible before emergency escape ({})",
        rig.nonblack_ratio()
    );

    for (setting, asset) in [
        (1, "emergency/dummy1"),
        (2, "emergency/dummy2"),
        (3, "emergency/dummy3"),
    ] {
        rig.set_esc_mode(setting);
        rig.press_minus();
        rig.assert_camouflage_matches_png(asset, asset_png(setting));
        assert_eq!(rig.esc_mode(), Some(setting), "selected setting {setting} is preserved");
        rig.press_minus();
        rig.assert_story_restored();
        assert_eq!(
            rig.esc_mode(),
            Some(setting),
            "setting {setting} stays selected after restore"
        );
    }

    rig.set_esc_mode(0);
    rig.press_minus();
    rig.assert_camouflage_matches_png("emergency/dummy1", asset_png(1));
    rig.press_minus();
    rig.assert_story_restored();
    assert_eq!(
        rig.esc_mode(),
        Some(0),
        "tray setting 0 is restored after leaving camouflage"
    );
}
