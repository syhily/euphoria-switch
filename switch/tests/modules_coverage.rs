#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use euphoria_switch::audio::pump::CHANNELS;
use euphoria_switch::audio::pump::DEVICE_FRAMES;
use euphoria_switch::audio::pump::PumpAction;
use euphoria_switch::audio::pump::PumpTracker;
use euphoria_switch::audio::pump::RATE;
use euphoria_switch::audio::pump::TARGET_FRAMES;
use euphoria_switch::audio::pump::device_latency_ms;
use euphoria_switch::audio::pump::queued_frames;
use euphoria_switch::cursor_overlay::CursorGeometry;
use euphoria_switch::cursor_overlay::overlay_viewport;
use euphoria_switch::cursor_overlay::pointer_height;
use euphoria_switch::dialogs::KeyboardProvider;
use euphoria_switch::dialogs::PendingDialogView;
use euphoria_switch::dialogs::build_answer;
use euphoria_switch::dialogs::decide_dialog_answer;
use euphoria_switch::gamepad::PHYSICAL_BUTTONS;
use euphoria_switch::gamepad::button_transitions;
use euphoria_switch::input::ButtonAction;
use euphoria_switch::input::UiFlags;
use euphoria_switch::input::button_actions;
use euphoria_switch::logger::FileLogger;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("euphoria-cov-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn pump_tracker_reset_switch_engine_and_byte_granularity() {
    let mut p = PumpTracker::default();
    assert_eq!(
        p.plan(7, true, 0),
        PumpAction {
            clear: false,
            render_frames: TARGET_FRAMES
        }
    );

    let switched = p.plan(8, true, TARGET_FRAMES * 4);
    assert!(
        switched.clear && switched.render_frames == TARGET_FRAMES,
        "engine switch clears stale audio queue"
    );

    let idle_switch = p.plan(9, false, 0);
    assert_eq!(
        idle_switch,
        PumpAction {
            clear: true,
            render_frames: 0
        }
    );

    p.reset();
    assert_eq!(
        p.plan(10, true, 0),
        PumpAction {
            clear: true,
            render_frames: TARGET_FRAMES
        },
        "reset sentinel makes next active state switch clear"
    );

    let one_frame_bytes = CHANNELS * std::mem::size_of::<i16>();
    assert_eq!(queued_frames(one_frame_bytes - 1), 0);
    assert_eq!(queued_frames(one_frame_bytes), 1);
    assert_eq!(queued_frames(usize::MAX), usize::MAX / one_frame_bytes);

    assert_eq!(
        device_latency_ms(0),
        ((DEVICE_FRAMES * 2) * 1000 / RATE as usize) as u32
    );
    assert_eq!(device_latency_ms(usize::MAX), u32::MAX);
}

#[test]
fn cursor_overlay_preserves_aspect_and_hotspot_across_resolutions() {
    for &(out_w, out_h) in &[(1280u32, 720u32), (1920, 1080), (960, 540), (2560, 1440)] {
        for &(base, hotspot) in &[(26.0f32, (4.0f32, 4.0f32)), (30.0, (9.0, 9.0))] {
            let src_w = 64u32;
            let src_h = 64u32;
            let geom = CursorGeometry {
                src_w,
                src_h,
                base_height: base,
                hotspot,
            };
            for &(cx, cy) in &[
                (0i64, 0i64),
                (320, 240),
                (639, 479),
                (i64::MAX, i64::MIN),
                (i64::MIN, i64::MAX),
            ] {
                let (x, y, w, h) = overlay_viewport(geom, (out_w, out_h), (640, 480), (cx, cy));
                assert!(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite());
                assert!(w > 0.0 && h > 0.0);
                assert!((w - h).abs() < 1e-3, "square source produces square quad");
                let (ox, oy) = yu_host::viewport::pointer_origin(out_w, out_h, 640, 480, (cx, cy));
                let scale = h / src_h as f32;
                assert!((x + hotspot.0 * scale - ox).abs() < 1e-2);
                assert!((y + hotspot.1 * scale - oy).abs() < 1e-2);
                assert!(ox >= 0.0 && ox <= out_w as f32 - 1.0);
                assert!(oy >= 0.0 && oy <= out_h as f32 - 1.0);
            }
            let expected_h = (out_h as f32 * base / 720.0).clamp(20.0, 56.0);
            assert_eq!(pointer_height(out_h, base), expected_h);
        }
    }
}

#[test]
fn dialogs_cp932_unmappable_fallback_and_empty_input_confirm() {
    let lossy = build_answer(true, 2, 1, Some("abc🙂def"));
    assert_eq!(lossy.button, 1);
    assert_eq!(yu_format::codec::decode(&lossy.text.unwrap(), b"t").unwrap(), "abc?def");

    let empty_ok = build_answer(true, 1, 1, Some(""));
    assert_eq!(empty_ok.button, 1);
    assert_eq!(
        empty_ok.text,
        Some(Vec::new()),
        "confirming empty input still satisfies requires_text"
    );

    struct NullKb;
    impl KeyboardProvider for NullKb {
        fn prompt_text(&mut self, _: &str, _: &str, _: &str, _: u32) -> Option<String> {
            Some("たいとる🙂名前".to_string())
        }
    }
    let mut kb = NullKb;
    let view = PendingDialogView {
        caption: &[],
        text: &[],
        default_input: b"",
        buttons_count: 2,
        default_button: 1,
        input: true,
        input_limit: 10,
    };
    let (btn, text) = decide_dialog_answer(view, None, &mut kb);
    assert_eq!(btn, 1);
    assert_eq!(
        yu_format::codec::decode(&text.unwrap(), b"t").unwrap(),
        "たいとる?名前",
        "unmappable emoji falls back to '?' so dialog never drops the answer"
    );
}

