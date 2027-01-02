use yu_gfx::frame::Viewport;
use yu_gfx::frame::WindowState;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;

#[test]
fn fontinfo_and_windowinfo_match_0474_vectors() {
    use yu_model::event::ArgValue;
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;

    let evidence = evidence!("p1_word_font_math_win_vectors.flat.tsv");
    let command = |name: &str, params: &[&str]| yu_format::script::yscm::Command {
        name: name.into(),
        argc: params.len() as u8,
        args: params
            .iter()
            .map(|n| yu_format::script::yscm::Arg {
                name: (*n).into(),
                flag: 0,
                kind: 0,
            })
            .collect(),
    };
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![
                command(
                    "FONTINFO",
                    &["NO", "ANTIALIASING", "COLOR", "COLOR2", "SX", "SY", "LET"],
                ),
                command(
                    "WINDOWINFO",
                    &[
                        "NO",
                        "EXIST",
                        "E",
                        "ACTIVE",
                        "SX",
                        "SY",
                        "FULLSCREEN",
                        "FULLSCREEN2",
                        "LET",
                    ],
                ),
            ],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(1024, 768)));
    let slot = |cmd: &str, n: &str| table.params(cmd).unwrap().iter().position(|p| p.name == n).unwrap() as u8;
    state.text.style.size_x = 24;
    state.text.style.size_y = 26;
    state.text.style.color = 0xab_cdef;
    state.text.style.color2 = Some(0x12_3456);
    state.text.style.antialias = true;
    state
        .windows_state
        .windows
        .entry(0)
        .or_insert_with(|| WindowState::new(0, None))
        .fullscreen_button = 1;
    for (field, flag) in [
        ("ANTIALIASING", "ANTIALIASING"),
        ("COLOR", "COLOR"),
        ("COLOR2", "COLOR2"),
        ("SX", "SX"),
        ("SY", "SY"),
    ] {
        let base = format!("p1_3_fontinfo.{field}");
        let value = match state
            .query_info_with(
                "FONTINFO",
                &[ArgValue::new(slot("FONTINFO", flag), Value::Int(1))],
                None,
            )
            .unwrap()
        {
            Value::Int(v) => v,
            other => panic!("{field}: {other:?}"),
        };
        assert_eq!(value, int(get(&evidence, &format!("{base}.val"))), "FONTINFO {field}");
        assert_eq!(int(get(&evidence, &format!("{base}.ret"))), 0);
    }
    for (key, no, flag) in [
        ("exist_win0", 0, "EXIST"),
        ("exist_win1_missing", 1, "EXIST"),
        ("e_win0", 0, "E"),
        ("active_win0", 0, "ACTIVE"),
        ("sx_win0", 0, "SX"),
        ("sy_win0", 0, "SY"),
        ("fullscreen_win0", 0, "FULLSCREEN"),
        ("fullscreen2_win0", 0, "FULLSCREEN2"),
    ] {
        let base = format!("p1_4_windowinfo.{key}");
        let value = match state
            .query_info_with(
                "WINDOWINFO",
                &[
                    ArgValue::new(slot("WINDOWINFO", "NO"), Value::Int(no)),
                    ArgValue::new(slot("WINDOWINFO", flag), Value::Int(1)),
                ],
                None,
            )
            .unwrap()
        {
            Value::Int(v) => v,
            other => panic!("{key}: {other:?}"),
        };
        assert_eq!(
            value,
            int(get(&evidence, &format!("{base}.val"))),
            "WINDOWINFO {flag} on window {no}"
        );
    }
}

#[test]
fn fontinfo_name_maps_engine_defaults_to_host_default_but_keeps_explicit_families() {
    use yu_model::event::ArgValue;
    use yu_model::value::Value;

    let params = vec![
        yu_format::script::yscm::Arg {
            name: "NO".into(),
            flag: 0,
            kind: 0,
        },
        yu_format::script::yscm::Arg {
            name: "NAME".into(),
            flag: 0,
            kind: 0,
        },
        yu_format::script::yscm::Arg {
            name: "LET".into(),
            flag: 0,
            kind: 0,
        },
    ];
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::script::yscm::Command {
                name: "FONTINFO".into(),
                argc: 3,
                args: params,
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );

    let mut state = GfxState::new(table, GfxConfig::new(Viewport::new(1024, 768)));
    let cp = |s: &str| yu_format::codec::encode(s, b"fontinfo").unwrap();
    state
        .text
        .set_font_selection_meta(Some(cp("OPPO Sans 4.0")), Vec::new());
    assert_eq!(
        state
            .query_info_with("FONTINFO", &[ArgValue::new(1, Value::Int(1))], None)
            .unwrap(),
        Value::Str(cp("OPPO Sans 4.0")),
    );

    state.text.style.name = Some(cp("ＭＳ ゴシック"));
    assert_eq!(
        state
            .query_info_with("FONTINFO", &[ArgValue::new(1, Value::Int(1))], None)
            .unwrap(),
        Value::Str(cp("ＭＳ ゴシック")),
    );

    state.text.style.name = Some(cp("MiSans VF"));
    assert_eq!(
        state
            .query_info_with("FONTINFO", &[ArgValue::new(1, Value::Int(1))], None)
            .unwrap(),
        Value::Str(cp("MiSans VF")),
        "an explicit embedded font name must not be masked by font_default_name"
    );

    state.text.style.name = Some(cp("ＭＳ ゴシック"));
    state
        .text
        .set_font_selection_meta(Some(cp("OPPO Sans 4.0")), vec![cp("ＭＳ ゴシック")]);
    assert_eq!(
        state
            .query_info_with("FONTINFO", &[ArgValue::new(1, Value::Int(1))], None)
            .unwrap(),
        Value::Str(cp("OPPO Sans 4.0")),
        "font_engine_families still map listed engine aliases to the host default"
    );
}
