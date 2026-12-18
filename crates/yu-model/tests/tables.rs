use yu_model::tables::*;
use yu_test_support::evidence;
#[test]
fn script_file_projection_roundtrip() {
    let mut payload = vec![b'M'];
    payload.extend_from_slice(&7u16.to_le_bytes());
    payload.extend_from_slice(b"\"x\"");
    let mut windows = Vec::new();
    windows.extend_from_slice(&[43u8, 0]);

    windows.extend_from_slice(&1u16.to_le_bytes());

    windows.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    windows.extend_from_slice(&0u32.to_le_bytes());
    let mut inst = vec![43u8, 1, 0, 0];
    inst.extend_from_slice(&(windows.len() as u32).to_le_bytes());
    let mut data = Vec::new();
    data.extend_from_slice(b"YSTB");
    data.extend_from_slice(&495u32.to_le_bytes());
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&(inst.len() as u32).to_le_bytes());
    data.extend_from_slice(&(windows.len() as u32).to_le_bytes());
    data.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    data.extend_from_slice(&4u32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    let k = [0x11u8, 0x22, 0x33, 0x44];
    let xor = |d: &[u8]| {
        d.iter()
            .enumerate()
            .map(|(i, b)| b ^ k[i % 4])
            .collect::<Vec<u8>>()
    };
    let line_no = 9u32.to_le_bytes();
    data.extend_from_slice(&xor(&inst));
    data.extend_from_slice(&xor(&windows));
    data.extend_from_slice(&xor(&payload));
    data.extend_from_slice(&xor(line_no.as_slice()));
    let sf = ScriptFile::parse(7, &data, k).expect("the synthetic YSTB projection");
    assert_eq!(sf.version, 495);
    assert_eq!(sf.group_count(), 1);
    assert_eq!(sf.group(0).unwrap().opcode, 43);
    assert_eq!(sf.windows.len(), 1);
    let w = sf.group_windows(0)[0];
    assert_eq!((w.kind, w.slot, w.length), (43, 1, payload.len() as u32));
    assert_eq!(sf.window_payload(&w), Some(payload.as_slice()));
    assert_eq!(sf.part4(), line_no.as_slice());
    assert_eq!(sf.source_position(0), Some(9));
}

#[test]
fn ysvr_string_init_decodes_ystb_literal() {
    assert_eq!(
        decode_str_init(b"M\x10\x00\"SCENARIO_START\""),
        b"SCENARIO_START"
    );
    assert_eq!(
        decode_str_init(b"M\x13\x00\"es.ScenarioScript\""),
        b"es.ScenarioScript"
    );

    assert_eq!(decode_str_init(b"M\x02\x00\"\""), b"");
}

#[test]
fn ysvr_string_init_keeps_escapes() {
    assert_eq!(decode_str_init(b"M\x06\x00\"a\\nb\""), b"a\nb");
    assert_eq!(decode_str_init(b"M\x06\x00\"a\\\\b\""), b"a\\b");
}

#[test]
fn ysvr_string_init_non_literal_is_verbatim() {
    assert_eq!(decode_str_init(b"plain"), b"plain");
    assert_eq!(decode_str_init(b"M\x00\x00"), b"M\x00\x00");
}

#[test]
fn game_build_function_pairs_come_from_the_generator() {
    use yu_test_support::evidence::get;
    let evidence = evidence!("sdk_game_map_normalized.flat.tsv");
    let game = |sdk: &str| get(&evidence, &format!("{sdk}.game")).trim_matches('"');
    let identical = |sdk: &str| get(&evidence, &format!("{sdk}.identical")) == "true";
    for (sdk, expected) in [
        ("0x421911", "0x421ecd"),
        ("0x453650", "0x454f2c"),
        ("0x408320", "0x408670"),
        ("0x426c74", "0x426734"),
        ("0x457c44", "0x459df4"),
        ("0x429ecc", "0x429954"),
        ("0x422b61", "0x423145"),
        ("0x403254", "0x4032f8"),
        ("0x40d040", "0x40d390"),
        ("0x42041c", "0x420900"),
        ("0x426fd4", "0x426a20"),
        ("0x429f19", "0x4299a1"),
        ("0x42306c", "0x423650"),
        ("0x4374f8", "0x43700c"),
        ("0x41d890", "0x41dd74"),
        ("0x41d8c0", "0x41dda4"),
        ("0x404208", "0x4042b8"),
        ("0x440714", "0x4413f0"),
    ] {
        assert_eq!(game(sdk), expected, "{sdk}");
    }
    for (sdk, _) in [
        ("0x421911", ()),
        ("0x408320", ()),
        ("0x40d040", ()),
        ("0x404208", ()),
    ] {
        assert!(identical(sdk), "{sdk} keeps its normalized shape");
    }
    for sdk in ["0x41cf04", "0x41cccc"] {
        assert_eq!(
            get(&evidence, &format!("{sdk}.paired_by")).trim_matches('"'),
            "order",
            "{sdk}"
        );
    }
    assert_eq!(game("0x41cf04"), "0x41d3dc");
    assert_eq!(game("0x41cdc4"), "0x41d290");
    assert_eq!(game("0x41cccc"), "0x41d18c");
    assert_eq!(game("0x41cb9c"), "0x41d054");
    assert_eq!(get(&evidence, "0x41d940.game"), "null");
}

