#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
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
use euphoria_switch::deko3d::budget::DKSH_TYPE_COMPUTE;
use euphoria_switch::deko3d::conv;
use euphoria_switch::deko3d::dksh::DkshError;
use euphoria_switch::deko3d::dksh::code_fits_in_budget;
use euphoria_switch::deko3d::dksh::parse_dksh;
use euphoria_switch::deko3d::dksh::program_cost;
use euphoria_switch::deko3d::ffi::DkImageFormat;
use euphoria_switch::deko3d::ffi::DkImageType;
use euphoria_switch::deko3d::ring::FLUSH_ENTRIES;
use euphoria_switch::deko3d::ring::RING_BUDGET;
use euphoria_switch::deko3d::ring::RingLedger;
use euphoria_switch::deko3d::slots::SlotPool;
use euphoria_switch::deko3d::store::ShaderStore;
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
use wgpu_types as wgt;
use yu_format::Codec;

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

fn synthetic_dksh(program_type: u32) -> Vec<u8> {
    let mut v = vec![0u8; 512];
    v[0..4].copy_from_slice(&0x4853_4b44u32.to_le_bytes());
    v[8..12].copy_from_slice(&256u32.to_le_bytes());
    v[12..16].copy_from_slice(&256u32.to_le_bytes());
    v[16..20].copy_from_slice(&24u32.to_le_bytes());
    v[20..24].copy_from_slice(&1u32.to_le_bytes());
    v[24..28].copy_from_slice(&program_type.to_le_bytes());
    v[32..36].copy_from_slice(&16u32.to_le_bytes());
    v
}

