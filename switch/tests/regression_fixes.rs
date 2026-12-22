#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

use euphoria_switch::deko3d::budget::DKSH_TYPE_COMPUTE;
use euphoria_switch::deko3d::budget::MAX_PER_WARP_SCRATCH_BYTES;
use euphoria_switch::deko3d::budget::MIN_PER_WARP_SCRATCH_BYTES;
use euphoria_switch::deko3d::budget::PLACEHOLDER_MEM_FLAGS;
use euphoria_switch::deko3d::budget::align_per_warp_scratch;
use euphoria_switch::deko3d::budget::max_compute_scratch_in_dksh_files;
use euphoria_switch::deko3d::budget::memblock_has_cpu_access;
use euphoria_switch::deko3d::budget::scratch_within_budget;
use euphoria_switch::deko3d::budget::select_queue_per_warp_scratch;
use euphoria_switch::deko3d::dksh::parse_dksh;
use euphoria_switch::deko3d::dksh::program_cost;
use euphoria_switch::deko3d::ffi::DkMemBlockFlags_CpuCached;
use euphoria_switch::deko3d::ffi::DkMemBlockFlags_CpuUncached;
use euphoria_switch::deko3d::ffi::DkMemBlockFlags_GpuCached;
use euphoria_switch::deko3d::ffi::DkMemBlockFlags_Image;
use euphoria_switch::deko3d::store::ShaderStore;
use euphoria_switch::dialogs::DialogPlan;
use euphoria_switch::dialogs::KeyboardProvider;
use euphoria_switch::dialogs::PendingDialogView;
use euphoria_switch::dialogs::build_answer;
use euphoria_switch::dialogs::cancel_button;
use euphoria_switch::dialogs::decide_dialog_answer;
use euphoria_switch::dialogs::non_input_answer;
use euphoria_switch::dialogs::swkbd_max_chars;
use euphoria_switch::dialogs::truncate_to_char_limit;
use euphoria_switch::exception_kind_label;
use euphoria_switch::input::ButtonAction;
use euphoria_switch::input::UiFlags;
use euphoria_switch::input::button_actions;
use euphoria_switch::logger::FileLogger;
use yu_format::Codec;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("euphoria-switch-{name}-{}", std::process::id()));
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

fn synthetic_dksh(program_type: u32, per_warp_scratch: u32) -> Vec<u8> {
    let mut v = vec![0u8; 512];
    v[0..4].copy_from_slice(&0x4853_4b44u32.to_le_bytes());
    v[8..12].copy_from_slice(&256u32.to_le_bytes());
    v[12..16].copy_from_slice(&256u32.to_le_bytes());
    v[16..20].copy_from_slice(&24u32.to_le_bytes());
    v[20..24].copy_from_slice(&1u32.to_le_bytes());
    v[24..28].copy_from_slice(&program_type.to_le_bytes());
    v[32..36].copy_from_slice(&16u32.to_le_bytes());
    v[44..48].copy_from_slice(&per_warp_scratch.to_le_bytes());
    v
}

#[test]
fn placeholder_mem_flags_include_cpu_access_and_image_usage() {
    assert!(memblock_has_cpu_access(PLACEHOLDER_MEM_FLAGS));
    assert_ne!(PLACEHOLDER_MEM_FLAGS & DkMemBlockFlags_CpuUncached, 0);
    assert_ne!(PLACEHOLDER_MEM_FLAGS & DkMemBlockFlags_Image, 0);
    assert_ne!(PLACEHOLDER_MEM_FLAGS & DkMemBlockFlags_GpuCached, 0);
    assert!(!memblock_has_cpu_access(
        DkMemBlockFlags_GpuCached | DkMemBlockFlags_Image
    ));
    assert!(memblock_has_cpu_access(
        DkMemBlockFlags_CpuCached | DkMemBlockFlags_GpuCached
    ));
    assert!(!memblock_has_cpu_access(0));

    let plan = euphoria_switch::deko3d::open_plan::build_open_plan(4096).unwrap();
    let ph = &plan.blocks[5];
    assert_eq!(ph.kind, euphoria_switch::deko3d::open_plan::OpenBlockKind::Placeholder);
    assert_eq!(ph.flags, PLACEHOLDER_MEM_FLAGS);
    assert!(memblock_has_cpu_access(ph.flags));
}

