use yu_gfx::frame::Viewport;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;

#[test]
fn window_and_windowinfo_match_0474_unicorn_vectors() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;

    let evidence = evidence!("p0_window_vectors.flat.tsv");
    let text = |path: &str| get(&evidence, path).trim_matches('"').to_string();
    let hex_bytes = |path: &str| -> Vec<u8> {
        let hex = text(path);
        assert!(hex.len() % 2 == 0, "{path}");
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex byte"))
            .collect()
    };
    let win_params = [
        "NO",
        "CAPTION",
        "A",
        "E",
        "X",
        "Y",
        "Z",
        "SX",
        "SY",
        "WSX",
        "WSY",
        "ACTIVE",
        "FULLSCREENBUTTON",
        "FULLSCREEN",
        "MINIMIZE",
        "MAXIMIZE",
        "MAXMODE",
        "MINMODE",
        "CLOSEMODE",
        "FLASH",
        "FLASHTIME",
        "CGID",
    ];
    let info_params = [
        "NO",
        "LET",
        "EXIST",
        "A",
        "E",
        "ACTIVE",
        "CAPTION",
        "X",
        "Y",
        "Z",
        "SX",
        "SY",
        "WSX",
        "WSY",
        "DISPLAYNO",
        "FULLSCREEN",
        "FULLSCREEN2",
        "MINIMIZE",
        "MAXMODE",
        "MINMODE",
        "CLOSEMODE",
    ];
    let mk = |name: &str, args: &[&str]| yu_format::script::yscm::Command {
        name: name.into(),
        argc: args.len() as u8,
        args: args
            .iter()
            .map(|a| yu_format::script::yscm::Arg {
                name: (*a).into(),
                flag: 0,
                kind: 0,
            })
            .collect(),
    };
    let table = yu_format::script::yscm::CommandTable {
        version: 474,
        commands: vec![mk("WINDOW", &win_params), mk("WINDOWINFO", &info_params)],
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    let init_caption = hex_bytes("window_caption_ae_flash.init_caption_hex");
    let mut cfg = GfxConfig::new(Viewport::new(1024, 768));
    cfg.window_title = init_caption.clone();
    let mut state = GfxState::new(params, cfg);

    let wslot = |name: &str| win_params.iter().position(|p| *p == name).unwrap() as u8;
    let islot = |name: &str| info_params.iter().position(|p| *p == name).unwrap() as u8;
    let q = |st: &mut GfxState, no: i64, field: &str| {
        st.query_info_with(
            "WINDOWINFO",
            &[
                ArgValue::new(islot("NO"), Value::Int(no)),
                ArgValue::new(islot(field), Value::Int(1)),
            ],
            None,
        )
        .unwrap()
    };

    assert_eq!(q(&mut state, 0, "CAPTION"), Value::Str(init_caption));
    assert_eq!(q(&mut state, 0, "A"), Value::Int(256));
    assert_eq!(q(&mut state, 0, "E"), Value::Int(1));

    let updated_caption = hex_bytes("window_caption_ae_flash.updated_caption_hex");
    let (a0, e0) = (
        int(get(&evidence, "window_caption_ae_flash.a0_keeps_e1.A")),
        int(get(&evidence, "window_caption_ae_flash.a0_keeps_e1.E")),
    );
    state.apply_window(&[
        ArgValue::new(wslot("CAPTION"), Value::Str(updated_caption.clone())),
        ArgValue::new(wslot("NO"), Value::Int(0)),
        ArgValue::new(wslot("A"), Value::Int(a0)),
        ArgValue::new(wslot("FLASH"), Value::Int(5)),
        ArgValue::new(wslot("FLASHTIME"), Value::Int(250)),
    ]);
    assert!(state.diag.diagnostics().is_empty(), "{:?}", state.diag.diagnostics());
    assert_eq!(q(&mut state, 0, "CAPTION"), Value::Str(updated_caption));
    assert_eq!(q(&mut state, 0, "A"), Value::Int(a0));
    assert_eq!(q(&mut state, 0, "E"), Value::Int(e0));

    let fallback = text("window_caption_ae_flash.empty_caption_fallback");
    state.apply_window(&[
        ArgValue::new(wslot("NO"), Value::Int(0)),
        ArgValue::new(wslot("CAPTION"), Value::Str(Vec::new())),
    ]);
    assert_eq!(q(&mut state, 0, "CAPTION"), Value::Str(fallback.into_bytes()));

    let after_sx = ints(get(&evidence, "window_sizing_and_constraints.after_sx_1280"));
    state.apply_window(&[
        ArgValue::new(wslot("NO"), Value::Int(0)),
        ArgValue::new(wslot("SX"), Value::Int(after_sx[0])),
    ]);
    assert_eq!(q(&mut state, 0, "SX"), Value::Int(after_sx[0]));
    assert_eq!(q(&mut state, 0, "SY"), Value::Int(after_sx[1]));

    let after_sy = ints(get(&evidence, "window_sizing_and_constraints.after_sy_720"));
    state.apply_window(&[
        ArgValue::new(wslot("NO"), Value::Int(0)),
        ArgValue::new(wslot("SY"), Value::Int(after_sy[1])),
    ]);
    assert_eq!(q(&mut state, 0, "SX"), Value::Int(after_sy[0]));
    assert_eq!(q(&mut state, 0, "SY"), Value::Int(after_sy[1]));

    let wsx = ints(get(&evidence, "window_sizing_and_constraints.wsx_640_client_rect"));
    state.apply_window(&[
        ArgValue::new(wslot("NO"), Value::Int(0)),
        ArgValue::new(wslot("WSX"), Value::Int(wsx[0])),
    ]);
    assert_eq!(q(&mut state, 0, "WSX"), Value::Int(wsx[0]));
    assert_eq!(q(&mut state, 0, "WSY"), Value::Int(wsx[1]));

    let wsy = ints(get(&evidence, "window_sizing_and_constraints.wsy_540_client_rect"));
    state.apply_window(&[
        ArgValue::new(wslot("NO"), Value::Int(0)),
        ArgValue::new(wslot("WSY"), Value::Int(wsy[1])),
    ]);
    assert_eq!(q(&mut state, 0, "WSX"), Value::Int(wsy[0]));
    assert_eq!(q(&mut state, 0, "WSY"), Value::Int(wsy[1]));

    let missing = "secondary_window_and_missing_queries.missing_win3";
    assert_eq!(
        q(&mut state, 3, "EXIST"),
        Value::Int(int(get(&evidence, &format!("{missing}.EXIST"))))
    );
    assert_eq!(
        q(&mut state, 3, "SX"),
        Value::Int(int(get(&evidence, &format!("{missing}.SX_int"))))
    );
    assert_eq!(
        q(&mut state, 3, "CAPTION"),
        Value::Str(text(&format!("{missing}.CAPTION_str")).into_bytes())
    );

    let defaults = "secondary_window_and_missing_queries.new_win1_defaults";
    let field = |name: &str| int(get(&evidence, &format!("{defaults}.{name}")));
    let sub_caption = text(&format!("{defaults}.CAPTION"));
    state.apply_window(&[
        ArgValue::new(wslot("CAPTION"), Value::Str(sub_caption.clone().into_bytes())),
        ArgValue::new(wslot("NO"), Value::Int(1)),
    ]);
    assert_eq!(q(&mut state, 1, "EXIST"), Value::Int(field("EXIST")));
    assert_eq!(q(&mut state, 1, "SX"), Value::Int(field("SX")));
    assert_eq!(q(&mut state, 1, "SY"), Value::Int(field("SY")));
    assert_eq!(q(&mut state, 1, "A"), Value::Int(field("A")));
    assert_eq!(q(&mut state, 1, "E"), Value::Int(field("E")));
    assert_eq!(q(&mut state, 1, "CAPTION"), Value::Str(sub_caption.into_bytes()));
    assert_eq!(q(&mut state, 1, "CLOSEMODE"), Value::Int(field("CLOSEMODE")));
    assert_eq!(q(&mut state, 1, "MAXMODE"), Value::Int(field("MAXMODE")));
    assert_eq!(q(&mut state, 1, "MINMODE"), Value::Int(field("MINMODE")));
    assert!(state.diag.diagnostics().is_empty(), "{:?}", state.diag.diagnostics());
}

#[test]
fn window_and_windowinfo_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;

    let sdk = evidence!("p0_window_vectors.flat.tsv");
    let game = evidence!("p0_window_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p0_window_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "5");
    assert_eq!(get(&sdk, "window_chrome_modes.minimize.show_calls.0.cmd"), "6");
    assert_eq!(get(&sdk, "window_chrome_modes.minimize.show_calls.1.cmd"), "0");
    assert_eq!(get(&sdk, "window_chrome_modes.maximize.show_calls"), "[]");
    assert_eq!(get(&sdk, "window_chrome_modes.modes.maxmode"), "3");
    assert_eq!(get(&sdk, "window_chrome_modes.modes.minmode"), "2");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&diff, "twins.window"), get(&check, "handlers.87.game"));
    assert_eq!(get(&diff, "twins.windowinfo"), get(&check, "handlers.89.game"));
}