#[test]
fn game_harness_addresses_are_generator_backed() {
    use yu_test_support::evidence::get;
    let evidence = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&evidence, "summary.code_total"), "28");
    assert_eq!(get(&evidence, "summary.code"), "28");
    assert_eq!(get(&evidence, "code.eval_flt.source"), "\"startup-table\"");
    assert_eq!(get(&evidence, "summary.kernels"), "4");
    assert_eq!(get(&evidence, "summary.workers"), "7");
    for (section, total) in [
        ("compositor_code", "8"),
        ("compositor_job", "10"),
        ("compositor_img", "14"),
    ] {
        assert_eq!(get(&evidence, &format!("summary.{section}_total")), total);
        assert_eq!(
            get(&evidence, &format!("summary.{section}")),
            total,
            "{section}"
        );
    }
    assert_eq!(
        get(&evidence, "compositor_code.FLUSH_EA.entry_stub_identical"),
        "true"
    );
    assert_eq!(
        get(&evidence, "compositor_code.FLUSH_EA.entry_offset"),
        "-4"
    );
    assert_eq!(
        get(&evidence, "compositor_code.FLUSH_EA.generated"),
        "\"0x426734\""
    );
    assert_eq!(get(&evidence, "compositor_img.FLAG.sdk"), "\"0x7e\"");
    assert_eq!(get(&evidence, "compositor_img.FLAG.harness"), "\"0x86\"");
    assert_eq!(get(&evidence, "summary.derived_total"), "12");
    assert_eq!(get(&evidence, "summary.derived"), "12");
    for key in [
        "cgend_handler",
        "cginfo_handler",
        "cginfo_value_read",
        "vfs_lookup",
        "new_layer_alloc",
        "main_loop_pc_read",
        "text_step_entry",
        "root_layer_init_entry",
        "root_layer_new_call",
        "root_image_new_call",
        "text_page_zerofill_call",
        "text_page_clear_setup",
    ] {
        assert_eq!(
            get(&evidence, &format!("derived.{key}.ok")),
            "true",
            "{key}"
        );
        assert_ne!(
            get(&evidence, &format!("derived.{key}.sdk")),
            get(&evidence, &format!("derived.{key}.game"))
        );
    }
    for (key, game) in [
        ("main_loop_pc_read", "0x404416"),
        ("text_step_entry", "0x404860"),
        ("root_layer_init_entry", "0x45af58"),
        ("root_layer_new_call", "0x45af64"),
        ("root_image_new_call", "0x45af73"),
        ("text_page_zerofill_call", "0x4048ea"),
        ("text_page_clear_setup", "0x4048d8"),
        ("new_layer_alloc", "0x4032d4"),
    ] {
        assert_eq!(
            get(&evidence, &format!("derived.{key}.game")),
            format!("\"{game}\""),
            "{key}"
        );
    }
    assert_eq!(get(&evidence, "summary.handler_table_ok"), "1");
    assert_eq!(get(&evidence, "handler_table.sdk.base"), "\"0x788ba0\"");
    assert_eq!(get(&evidence, "handler_table.sdk.writer"), "\"0x454628\"");
    assert_eq!(get(&evidence, "handler_table.game.base"), "\"0x78a940\"");
    assert_eq!(get(&evidence, "handler_table.game.writer"), "\"0x456006\"");
    assert_eq!(get(&evidence, "handler_table.sdk.entries"), "95");
    assert_eq!(get(&evidence, "handler_table.game.entries"), "100");
    assert_eq!(get(&evidence, "summary.paired_total"), "32");
    assert_eq!(get(&evidence, "summary.paired"), "32");
    for name in [
        "dxdraw_presenter",
        "d3d_presenter",
        "cg_sub_dispatcher",
        "cginfo_value_read",
        "scheduler_loop",
        "taskend_unlink",
        "dirty_propagate",
        "touch",
        "release",
        "cg_handler",
        "init",
        "save_serializer",
        "image_ctor",
        "frame_entry",
        "pre_tick",
        "window_compose",
        "frame_pace",
        "fullscreen_menu",
        "window_present",
        "fps_draw_inc",
        "dirty_clear_tree",
        "compose",
        "ea_flush",
        "masked_kernel",
        "scheduler_rerun",
        "sound_volume",
        "movie_volume",
        "sound_pan",
        "path_resolver",
        "transition2_kernel",
        "transition2_lut",
        "transition2_blend",
    ] {
        assert_eq!(
            get(&evidence, &format!("paired.{name}.ok")),
            "true",
            "{name}"
        );
    }
    assert_eq!(get(&evidence, "summary.handlers_total"), "89");
    assert_eq!(get(&evidence, "summary.handlers"), "89");
    let mut same_or_extended = 0;
    let cmds: Vec<usize> = evidence
        .iter()
        .filter_map(|(path, _)| {
            path.strip_prefix("handlers.")
                .and_then(|rest| rest.strip_suffix(".sdk"))
                .and_then(|cmd| cmd.parse().ok())
        })
        .collect();
    assert_eq!(cmds.len(), 89);
    for cmd in cmds {
        let base = format!("handlers.{cmd}");
        assert_ne!(
            get(&evidence, &format!("{base}.sdk")),
            get(&evidence, &format!("{base}.game"))
        );
        let shift = usize::from(cmd >= 77);
        assert_eq!(
            get(&evidence, &format!("{base}.game_command")),
            (cmd + shift).to_string()
        );
        if matches!(
            get(&evidence, &format!("{base}.structure")).trim_matches('"'),
            "same" | "extended"
        ) {
            same_or_extended += 1;
        }
    }
    assert_eq!(
        same_or_extended, 50,
        "handlers with an identical or extended keyword structure"
    );
    assert_eq!(get(&evidence, "game_extra_commands.77.command"), "77");
    assert_eq!(get(&evidence, "game_extra_commands.99.command"), "99");
    assert_eq!(
        get(&evidence, "game_extra_commands.77.game"),
        "\"0x449594\""
    );
    assert_eq!(get(&evidence, "handlers.84.game"), "\"0x44d3b8\"");
    assert_eq!(get(&evidence, "handlers.87.game"), "\"0x44f814\"");
    assert_eq!(get(&evidence, "summary.evaluators_total"), "16");
    assert_eq!(get(&evidence, "summary.evaluators"), "16");
    assert_eq!(get(&evidence, "evaluators.0x7e064c.game"), "\"0x41de24\"");
    assert_eq!(get(&evidence, "evaluators.0x7e0648.game"), "\"0x41ddf8\"");
    assert_eq!(get(&evidence, "evaluators.0x7e0670.game"), "\"0x41dc28\"");
    assert_eq!(get(&evidence, "evaluators.0x7e067c.game"), "\"0x41dd40\"");
    assert_eq!(get(&evidence, "summary.error_reporters_total"), "5");
    assert_eq!(get(&evidence, "summary.error_reporters"), "5");
    assert_eq!(
        get(&evidence, "error_reporters.0x45cb10.game"),
        "\"0x45eef0\""
    );
    assert_eq!(
        get(&evidence, "error_reporters.0x40cb98.game"),
        "\"0x40cee8\""
    );
    assert_eq!(get(&evidence, "summary.crt"), "5");
    for name in [
        "operator_new",
        "operator_delete",
        "getptd",
        "buffer_allocator",
        "free_iat",
    ] {
        assert_eq!(get(&evidence, &format!("crt.{name}.ok")), "true", "{name}");
    }
    assert_eq!(get(&evidence, "paired.d3d_presenter.game"), "\"0x45ba18\"");
    assert_eq!(get(&evidence, "summary.keywords"), "3");
    for (name, sdk, game) in [
        ("let", "20", "21"),
        ("set", "21", "22"),
        ("set2", "22", "23"),
    ] {
        assert_eq!(get(&evidence, &format!("keywords.{name}.sdk")), sdk);
        assert_eq!(get(&evidence, &format!("keywords.{name}.game")), game);
        assert_eq!(get(&evidence, &format!("keywords.{name}.ok")), "true");
    }
    assert_eq!(get(&evidence, "summary.data_total"), "38");
    assert_eq!(get(&evidence, "summary.data"), "38");
    let unpaired: [(&str, &str); 0] = [];
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for (path, value) in &evidence {
        for kind in ["code", "data"] {
            if let Some((key, "ok")) = path
                .strip_prefix(&format!("{kind}."))
                .and_then(|r| r.rsplit_once('.'))
            {
                let key = key
                    .rsplit_once('.')
                    .filter(|(_, i)| i.chars().all(|c| c.is_ascii_digit()))
                    .map_or(key, |(k, _)| k);
                if value == "false" && !seen.contains(&(kind, key)) {
                    seen.push((kind, key));
                }
            }
        }
    }
    seen.sort();
    let mut expected: Vec<(&str, &str)> = unpaired.to_vec();
    expected.sort();
    assert_eq!(
        seen, expected,
        "the unpaired list is exactly the recorded gap"
    );
}