#[test]
fn shipped_compute_shaders_fit_selected_queue_scratch_budget() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("shaders");
    let manifest = fs::read_to_string(dir.join("manifest.tsv")).unwrap();
    let mut buffers = Vec::new();
    let mut compute_costs = Vec::new();
    for line in manifest.lines() {
        let (_, name) = line.split_once('\t').unwrap();
        let bytes = fs::read(dir.join(name)).unwrap();
        let layout = parse_dksh(&bytes).unwrap();
        let cost = program_cost(&layout, &bytes).unwrap();
        let ty = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
        if ty == DKSH_TYPE_COMPUTE {
            compute_costs.push(cost.per_warp_scratch_bytes);
        }
        buffers.push(bytes);
    }
    assert_eq!(compute_costs.len(), 2);

    let max_from_files = max_compute_scratch_in_dksh_files(buffers.iter().map(Vec::as_slice));
    assert_eq!(max_from_files, compute_costs.iter().copied().max().unwrap());
    let budget = select_queue_per_warp_scratch(&[max_from_files.min(MAX_PER_WARP_SCRATCH_BYTES)]);
    assert!(budget % 512 == 0);
    assert!(budget <= MAX_PER_WARP_SCRATCH_BYTES);
    for c in compute_costs
        .iter()
        .copied()
        .filter(|c| *c <= MAX_PER_WARP_SCRATCH_BYTES)
    {
        assert!(
            scratch_within_budget(c, budget),
            "compute shader {c} fits budget {budget}"
        );
    }
    assert_eq!(compute_costs.iter().min().copied(), Some(2048));
    assert!(scratch_within_budget(2048, budget));
}

#[test]
fn scratch_budget_math_saturates_and_never_allows_over_budget_submission() {
    assert_eq!(align_per_warp_scratch(0), Some(0));
    assert_eq!(align_per_warp_scratch(1), Some(512));
    assert_eq!(align_per_warp_scratch(512), Some(512));
    assert_eq!(align_per_warp_scratch(513), Some(1024));
    assert_eq!(
        align_per_warp_scratch(MAX_PER_WARP_SCRATCH_BYTES),
        Some(MAX_PER_WARP_SCRATCH_BYTES)
    );
    assert_eq!(align_per_warp_scratch(MAX_PER_WARP_SCRATCH_BYTES + 1), None);
    assert_eq!(align_per_warp_scratch(u32::MAX), None);

    assert_eq!(select_queue_per_warp_scratch(&[]), MIN_PER_WARP_SCRATCH_BYTES);
    assert_eq!(select_queue_per_warp_scratch(&[100, 200]), MIN_PER_WARP_SCRATCH_BYTES);
    assert_eq!(select_queue_per_warp_scratch(&[4097]), 4608);
    assert_eq!(
        select_queue_per_warp_scratch(&[MAX_PER_WARP_SCRATCH_BYTES + 1]),
        MIN_PER_WARP_SCRATCH_BYTES,
        "oversized requirement is capped and rejected by scratch_within_budget checks"
    );
    assert!(scratch_within_budget(2048, 2048));
    assert!(!scratch_within_budget(2049, 2048));
    assert!(!scratch_within_budget(2048, MAX_PER_WARP_SCRATCH_BYTES + 1));

    let mut non_compute = synthetic_dksh(0, 999_999);
    non_compute[24..28].copy_from_slice(&4u32.to_le_bytes());
    let compute = synthetic_dksh(DKSH_TYPE_COMPUTE, 4096);
    let refs: Vec<&[u8]> = vec![&non_compute, &compute];
    assert_eq!(max_compute_scratch_in_dksh_files(refs.into_iter()), 4096);
    let garbage = vec![0u8; 64];
    assert_eq!(
        max_compute_scratch_in_dksh_files(std::iter::once(garbage.as_slice())),
        MIN_PER_WARP_SCRATCH_BYTES
    );
}