#[test]
fn dk_format_maps_all_63_supported_formats_and_rejects_the_13_unsupported() {
    use wgt::TextureFormat as T;

    let supported: [(T, DkImageFormat); 63] = [
        (T::R8Unorm, DkImageFormat::DkImageFormat_R8_Unorm),
        (T::R8Snorm, DkImageFormat::DkImageFormat_R8_Snorm),
        (T::R8Uint, DkImageFormat::DkImageFormat_R8_Uint),
        (T::R8Sint, DkImageFormat::DkImageFormat_R8_Sint),
        (T::R16Unorm, DkImageFormat::DkImageFormat_R16_Unorm),
        (T::R16Snorm, DkImageFormat::DkImageFormat_R16_Snorm),
        (T::R16Uint, DkImageFormat::DkImageFormat_R16_Uint),
        (T::R16Sint, DkImageFormat::DkImageFormat_R16_Sint),
        (T::R16Float, DkImageFormat::DkImageFormat_R16_Float),
        (T::Rg8Unorm, DkImageFormat::DkImageFormat_RG8_Unorm),
        (T::Rg8Snorm, DkImageFormat::DkImageFormat_RG8_Snorm),
        (T::Rg8Uint, DkImageFormat::DkImageFormat_RG8_Uint),
        (T::Rg8Sint, DkImageFormat::DkImageFormat_RG8_Sint),
        (T::R32Float, DkImageFormat::DkImageFormat_R32_Float),
        (T::R32Uint, DkImageFormat::DkImageFormat_R32_Uint),
        (T::R32Sint, DkImageFormat::DkImageFormat_R32_Sint),
        (T::Rg16Unorm, DkImageFormat::DkImageFormat_RG16_Unorm),
        (T::Rg16Snorm, DkImageFormat::DkImageFormat_RG16_Snorm),
        (T::Rg16Uint, DkImageFormat::DkImageFormat_RG16_Uint),
        (T::Rg16Sint, DkImageFormat::DkImageFormat_RG16_Sint),
        (T::Rg16Float, DkImageFormat::DkImageFormat_RG16_Float),
        (T::Rgba8Unorm, DkImageFormat::DkImageFormat_RGBA8_Unorm),
        (T::Rgba8UnormSrgb, DkImageFormat::DkImageFormat_RGBA8_Unorm_sRGB),
        (T::Rgba8Snorm, DkImageFormat::DkImageFormat_RGBA8_Snorm),
        (T::Rgba8Uint, DkImageFormat::DkImageFormat_RGBA8_Uint),
        (T::Rgba8Sint, DkImageFormat::DkImageFormat_RGBA8_Sint),
        (T::Bgra8Unorm, DkImageFormat::DkImageFormat_BGRA8_Unorm),
        (T::Bgra8UnormSrgb, DkImageFormat::DkImageFormat_BGRA8_Unorm_sRGB),
        (T::Rgb10a2Uint, DkImageFormat::DkImageFormat_RGB10A2_Uint),
        (T::Rgb10a2Unorm, DkImageFormat::DkImageFormat_RGB10A2_Unorm),
        (T::Rg11b10Ufloat, DkImageFormat::DkImageFormat_RG11B10_Float),
        (T::Rgb9e5Ufloat, DkImageFormat::DkImageFormat_E5BGR9_Float),
        (T::Rg32Float, DkImageFormat::DkImageFormat_RG32_Float),
        (T::Rg32Uint, DkImageFormat::DkImageFormat_RG32_Uint),
        (T::Rg32Sint, DkImageFormat::DkImageFormat_RG32_Sint),
        (T::Rgba16Unorm, DkImageFormat::DkImageFormat_RGBA16_Unorm),
        (T::Rgba16Snorm, DkImageFormat::DkImageFormat_RGBA16_Snorm),
        (T::Rgba16Uint, DkImageFormat::DkImageFormat_RGBA16_Uint),
        (T::Rgba16Sint, DkImageFormat::DkImageFormat_RGBA16_Sint),
        (T::Rgba16Float, DkImageFormat::DkImageFormat_RGBA16_Float),
        (T::Rgba32Float, DkImageFormat::DkImageFormat_RGBA32_Float),
        (T::Rgba32Uint, DkImageFormat::DkImageFormat_RGBA32_Uint),
        (T::Rgba32Sint, DkImageFormat::DkImageFormat_RGBA32_Sint),
        (T::Stencil8, DkImageFormat::DkImageFormat_S8),
        (T::Depth16Unorm, DkImageFormat::DkImageFormat_Z16),
        (T::Depth24Plus, DkImageFormat::DkImageFormat_Z24X8),
        (T::Depth24PlusStencil8, DkImageFormat::DkImageFormat_Z24S8),
        (T::Depth32Float, DkImageFormat::DkImageFormat_ZF32),
        (T::Depth32FloatStencil8, DkImageFormat::DkImageFormat_ZF32_X24S8),
        (T::Bc1RgbaUnorm, DkImageFormat::DkImageFormat_RGBA_BC1),
        (T::Bc1RgbaUnormSrgb, DkImageFormat::DkImageFormat_RGBA_BC1_sRGB),
        (T::Bc2RgbaUnorm, DkImageFormat::DkImageFormat_RGBA_BC2),
        (T::Bc2RgbaUnormSrgb, DkImageFormat::DkImageFormat_RGBA_BC2_sRGB),
        (T::Bc3RgbaUnorm, DkImageFormat::DkImageFormat_RGBA_BC3),
        (T::Bc3RgbaUnormSrgb, DkImageFormat::DkImageFormat_RGBA_BC3_sRGB),
        (T::Bc4RUnorm, DkImageFormat::DkImageFormat_R_BC4_Unorm),
        (T::Bc4RSnorm, DkImageFormat::DkImageFormat_R_BC4_Snorm),
        (T::Bc5RgUnorm, DkImageFormat::DkImageFormat_RG_BC5_Unorm),
        (T::Bc5RgSnorm, DkImageFormat::DkImageFormat_RG_BC5_Snorm),
        (T::Bc6hRgbUfloat, DkImageFormat::DkImageFormat_RGBA_BC6H_UF16_Float),
        (T::Bc6hRgbFloat, DkImageFormat::DkImageFormat_RGBA_BC6H_SF16_Float),
        (T::Bc7RgbaUnorm, DkImageFormat::DkImageFormat_RGBA_BC7_Unorm),
        (T::Bc7RgbaUnormSrgb, DkImageFormat::DkImageFormat_RGBA_BC7_Unorm_sRGB),
    ];
    let mut image_formats = BTreeSet::new();
    for (wgt_format, expected) in supported {
        let actual = conv::dk_format(wgt_format);
        assert_eq!(actual, Some(expected), "{wgt_format:?}");
        assert_ne!(actual.unwrap() as u32, DkImageFormat::DkImageFormat_None as u32);
        image_formats.insert(actual.unwrap() as u32);
    }
    assert_eq!(
        image_formats.len(),
        63,
        "all 63 mapped DkImageFormat values must be distinct"
    );

    let unsupported = [
        T::R64Uint,
        T::NV12,
        T::P010,
        T::Etc2Rgb8Unorm,
        T::Etc2Rgb8UnormSrgb,
        T::Etc2Rgb8A1Unorm,
        T::Etc2Rgb8A1UnormSrgb,
        T::Etc2Rgba8Unorm,
        T::Etc2Rgba8UnormSrgb,
        T::EacR11Unorm,
        T::EacR11Snorm,
        T::EacRg11Unorm,
        T::EacRg11Snorm,
    ];
    assert_eq!(supported.len() + unsupported.len(), 76);
    for f in unsupported {
        assert_eq!(conv::dk_format(f), None, "{f:?} must not map");
    }
}