#[test]
fn file_logger_is_thread_safe_under_concurrent_writes() {
    let tmp = TempDir::new("logger-threads");
    let path = tmp.path.join("multi.log");
    let logger = Arc::new(FileLogger::create(&path, log::LevelFilter::Info).unwrap());
    let log_dyn: Arc<dyn log::Log> = logger;
    let mut handles = Vec::new();
    for tid in 0..8u32 {
        let log_dyn = log_dyn.clone();
        handles.push(std::thread::spawn(move || {
            for n in 0..150u32 {
                log_dyn.log(
                    &log::Record::builder()
                        .args(format_args!("thread={tid} seq={n} payload=0123456789"))
                        .level(log::Level::Info)
                        .target("stress")
                        .build(),
                );
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    log_dyn.flush();
    let content = fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = content.lines().collect();
    assert_eq!(lines.len(), 8 * 150);
    let mut seen = std::collections::HashSet::new();
    for line in lines {
        let rest = line.strip_prefix("[INFO][stress] ").expect("line prefix intact");
        assert!(rest.starts_with("thread="));
        assert_eq!(
            rest.matches("payload=0123456789").count(),
            1,
            "no interleaved partial lines: {line}"
        );
        assert!(
            seen.insert(rest.to_string()),
            "every log entry written exactly once: {rest}"
        );
    }
}

#[test]
fn gamepad_every_physical_button_maps_to_expected_transition_and_unbound_slots_are_silent() {
    for &(slot, mask) in &PHYSICAL_BUTTONS {
        let down = button_transitions(mask, 0);
        let up = button_transitions(0, mask);
        if mask == 0 {
            assert!(
                down.is_empty() && up.is_empty(),
                "slot {slot} has mask 0 and never emits"
            );
        } else {
            assert_eq!(down, vec![(slot, true)], "slot {slot} press");
            assert_eq!(up, vec![(slot, false)], "slot {slot} release");
        }
    }

    for slot in 0..=255u8 {
        let mapped = euphoria_switch::input::pad_button_code(slot);
        if matches!(slot, 5 | 8) || slot > 16 {
            assert_eq!(mapped, 0, "slot {slot} is unbound");
        } else {
            assert_ne!(mapped, 0, "slot {slot} is bound");
        }
    }
}

#[test]
fn button_actions_random_sequences_keep_b_backspace_and_input_consistency() {
    let mut rng = SmallRng(0x1234_9999_abcd_ef01);
    let mut b_backspace = false;
    let mut cancel_pending = false;
    let mut held: Vec<&'static str> = Vec::new();

    for _ in 0..100_000 {
        let code = (rng.next_u64() % 26) as u8;
        let pressed = rng.next_u64() % 3 != 0;
        let title = rng.next_u64() % 8 == 0;
        let ui = UiFlags {
            base_screen: None,
            config_visible: rng.next_u64() % 4 == 0,
            quick_load_dialog: rng.next_u64() % 4 == 0,
            quick_save_dialog: rng.next_u64() % 4 == 0,
            prev_select_dialog: rng.next_u64() % 4 == 0,
            help_visible: rng.next_u64() % 4 == 0,
            screen: if rng.next_u64() % 4 == 0 {
                Some(yu_vm::screen_state::ScreenKind::Config)
            } else {
                None
            },
        };
        let prev_b_backspace = b_backspace;
        let out = button_actions(code, pressed, ui, cancel_pending, b_backspace, title);

        if ui.screen.is_none() {
            cancel_pending = false;
        } else if code == 2 && pressed && !cancel_pending {
            cancel_pending = true;
        }

        b_backspace = out.b_backspace;
        for action in out.iter() {
            match action {
                ButtonAction::SetInput(name, true) => {
                    assert!(b_backspace || name != "KEY_BS" || ui.help_visible || code == 2);
                    held.retain(|&h| h != name);
                    held.push(name);
                }
                ButtonAction::SetInput(name, false) => {
                    held.retain(|&h| h != name);
                }
                ButtonAction::PulseInput(_) => {}
                ButtonAction::TriggerButton(label) => {
                    if code != 2 {
                        assert_ne!(label, b"ES.CONFIG.BTN.BACK", "CloseConfig only from B press");
                    }
                }
            }
        }
        if code != 2 {
            assert_eq!(
                b_backspace, prev_b_backspace,
                "non-B codes never change b_backspace state"
            );
        } else if !pressed {
            assert!(!b_backspace, "B release always clears b_backspace");
        }
    }
}

struct SmallRng(u64);

impl SmallRng {
    fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}
