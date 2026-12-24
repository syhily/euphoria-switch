#![allow(clippy::unwrap_used)]

use euphoria_switch::app_flow::SPLASH_MAX_HOLD_FRAMES;
use euphoria_switch::app_flow::SPLASH_MIN_HOLD_FRAMES;
use euphoria_switch::app_flow::SplashGate;
use euphoria_switch::app_flow::surface_has_visible_content;
use yu_render::core::Surface;

fn solid(w: u32, h: u32, rgba: [u8; 4]) -> Surface {
    Surface::new(w, h, rgba)
}

#[test]
fn splash_surface_is_1024x768_and_visibly_nonblack() {
    let surface = euphoria_switch::splash_surface().unwrap();
    assert_eq!((surface.width, surface.height), (1024, 768));
    assert_eq!(surface.rgba.len(), 1024 * 768 * 4);
    assert!(surface_has_visible_content(&surface));
}

#[test]
fn surface_visibility_ignores_pure_black_and_isolated_noise() {
    assert!(!surface_has_visible_content(&solid(64, 64, [0, 0, 0, 255])));
    assert!(!surface_has_visible_content(&Surface {
        width: 0,
        height: 0,
        rgba: Vec::new(),
    }));

    let mut noise = solid(256, 256, [0, 0, 0, 255]);
    for index in 0..4usize {
        let at = index * 1024;
        noise.rgba[at] = 255;
        noise.rgba[at + 3] = 255;
    }
    assert!(!surface_has_visible_content(&noise));

    let mut text_like = solid(1024, 768, [0, 0, 0, 255]);
    for y in 300..330usize {
        for x in 380..620usize {
            let at = (y * 1024 + x) * 4;
            text_like.rgba[at] = 240;
            text_like.rgba[at + 1] = 240;
            text_like.rgba[at + 2] = 240;
        }
    }
    assert!(surface_has_visible_content(&text_like));
}

#[test]
fn splash_gate_holds_until_visible_frame_after_min_frames() {
    let black = solid(64, 64, [0, 0, 0, 255]);
    let lit = solid(64, 64, [220, 180, 200, 255]);
    let mut gate = SplashGate::new(true);

    assert!(gate.observe(Some(&lit)), "held until minimum hold frames elapsed");
    assert!(gate.observe(Some(&lit)));
    assert!(gate.holding());

    for _ in 0..(SPLASH_MIN_HOLD_FRAMES - 2) {
        assert!(gate.observe(Some(&black)));
    }
    assert!(gate.observe(Some(&black)), "black frames stay on splash");
    assert!(!gate.observe(Some(&lit)), "first lit frame releases splash");
    assert!(!gate.holding());
    assert!(
        !gate.observe(Some(&black)),
        "once released never re-engages on later black frames"
    );
}

#[test]
fn splash_gate_releases_on_timeout_or_force_release_or_disabled() {
    let black = solid(16, 16, [0, 0, 0, 255]);
    let mut timeout_gate = SplashGate::new(true);
    for _ in 0..(SPLASH_MAX_HOLD_FRAMES - 1) {
        assert!(timeout_gate.observe(Some(&black)));
    }
    assert!(!timeout_gate.observe(Some(&black)));

    let mut forced = SplashGate::new(true);
    forced.force_release();
    assert!(!forced.observe(Some(&black)));

    let mut disabled = SplashGate::new(false);
    assert!(!disabled.observe(None));
}

#[test]
fn host_fonts_share_single_decompression_and_match_sources() {
    let first = euphoria_switch::host_fonts();
    let second = euphoria_switch::host_fonts();
    assert_eq!(first.len(), 3);
    for (a, b) in first.iter().zip(&second) {
        assert!(
            std::sync::Arc::ptr_eq(a, b),
            "repeated host_fonts() calls must reuse the same Arc buffers"
        );
    }
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for (font, name) in first.iter().zip(["OPPOSans.ttf", "MiSans.ttf", "OPPOSerif.ttf"]) {
        let raw = std::fs::read(repo.join("localization/fonts").join(name)).unwrap();
        assert_eq!(
            font.as_slice(),
            raw.as_slice(),
            "{name} decompresses to exact TTF bytes"
        );
    }
}