#[test]
fn image_type_and_ms_mode_exhaustive_combinations() {
    use wgt::TextureDimension as D;

    for dim in [D::D1, D::D2, D::D3] {
        for &layers in &[1u32, 2, 64] {
            for &samples in &[1u32, 2, 4] {
                let desc = wgpu_hal::TextureDescriptor {
                    label: None,
                    size: wgt::Extent3d {
                        width: 128,
                        height: if dim == D::D1 { 1 } else { 128 },
                        depth_or_array_layers: layers,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: dim,
                    format: wgt::TextureFormat::Rgba8Unorm,
                    usage: wgt::TextureUses::RESOURCE,
                    memory_flags: wgpu_hal::MemoryFlags::empty(),
                    texture_binding_view_dimension: None,
                    view_formats: Vec::new(),
                };
                let ty = conv::image_type(&desc);
                let expected = match dim {
                    D::D1 => DkImageType::DkImageType_1D,
                    D::D3 => DkImageType::DkImageType_3D,
                    D::D2 => match (samples > 1, layers > 1) {
                        (false, false) => DkImageType::DkImageType_2D,
                        (true, false) => DkImageType::DkImageType_2DMS,
                        (false, true) => DkImageType::DkImageType_2DArray,
                        (true, true) => DkImageType::DkImageType_2DMSArray,
                    },
                };
                assert_eq!(ty, expected, "{dim:?} layers={layers} samples={samples}");
            }
        }
    }
    assert_eq!(conv::ms_mode(0), euphoria_switch::deko3d::ffi::DkMsMode::DkMsMode_1x);
    assert_eq!(conv::ms_mode(1), euphoria_switch::deko3d::ffi::DkMsMode::DkMsMode_1x);
    assert_eq!(conv::ms_mode(16), euphoria_switch::deko3d::ffi::DkMsMode::DkMsMode_1x);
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
                assert!(x >= -1.0 && y >= -1.0);
                assert!(
                    x + w <= out_w as f32 + 1.0,
                    "quad right edge within screen: x+w={} out_w={out_w}",
                    x + w
                );
                assert!(
                    y + h <= out_h as f32 + 1.0,
                    "quad bottom edge within screen: y+h={} out_h={out_h}",
                    y + h
                );
            }
            let expected_h = (out_h as f32 * base / 720.0).clamp(20.0, 56.0);
            assert_eq!(pointer_height(out_h, base), expected_h);
        }
    }
}

