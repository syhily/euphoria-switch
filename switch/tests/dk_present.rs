#![allow(clippy::unwrap_used)]

#[cfg(all(feature = "gpu", not(feature = "gpu-probe"), not(target_os = "horizon")))]
#[path = "dk_present/scene_gpu.rs"]
mod scene_gpu;

use euphoria_switch::cursor_overlay::CursorGeometry;
use euphoria_switch::cursor_overlay::SWITCH_ARROW_BASE_HEIGHT;
use euphoria_switch::cursor_overlay::overlay_viewport;
use euphoria_switch::dk_present::dksh::DkshError;
use euphoria_switch::dk_present::dksh::parse_dksh_header;
use euphoria_switch::dk_present::geometry::letterbox_rect;
use euphoria_switch::dk_present::geometry::premultiply_rgba;

fn dksh_fixture(control_sz: u32, code_sz: u32) -> Vec<u8> {
    let total = (control_sz + code_sz) as usize;
    let mut bytes = vec![0u8; total];
    bytes[0..4].copy_from_slice(&0x4853_4b44u32.to_le_bytes());
    bytes[4..8].copy_from_slice(&24u32.to_le_bytes());
    bytes[8..12].copy_from_slice(&control_sz.to_le_bytes());
    bytes[12..16].copy_from_slice(&code_sz.to_le_bytes());
    bytes[16..20].copy_from_slice(&24u32.to_le_bytes());
    bytes[20..24].copy_from_slice(&1u32.to_le_bytes());
    bytes
}

#[cfg(feature = "gpu-probe")]
#[test]
fn probe_vectors_cover_all_kernels_and_propagate_state() {
    use euphoria_switch::dk_present::vectors;
    use yu_render::core::exact::ExactKernel;

    let mut seen = [false; ExactKernel::ALL.len()];
    for vector in vectors::vectors() {
        assert_eq!(vector.expected.len(), vectors::PIXELS * 4);
        vector.params.dispatch(|kernel, x, y| {
            assert!(x > 0 && y > 0);
            seen[kernel as usize] = true;
        });
        if vector.name == "mask-carry" {
            for pair in vector.expected.chunks_exact(8) {
                assert_eq!((pair[0], pair[4]), (86, 85));
            }
        }
    }
    assert!(seen.into_iter().all(|value| value));
}

#[test]
fn dksh_header_parses_valid_uam_layout() {
    let bytes = dksh_fixture(0x100, 0x200);
    let header = parse_dksh_header(&bytes).unwrap();
    assert_eq!(header.control_sz, 0x100);
    assert_eq!(header.code_sz, 0x200);
    assert_eq!(header.programs_off, 24);
    assert_eq!(header.num_programs, 1);
    assert_eq!(header.total_file_bytes(), 0x300);
}

#[test]
fn dksh_header_rejects_bad_magic_sizes_and_bounds() {
    assert_eq!(parse_dksh_header(&[0u8; 10]), Err(DkshError::Truncated));

    let mut bad_magic = dksh_fixture(0x100, 0x100);
    bad_magic[0] = 0;
    assert!(matches!(parse_dksh_header(&bad_magic), Err(DkshError::BadMagic(_))));

    let unaligned = dksh_fixture(0x101, 0x100);
    let unaligned = &unaligned[..0x101 + 0x100];
    assert!(matches!(
        parse_dksh_header(unaligned),
        Err(DkshError::MisalignedSectionSize { .. })
    ));

    let mut zero_prog = dksh_fixture(0x100, 0x100);
    zero_prog[20..24].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(parse_dksh_header(&zero_prog), Err(DkshError::NoPrograms));

    let mut past_control = dksh_fixture(0x100, 0x100);
    past_control[16..20].copy_from_slice(&0x100u32.to_le_bytes());
    assert_eq!(parse_dksh_header(&past_control), Err(DkshError::ControlOutOfBounds));

    let mut past_code = dksh_fixture(0x100, 0x200);
    past_code.truncate(0x200);
    assert_eq!(parse_dksh_header(&past_code), Err(DkshError::CodeOutOfBounds));
}