#[test]
fn shader_store_recovers_from_missing_manifest_and_reads_each_shader_once() {
    let tmp = TempDir::new("store-retry");
    let store = ShaderStore::new(&tmp.path.to_string_lossy());
    assert_eq!(store.load("key1"), None);

    let file_name = "shader_a.dksh";
    fs::write(tmp.path.join(file_name), synthetic_dksh(DKSH_TYPE_COMPUTE, 2048)).unwrap();
    assert_eq!(store.load("key1"), None, "still no manifest written yet");

    fs::write(tmp.path.join("manifest.tsv"), format!("key1\t{file_name}\n")).unwrap();
    let loaded = store.load("key1").unwrap();
    assert_eq!(loaded, synthetic_dksh(DKSH_TYPE_COMPUTE, 2048));

    fs::remove_file(tmp.path.join(file_name)).unwrap();
    fs::remove_file(tmp.path.join("manifest.tsv")).unwrap();
    assert_eq!(
        store.load("key1").unwrap(),
        loaded,
        "cached shader must be served from memory without re-reading deleted disk files"
    );
}

#[test]
fn shader_store_rejects_invalid_dksh_and_path_traversal_manifest_entries() {
    let tmp = TempDir::new("store-invalid");
    fs::write(tmp.path.join("bad.dksh"), b"not a dksh file").unwrap();
    fs::write(tmp.path.join("evil.dksh"), synthetic_dksh(0, 0)).unwrap();
    let outside = tmp
        .path
        .parent()
        .unwrap()
        .join(format!("outside-{}.dksh", std::process::id()));
    fs::write(&outside, synthetic_dksh(0, 0)).unwrap();
    struct CleanUp(PathBuf);
    impl Drop for CleanUp {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let _guard = CleanUp(outside.clone());
    let outside_name = outside.file_name().unwrap().to_str().unwrap().to_owned();

    fs::write(
        tmp.path.join("manifest.tsv"),
        format!("bad\tbad.dksh\nmissing\tmissing.dksh\ntraverse\t../{outside_name}\nbackslash\t..\\{outside_name}\n"),
    )
    .unwrap();

    let store = ShaderStore::new(&tmp.path.to_string_lossy());
    assert_eq!(store.load("bad"), None);
    assert_eq!(store.load("missing"), None);
    assert_eq!(store.load("traverse"), None);
    assert_eq!(store.load("backslash"), None);

    fs::write(tmp.path.join("bad.dksh"), synthetic_dksh(0, 0)).unwrap();
    assert!(
        store.load("bad").is_some(),
        "failed parse is not negatively cached forever"
    );
}

#[test]
fn shader_store_handles_concurrent_loads_from_many_threads() {
    let tmp = TempDir::new("store-concurrent");
    for i in 0..8 {
        let name = format!("s{i}.dksh");
        fs::write(tmp.path.join(&name), synthetic_dksh(0, 0)).unwrap();
    }
    let manifest: String = (0..8).map(|i| format!("k{i}\ts{i}.dksh\n")).collect();
    fs::write(tmp.path.join("manifest.tsv"), manifest).unwrap();
    let store = Arc::new(ShaderStore::new(&tmp.path.to_string_lossy()));
    let handles: Vec<_> = (0..16)
        .map(|t| {
            let store = store.clone();
            std::thread::spawn(move || {
                for step in 0..200 {
                    let k = format!("k{}", (t * 7 + step) % 8);
                    assert!(store.load(&k).is_some());
                    assert!(store.load("nonexistent").is_none());
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}

#[test]
fn dialog_buttons_and_text_limits_respect_vm_contracts() {
    assert_eq!(cancel_button(1, 1), 1);
    assert_eq!(cancel_button(5, 1), 1);
    assert_eq!(cancel_button(1, 2), 2);
    assert_eq!(cancel_button(1, 3), 3);
    assert_eq!(non_input_answer(2, 1), 1);
    assert_eq!(non_input_answer(2, 99), 2);
    assert_eq!(non_input_answer(0, 0), 1);

    assert_eq!(swkbd_max_chars(0), 64);
    assert_eq!(swkbd_max_chars(16), 16);
    assert_eq!(swkbd_max_chars(100_000), 500);

    assert_eq!(truncate_to_char_limit("あいうえお", 3), "あいう");
    assert_eq!(truncate_to_char_limit("aあ🙂b", 3), "aあ🙂");
    assert_eq!(truncate_to_char_limit("abc", 0), "abc", "limit 0 means unlimited");
    assert_eq!(truncate_to_char_limit("abc", 10), "abc");

    let ok = build_answer(true, 2, 1, Some("テストabc"), Codec::Cp932);
    assert_eq!(ok.button, 1);
    let encoded = ok.text.as_ref().unwrap();
    assert_eq!(Codec::Cp932.decode(encoded, b"test").unwrap(), "テストabc");

    let cancel = build_answer(true, 3, 1, None, Codec::Cp932);
    assert_eq!(
        cancel,
        DialogPlan {
            button: 3,
            text: Some(Vec::new())
        }
    );

    let utf8 = build_answer(true, 1, 1, Some("中文🙂"), Codec::Utf8);
    assert_eq!(utf8.text.unwrap(), "中文🙂".as_bytes().to_vec());
}

type PromptCall = (String, String, String, u32);

struct RecordingKeyboard {
    result: Option<String>,
    calls: Arc<Mutex<Vec<PromptCall>>>,
}

impl KeyboardProvider for RecordingKeyboard {
    fn prompt_text(&mut self, header: &str, guide: &str, initial: &str, max_chars: u32) -> Option<String> {
        self.calls
            .lock()
            .unwrap()
            .push((header.to_string(), guide.to_string(), initial.to_string(), max_chars));
        self.result.clone()
    }
}

#[test]
fn decide_dialog_answer_non_input_never_invokes_keyboard() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut kb = RecordingKeyboard {
        result: Some("SHOULD NOT BE USED".to_string()),
        calls: calls.clone(),
    };
    let view = PendingDialogView {
        caption: b"Title",
        text: b"Message body",
        default_input: b"",
        buttons_count: 2,
        default_button: 1,
        input: false,
        input_limit: 0,
        codec: Codec::Cp932,
    };
    let (button, text) = decide_dialog_answer(view, None, &mut kb);
    assert_eq!((button, text), (1, None));
    assert!(calls.lock().unwrap().is_empty(), "non-input dialog must not open swkbd");

    let mut kb2 = RecordingKeyboard {
        result: Some("anything".to_string()),
        calls: Arc::new(Mutex::new(Vec::new())),
    };
    let mut cancel_view = view;
    cancel_view.default_button = 2;
    let (button2, _) = decide_dialog_answer(cancel_view, None, &mut kb2);
    assert_eq!(button2, 2);
}

#[test]
fn decide_dialog_answer_input_encodes_codec_truncates_and_handles_cancel() {
    let default_bytes = Codec::Cp932.encode("初期値", b"seed").unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut kb = RecordingKeyboard {
        result: Some("新しい名前XYZ".to_string()),
        calls: calls.clone(),
    };
    let view = PendingDialogView {
        caption: b"Name",
        text: b"Enter name",
        default_input: &default_bytes,
        buttons_count: 2,
        default_button: 1,
        input: true,
        input_limit: 4,
        codec: Codec::Cp932,
    };
    let (button, text) = decide_dialog_answer(view, None, &mut kb);
    assert_eq!(button, 1);
    let bytes = text.unwrap();
    assert_eq!(
        Codec::Cp932.decode(&bytes, b"out").unwrap(),
        "新しい名前".chars().take(4).collect::<String>()
    );
    {
        let log = calls.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].0, "Name");
        assert!(log[0].1.contains("Name") && log[0].1.contains("Enter name"));
        assert_eq!(log[0].2, "初期値");
        assert_eq!(log[0].3, 4);
    }

    let mut cancel_kb = RecordingKeyboard {
        result: None,
        calls: Arc::new(Mutex::new(Vec::new())),
    };
    let (cancel_button, cancel_text) = decide_dialog_answer(view, None, &mut cancel_kb);
    assert_eq!(cancel_button, 2);
    assert_eq!(
        cancel_text
            .as_deref()
            .and_then(|b| Codec::Cp932.decode(b, b"test").ok())
            .as_deref(),
        Some("初期値"),
        "cancel preserves default_input so cancelling never clears the bound string variable"
    );
}

#[test]
fn file_logger_writes_records_respects_level_and_appends_across_instances() {
    let tmp = TempDir::new("logger");
    let path = tmp.path.join("nested").join("switch.log");
    let logger = FileLogger::create(&path, log::LevelFilter::Info).unwrap();
    assert_eq!(logger.level(), log::LevelFilter::Info);
    let log_ref: &dyn log::Log = &logger;
    log_ref.log(
        &log::Record::builder()
            .args(format_args!("deko3d fatal message {}", 42))
            .level(log::Level::Error)
            .target("deko3d")
            .build(),
    );
    log_ref.log(
        &log::Record::builder()
            .args(format_args!("debug noise should be filtered"))
            .level(log::Level::Debug)
            .target("deko3d")
            .build(),
    );
    log_ref.flush();
    drop(logger);

    let second = FileLogger::create(&path, log::LevelFilter::Warn).unwrap();
    assert_eq!(second.level(), log::LevelFilter::Warn);
    let log_ref2: &dyn log::Log = &second;
    log_ref2.log(
        &log::Record::builder()
            .args(format_args!("second session"))
            .level(log::Level::Warn)
            .target("switch")
            .build(),
    );
    log_ref2.flush();

    let content = fs::read_to_string(&path).unwrap();
    assert!(
        content.contains("[ERROR][deko3d] deko3d fatal message 42"),
        "got: {content}"
    );
    assert!(!content.contains("debug noise"));
    assert!(content.contains("[WARN][switch] second session"));
}

#[test]
fn title_screen_host_actions_only_route_config_to_subtask() {
    for title in [true, false] {
        for ui in [
            UiFlags::default(),
            UiFlags {
                quick_save_dialog: true,
                ..UiFlags::default()
            },
            UiFlags {
                quick_load_dialog: true,
                ..UiFlags::default()
            },
        ] {
            let plus = button_actions(18, true, ui, false, false, title);
            assert_eq!(
                plus.actions[0],
                Some(ButtonAction::ActivateTaskLabel {
                    task: if title { "es.IDSubTask" } else { "es.IDBtnTask" },
                    label: if title {
                        b"ES.TITLE.BTN.CONFIG.ON".as_slice()
                    } else {
                        b"ES.GAMEMAIN.BTN.MENU.ON".as_slice()
                    },
                })
            );
        }
    }

    for code in [16u8, 17, 19, 20] {
        for ui in [
            UiFlags::default(),
            UiFlags {
                quick_save_dialog: true,
                ..UiFlags::default()
            },
            UiFlags {
                quick_load_dialog: true,
                ..UiFlags::default()
            },
        ] {
            let out = button_actions(code, true, ui, false, false, true);
            assert_eq!(
                out.actions,
                [None, None, None],
                "title screen must suppress gameplay host action code {code}"
            );
            assert_eq!(
                out.actions,
                button_actions(code, true, ui, false, false, true).actions,
                "button press is deterministic"
            );
        }
    }

    let ingame_x = button_actions(16, true, UiFlags::default(), false, false, false);
    assert_eq!(
        ingame_x.actions[0],
        Some(ButtonAction::ActivateTaskLabel {
            task: "es.IDBtnTask",
            label: b"ES.GAMEMAIN.BTN.SAVE.ON",
        })
    );
}

#[test]
fn exception_kind_labels_match_libnx_thread_exception_desc() {
    assert_eq!(exception_kind_label(0x100), "instruction_abort");
    assert_eq!(exception_kind_label(0x101), "other");
    assert_eq!(exception_kind_label(0x102), "misaligned_pc");
    assert_eq!(exception_kind_label(0x103), "misaligned_sp");
    assert_eq!(exception_kind_label(0x104), "trap");
    assert_eq!(exception_kind_label(0x106), "serror");
    assert_eq!(exception_kind_label(0x301), "bad_svc");
    assert_eq!(exception_kind_label(0x999), "unknown");
}

#[test]
fn one_dimensional_textures_and_views_map_to_1d_image_type() {
    use euphoria_switch::deko3d::conv;
    use euphoria_switch::deko3d::ffi::DkImageType;
    use wgpu_types as wgt;

    let desc_1d = wgpu_hal::TextureDescriptor {
        label: Some("d1"),
        size: wgt::Extent3d {
            width: 256,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 8,
        sample_count: 1,
        dimension: wgt::TextureDimension::D1,
        format: wgt::TextureFormat::Rgba8Unorm,
        usage: wgt::TextureUses::RESOURCE,
        memory_flags: wgpu_hal::MemoryFlags::empty(),
        texture_binding_view_dimension: Some(wgt::TextureViewDimension::D1),
        view_formats: Vec::new(),
    };
    assert_eq!(conv::image_type(&desc_1d), DkImageType::DkImageType_1D);
    assert_eq!(
        conv::view_type(wgt::TextureViewDimension::D1, false),
        DkImageType::DkImageType_1D
    );
}

#[test]
fn button_actions_exhaustive_input_domain_never_leaks_title_save_or_config_leaks() {
    for code in 0u8..=255 {
        for title in [false, true] {
            for flags in 0u32..32 {
                let ui = UiFlags {
                    config_visible: flags & 1 != 0,
                    quick_load_dialog: flags & 2 != 0,
                    quick_save_dialog: flags & 4 != 0,
                    prev_select_dialog: flags & 8 != 0,
                    help_visible: flags & 16 != 0,
                };
                for pressed in [false, true] {
                    for cancel_pending in [false, true] {
                        let out = button_actions(code, pressed, ui, cancel_pending, false, title);
                        assert!(
                            out.actions.len() == 3,
                            "bounded outcome size for code {code} pressed {pressed}"
                        );
                        if code == 2 && ui.config_visible && pressed {
                            if cancel_pending {
                                assert!(out.iter().next().is_none());
                            } else {
                                assert_eq!(
                                    out.actions[0],
                                    Some(ButtonAction::ActivateTaskLabel {
                                        task: if title { "es.IDSubTask" } else { "es.IDBtnTask" },
                                        label: b"ES.CONFIG.BTN.BACK.ON",
                                    })
                                );
                            }
                        }
                        if title && code != 18 && pressed {
                            for action in out.iter() {
                                match action {
                                    ButtonAction::ActivateTaskLabel { label, .. } => {
                                        assert!(
                                            label != b"ES.GAMEMAIN.BTN.SAVE.ON"
                                                && label != b"ES.GAMEMAIN.BTN.LOAD.ON"
                                                && label != b"ES.GAMEMAIN.BTN.QSAVE.ON"
                                                && label != b"ES.GAMEMAIN.BTN.QLOAD.ON",
                                            "title screen never jumps es_gamemain save/load labels (code {code})"
                                        );
                                    }
                                    ButtonAction::ActivateLabel(label) => {
                                        if code != 23 || !ui.prev_select_dialog {
                                            assert_ne!(label, b"ES.QSAVE.BTN.YES.ON");
                                            assert_ne!(label, b"ES.QLOADCONF.BTN.YES.ON");
                                        }
                                    }
                                    ButtonAction::SetInput(_, _) | ButtonAction::PulseInput(_) => {}
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn queue_scratch_budget_from_manifest_dir_succeeds_and_rejects_excessive_compute() {
    use euphoria_switch::deko3d::budget::queue_scratch_budget_from_manifest_dir;

    let tmp = TempDir::new("manifest-scratch");
    let dir = tmp.path.to_string_lossy().to_string();
    assert!(queue_scratch_budget_from_manifest_dir(&dir).is_err());

    fs::write(tmp.path.join("manifest.tsv"), "frag\tf.dksh\ncomp\tc.dksh\n").unwrap();
    fs::write(tmp.path.join("f.dksh"), synthetic_dksh(4, 800_000)).unwrap();
    fs::write(tmp.path.join("c.dksh"), synthetic_dksh(DKSH_TYPE_COMPUTE, 4096)).unwrap();
    assert_eq!(queue_scratch_budget_from_manifest_dir(&dir).unwrap(), 4096);

    fs::write(
        tmp.path.join("c.dksh"),
        synthetic_dksh(DKSH_TYPE_COMPUTE, MAX_PER_WARP_SCRATCH_BYTES + 1),
    )
    .unwrap();
    assert_eq!(
        queue_scratch_budget_from_manifest_dir(&dir).unwrap(),
        MAX_PER_WARP_SCRATCH_BYTES,
        "oversized compute stages are clamped to the queue local-memory budget"
    );

    fs::write(tmp.path.join("c.dksh"), synthetic_dksh(DKSH_TYPE_COMPUTE, 4096)).unwrap();
    assert_eq!(queue_scratch_budget_from_manifest_dir(&dir).unwrap(), 4096);
}

#[test]
fn open_plan_pure_model_covers_all_blocks_and_cleanup_order_is_reverse() {
    use euphoria_switch::deko3d::open_plan::OpenBlockKind;
    use euphoria_switch::deko3d::open_plan::block_at;
    use euphoria_switch::deko3d::open_plan::blocks_to_destroy_on_failure;
    use euphoria_switch::deko3d::open_plan::build_open_plan;

    for scratch in [0u32, 1, 2048, 8192, 65_536] {
        let plan = build_open_plan(scratch).unwrap();
        assert_eq!(plan.blocks.len(), 6);
        let kinds: Vec<_> = plan.blocks.iter().map(|b| b.kind).collect();
        assert_eq!(
            kinds,
            [
                OpenBlockKind::Zeros,
                OpenBlockKind::Code,
                OpenBlockKind::Images,
                OpenBlockKind::Samplers,
                OpenBlockKind::Ubo,
                OpenBlockKind::Placeholder,
            ]
        );
        for spec in &plan.blocks {
            assert!(spec.size > 0 && spec.size % 4096 == 0, "{:?} aligned size", spec.kind);
            assert_ne!(spec.flags & (1 | 8), 0, "{:?} GPU cached", spec.kind);
        }
        for kind in [
            OpenBlockKind::Zeros,
            OpenBlockKind::Code,
            OpenBlockKind::Images,
            OpenBlockKind::Samplers,
            OpenBlockKind::Ubo,
            OpenBlockKind::Placeholder,
        ] {
            assert!(
                memblock_has_cpu_access(block_at(&plan, kind).unwrap().flags),
                "{kind:?} is CPU accessible for CPU descriptor/clear writes"
            );
        }
        assert!(plan.queue_scratch_per_warp >= scratch);
        assert!(plan.queue_scratch_per_warp % 512 == 0);
    }
    assert!(build_open_plan(MAX_PER_WARP_SCRATCH_BYTES + 1).is_err());
    let manifest_plan =
        euphoria_switch::deko3d::open_plan::open_plan_from_manifest_dir("switch/shaders").or_else(|_| {
            euphoria_switch::deko3d::open_plan::open_plan_from_manifest_dir(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/shaders"
            ))
        });
    if let Ok(plan) = manifest_plan {
        assert!(plan.queue_scratch_per_warp <= MAX_PER_WARP_SCRATCH_BYTES);
        assert!(plan.queue_scratch_per_warp >= 2048);
    }

    let handles = [Some("a"), None, Some("b"), None, Some("c"), None];
    assert_eq!(
        blocks_to_destroy_on_failure(&handles),
        vec![&"c", &"b", &"a"],
        "reverse-order cleanup only of allocated blocks"
    );
    let none_handles: [Option<u32>; 2] = [None, None];
    assert!(blocks_to_destroy_on_failure(&none_handles).is_empty());
}