#[test]
fn dialogs_cp932_unmappable_fallback_and_empty_input_confirm() {
    let lossy = build_answer(true, 2, 1, Some("abc🙂def"), Codec::Cp932);
    assert_eq!(lossy.button, 1);
    assert_eq!(Codec::Cp932.decode(&lossy.text.unwrap(), b"t").unwrap(), "abc?def");

    let empty_ok = build_answer(true, 1, 1, Some(""), Codec::Cp932);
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
        codec: Codec::Cp932,
    };
    let (btn, text) = decide_dialog_answer(view, None, &mut kb);
    assert_eq!(btn, 1);
    assert_eq!(
        Codec::Cp932.decode(&text.unwrap(), b"t").unwrap(),
        "たいとる?名前",
        "unmappable emoji falls back to '?' so dialog never drops the answer"
    );
}

#[test]
fn shader_store_tolerates_blank_lines_extra_columns_and_repeated_keys() {
    let tmp = TempDir::new("store-fuzz");
    fs::write(tmp.path.join("a.dksh"), synthetic_dksh(0)).unwrap();
    fs::write(
        tmp.path.join("manifest.tsv"),
        b"\n\n  \nfirst\tmissing.dksh\ndup\ta.dksh\textra_ignored\ndup\tb.dksh\n",
    )
    .unwrap();
    let store = ShaderStore::new(&tmp.path.to_string_lossy());
    fs::write(tmp.path.join("b.dksh"), synthetic_dksh(DKSH_TYPE_COMPUTE)).unwrap();
    let loaded_dup = store.load("dup");
    assert!(loaded_dup.is_some(), "repeated key resolves to a valid manifest entry");
    assert!(store.load("first").is_none());
    assert!(store.load("").is_none());
    assert_eq!(
        store.load("dup"),
        loaded_dup,
        "second load is served consistently from cache"
    );

    let trailing_slash = ShaderStore::new(&format!("{}/", tmp.path.to_string_lossy()));
    assert!(
        trailing_slash.load("dup").is_some(),
        "trailing slash in dir path is normalized"
    );
}

#[test]
fn shader_store_rejects_non_utf8_manifest_without_panicking() {
    let tmp = TempDir::new("store-nonutf8");
    fs::write(tmp.path.join("manifest.tsv"), b"key\t\xff\xfeinvalid.dksh\n").unwrap();
    let store = ShaderStore::new(&tmp.path.to_string_lossy());
    assert!(store.load("key").is_none());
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
fn gamepad_every_physical_button_maps_to_expected_transition_and_slot5_is_silent() {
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
        if slot == 5 || slot > 16 {
            assert_eq!(mapped, 0);
        } else {
            assert_ne!(mapped, 0);
        }
    }
}

#[test]
fn ring_ledger_pop_front_tracks_unfenced_and_partial_reclaim() {
    let mut l = RingLedger::default();
    assert_eq!(l.pop_front(), None);
    l.add(10);
    l.fenced();
    l.add(7);
    l.fenced();
    l.add(3);
    assert_eq!((l.in_flight, l.unfenced, l.front()), (20, 3, Some(10)));
    assert_eq!(l.pop_front(), Some(10));
    assert_eq!((l.in_flight, l.unfenced, l.front()), (10, 3, Some(7)));
    assert_eq!(l.pop_front(), Some(7));
    assert_eq!((l.in_flight, l.unfenced, l.front()), (3, 3, None));

    l.clear();
    l.add(RING_BUDGET - FLUSH_ENTRIES);
    assert!(!l.exceeds_budget(0, FLUSH_ENTRIES, RING_BUDGET));
    assert!(l.exceeds_budget(1, FLUSH_ENTRIES, RING_BUDGET));
}

#[test]
fn slot_pool_release_reserved_zero_and_double_free_are_rejected() {
    let mut pool = SlotPool::new(4, true);
    assert_eq!(pool.allocate(), Some(1));
    assert_eq!(pool.allocate(), Some(2));
    assert_eq!(pool.allocate(), Some(3));
    assert_eq!(pool.allocate(), None);
    assert!(!pool.release(0), "reserved slot 0 cannot be released");
    assert!(!pool.release(4), "out-of-capacity release rejected");
    assert!(pool.release(2));
    assert!(!pool.release(2), "double release rejected");
    assert_eq!(pool.allocate(), Some(2));
}