#[test]
fn letterbox_matches_touch_viewport_fit() {
    let r = letterbox_rect(1280, 720, 1024, 768);
    assert!((r.x - 160.0).abs() < 1e-4);
    assert_eq!((r.y, r.w, r.h), (0.0, 960.0, 720.0));

    let hd = letterbox_rect(1920, 1080, 1024, 768);
    assert_eq!((hd.x, hd.y, hd.w, hd.h), (240.0, 0.0, 1440.0, 1080.0));

    let same = letterbox_rect(1024, 768, 1024, 768);
    assert_eq!((same.x, same.y, same.w, same.h), (0.0, 0.0, 1024.0, 768.0));

    assert!(letterbox_rect(0, 720, 1024, 768).is_degenerate());
    assert!(letterbox_rect(1280, 720, 0, 768).is_degenerate());
}

#[test]
fn cursor_rect_tracks_scene_viewport_and_stays_on_screen() {
    let scene = letterbox_rect(1920, 1080, 1024, 768);
    let geometry = CursorGeometry {
        src_w: 46,
        src_h: 48,
        base_height: SWITCH_ARROW_BASE_HEIGHT,
        hotspot: (4.0, 4.0),
    };
    let (cx_mid, cy_mid, _, _) = overlay_viewport(geometry, (1920, 1080), (1024, 768), (512, 384));
    assert!(cx_mid > scene.x && cx_mid < scene.x + scene.w);
    assert!(cy_mid > scene.y && cy_mid < scene.y + scene.h);
    for (cx, cy) in [(0, 0), (512, 384), (1023, 767)] {
        let (x, y, w, h) = overlay_viewport(geometry, (1920, 1080), (1024, 768), (cx, cy));
        let (ox, oy) = yu_host::viewport::pointer_origin(1920, 1080, 1024, 768, (cx, cy));
        let scale = h / 48.0;
        assert!(x < ox && x + w > ox);
        assert!(y < oy && y + h > oy);
        assert!((x + 4.0 * scale - ox).abs() < 1e-3);
        assert!((y + 4.0 * scale - oy).abs() < 1e-3);
        assert!(ox >= scene.x && ox <= scene.x + scene.w);
        assert!(oy >= scene.y && oy <= scene.y + scene.h);
    }
}

#[test]
fn premultiply_rgba_pads_and_scales_channels_by_alpha() {
    let padded_row = 256;
    let mut padded = vec![0u8; padded_row * 2];
    padded[0..8].copy_from_slice(&[200, 100, 50, 128, 10, 20, 30, 255]);
    padded[padded_row..padded_row + 8].copy_from_slice(&[40, 80, 120, 64, 0, 0, 0, 0]);

    let out = premultiply_rgba(&padded, 2, 2, padded_row);
    assert_eq!(out.len(), 16);
    assert_eq!(out[0], ((200u32 * 128 + 127) / 255) as u8);
    assert_eq!(out[1], ((100u32 * 128 + 127) / 255) as u8);
    assert_eq!(out[2], ((50u32 * 128 + 127) / 255) as u8);
    assert_eq!(out[3], 128);
    assert_eq!(out[4..8], [10, 20, 30, 255]);
    assert_eq!(
        out[8..12],
        [
            ((40u32 * 64 + 127) / 255) as u8,
            ((80u32 * 64 + 127) / 255) as u8,
            ((120u32 * 64 + 127) / 255) as u8,
            64
        ]
    );
}

#[test]
fn release_logging_is_compiled_out_and_never_creates_switch_log() {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cargo_toml = std::fs::read_to_string(manifest_dir.join("Cargo.toml")).unwrap();
    assert!(
        cargo_toml.contains("release_max_level_off"),
        "log dependency must enable release_max_level_off"
    );

    if !cfg!(debug_assertions) {
        assert!(!euphoria_switch::logger::debug_logging_enabled());
        let tmp = std::env::temp_dir().join(format!("euphoria-release-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let log_path = tmp.join("switch.log");
        euphoria_switch::logger::init_at(&log_path, log::LevelFilter::Info);
        log::error!("release build must drop this record");
        log::info!("release build must drop this record");
        assert_eq!(log::max_level(), log::LevelFilter::Off);
        assert!(!log_path.exists(), "release build must not create a log file");
        assert!(!tmp.join("switch.log").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    } else {
        assert!(euphoria_switch::logger::debug_logging_enabled());
    }
}