#[test]
fn dksh_budget_and_truncated_sections_are_strictly_bounded() {
    assert!(!code_fits_in_budget(u32::MAX, 1));
    assert!(!code_fits_in_budget(0, u32::MAX));

    let mut bytes = synthetic_dksh(DKSH_TYPE_COMPUTE);
    bytes[12..16].copy_from_slice(&(u32::MAX - 100).to_le_bytes());
    assert_eq!(parse_dksh(&bytes), Err(DkshError::SectionOutOfBounds));

    let mut wrong_magic = synthetic_dksh(0);
    wrong_magic[0] = 0;
    assert_eq!(parse_dksh(&wrong_magic), Err(DkshError::BadMagic(0x4853_4b00)));

    let mut prog_offset_small = synthetic_dksh(0);
    prog_offset_small[16..20].copy_from_slice(&20u32.to_le_bytes());
    assert_eq!(parse_dksh(&prog_offset_small), Err(DkshError::SectionOutOfBounds));
}

#[test]
fn dksh_parsers_never_panic_under_random_bitflips_truncations_and_garbage() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("shaders");
    let seed_files: Vec<Vec<u8>> = ["manifest.tsv".to_string()]
        .into_iter()
        .map(|_| {
            let m = fs::read_to_string(dir.join("manifest.tsv")).unwrap();
            let first = m.lines().next().unwrap().split_once('\t').unwrap().1;
            fs::read(dir.join(first)).unwrap()
        })
        .collect();
    let seed = seed_files[0].clone();

    let mut rng = SmallRng(0xdead_beef_cafe_1234);
    for _ in 0..5_000 {
        let len = ((rng.next_u64() % (seed.len() as u64 + 64)) as usize).max(1);
        let mut bytes = if len <= seed.len() {
            seed[..len].to_vec()
        } else {
            let mut v = seed.clone();
            v.resize(len, 0);
            v
        };
        let flips = 1 + (rng.next_u64() % 8);
        for _ in 0..flips {
            let idx = (rng.next_u64() % bytes.len() as u64) as usize;
            let bit = 1u8 << (rng.next_u64() % 8);
            bytes[idx] ^= bit;
        }
        if let Ok(layout) = parse_dksh(&bytes) {
            assert_eq!(layout.program_count, 1);
            assert!(layout.code_end() <= bytes.len() as u64);
            assert!(layout.program_header_offset() + 64 <= bytes.len());
            let _ = program_cost(&layout, &bytes);
        }
    }

    for _ in 0..20_000 {
        let len = (rng.next_u64() % 600) as usize;
        let bytes: Vec<u8> = (0..len).map(|_| (rng.next_u64() & 0xff) as u8).collect();
        if let Ok(layout) = parse_dksh(&bytes) {
            let _ = program_cost(&layout, &bytes);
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
            config_visible: rng.next_u64() % 4 == 0,
            quick_load_dialog: rng.next_u64() % 4 == 0,
            quick_save_dialog: rng.next_u64() % 4 == 0,
            prev_select_dialog: rng.next_u64() % 4 == 0,
            help_visible: rng.next_u64() % 4 == 0,
        };
        let prev_b_backspace = b_backspace;
        let out = button_actions(code, pressed, ui, cancel_pending, b_backspace, title);

        if !ui.config_visible {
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
                ButtonAction::ActivateTaskLabel { label, .. } => {
                    if code != 2 {
                        assert_ne!(label, b"ES.CONFIG.BTN.BACK.ON", "CloseConfig only from B press");
                    }
                }
                ButtonAction::PulseInput(_) | ButtonAction::ActivateLabel(_) => {}
            }
        }
        if code != 2 {
            assert_eq!(
                b_backspace, prev_b_backspace,
                "non-B codes never change b_backspace state"
            );
        } else if !pressed {
            assert!(!b_backspace, "B release always clears b_backspace");
        } else if !ui.config_visible {
            assert_eq!(b_backspace, ui.help_visible && !cancel_pending || b_backspace);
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
