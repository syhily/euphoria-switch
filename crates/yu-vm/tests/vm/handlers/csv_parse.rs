use yu_format::Codec;
use yu_test_support::evidence;
use yu_test_support::evidence::get;
use yu_vm::vm::handlers::char_ops::ascii_case;
use yu_vm::vm::handlers::char_ops::copy_chars;
use yu_vm::vm::handlers::char_ops::cut_chars;
use yu_vm::vm::handlers::char_ops::fullwidth_case;
use yu_vm::vm::handlers::char_ops::str_char_count_with;
use yu_vm::vm::handlers::file_io::csv::count_csv_cells;
use yu_vm::vm::handlers::file_io::csv::count_csv_cells_0466;
use yu_vm::vm::handlers::file_io::csv::csv_line_count_0466;
use yu_vm::vm::handlers::file_io::csv::parse_csv_cells;
use yu_vm::vm::handlers::file_io::csv::parse_csv_cells_lined;
use yu_vm::vm::handlers::media_info::math3d::math3d_project;
use yu_vm::vm::handlers::variables::assign::compound;

#[test]
fn let_compound_ops_match_the_0474_operator_table() {
    let evidence = evidence!("p0_flow_let_ops_vectors.flat.tsv");
    let code_of = |op: &str| match op {
        "=" => 0,
        "+=" => 1,
        "-=" => 2,
        "*=" => 3,
        "/=" => 4,
        "%=" => 5,
        "&=" => 6,
        "|=" => 7,
        "^=" => 8,
        other => panic!("operator {other}"),
    };
    let number = |text: &str, float: bool| {
        if float {
            yu_model::value::Value::Float(text.parse().expect("float literal"))
        } else {
            yu_model::value::Value::Int(text.parse().expect("int literal"))
        }
    };
    let mut checked = 0;
    for (path, value) in &evidence {
        let Some(rest) = path.strip_prefix("let_ops.") else {
            continue;
        };
        let case = match rest.strip_suffix(".value") {
            Some(case) => case,
            None if rest.starts_with("int_target_float_rhs.") => rest,
            None => continue,
        };
        let (kind, rest) = case.split_once('.').expect("kind");
        let (op, operands) = ["=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^="]
            .iter()
            .find_map(|op| {
                rest.strip_prefix(op)
                    .map(|tail| (*op, tail.strip_prefix('.').unwrap_or(tail)))
            })
            .expect("operator");
        if operands.is_empty() {
            let want = if value.contains('.') {
                yu_model::value::Value::Float(value.parse().unwrap())
            } else {
                yu_model::value::Value::Int(value.parse().unwrap())
            };
            let got = compound(
                code_of(op),
                &yu_model::value::Value::Int(10),
                &yu_model::value::Value::Float(2.7),
            )
            .unwrap();
            assert_eq!(got, want, "{path}");
            checked += 1;
            continue;
        }
        let (lhs, rhs) = operands.split_once(op).expect("lhs op rhs");
        let float = kind == "float";
        let cur = number(lhs.trim(), float);
        let rhs = number(rhs.trim(), float);
        let want = number(value, float || value.contains('.'));
        let got = compound(code_of(op), &cur, &rhs).unwrap();
        assert_eq!(got, want, "{path}");
        checked += 1;
    }
    assert_eq!(checked, 9 * 5 + 9 * 13 + 5);
}

#[test]
fn flow_let_ops_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;

    let sdk = evidence!("p0_flow_let_ops_vectors.flat.tsv");
    let game = evidence!("p0_flow_let_ops_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        if path == "let_ops.float.%=.0.1 %= 0.2.fault" {
            assert_eq!(
                get(&game, path),
                "[[0,\"0x462b29\"],[8,\"0x462b29\"]]",
                "the same two divide errors at the game CRT's remainder routine"
            );
            assert_eq!(value.as_str(), "[[0,\"0x4606c9\"],[8,\"0x4606c9\"]]");
            continue;
        }
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p0_flow_let_ops_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "1");
    assert_eq!(get(&diff, "leaves.0.path"), "\"let_ops.float.%=.0.1 %= 0.2.fault\"");
    assert_eq!(get(&diff, "identical_cases"), "3");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    for (twin, cmd) in [
        ("loopend", "44"),
        ("else", "11"),
        ("ifblend", "31"),
        ("ifend", "34"),
        ("return", "62"),
        ("let", "39"),
    ] {
        assert_eq!(
            get(&diff, &format!("twins.{twin}")),
            get(&check, &format!("handlers.{cmd}.game")),
            "{twin}"
        );
    }
    assert_eq!(
        get(&diff, "twins.taskend_unlink"),
        get(&check, "paired.taskend_unlink.game")
    );
    assert_eq!(get(&diff, "twins.int_op_table"), "\"0x7e49b0\"");
    assert_eq!(get(&diff, "twins.flt_op_table"), "\"0x7e49d4\"");
}

#[test]
fn comma_inside_quotes_is_not_a_separator() {
    let cells = parse_csv_cells(b"a,\"b,c\"\r\n", Codec::Cp932);
    assert_eq!(cells, vec![b"a".to_vec(), b"\"b,c\"".to_vec(), Vec::new()]);
}

#[test]
fn newline_terminates_even_inside_quotes() {
    let cells = parse_csv_cells(b"a,\"b\nc\"\r\n", Codec::Cp932);
    assert_eq!(
        cells,
        vec![b"a".to_vec(), b"\"b".to_vec(), Vec::new()],
        "a newline inside quotes still breaks the line; the second line without a comma is dropped"
    );
}

#[test]
fn single_quote_state_persists_across_lines() {
    let cells = parse_csv_cells(b"a,'b\r\nc,d\r\n", Codec::Cp932);
    assert_eq!(
        cells,
        vec![b"a".to_vec(), b"'b".to_vec(), Vec::new()],
        "an unclosed quote means the second line's comma does not split"
    );
}

#[test]
fn csvinfo_does_not_count_unterminated_last_cell() {
    assert_eq!(count_csv_cells(b"a,b\r\nc,d", Codec::Cp932), 3);
    assert_eq!(count_csv_cells(b"a,\"b,c\"\r\n", Codec::Cp932), 2);
}

#[test]
fn lined_cells_carry_one_based_line_numbers() {
    let cells = parse_csv_cells_lined(b"a,b\r\nc,d\r\n", Codec::Cp932);
    assert_eq!(
        cells,
        vec![
            (1, b"a".to_vec()),
            (1, b"b".to_vec()),
            (2, b"c".to_vec()),
            (2, b"d".to_vec()),
            (3, Vec::new()),
        ]
    );
}

#[test]
fn csvinfo_0466_counts_eof_cell_and_filters_line() {
    assert_eq!(count_csv_cells_0466(b"a,b\r\nc,d", Codec::Cp932, None), 4);
    assert_eq!(count_csv_cells_0466(b"a,b\r\nc,d", Codec::Cp932, Some(1)), 2);
    assert_eq!(count_csv_cells_0466(b"a,b\r\nc,d", Codec::Cp932, Some(2)), 2);
    assert_eq!(count_csv_cells_0466(b"a,b\r\nc,d", Codec::Cp932, Some(3)), 0);

    assert_eq!(count_csv_cells_0466(b"a\r\n\r\n", Codec::Cp932, None), 1);
}

#[test]
fn csvinfo_0466_line_count_counts_all_newlines() {
    assert_eq!(csv_line_count_0466(b""), 1);
    assert_eq!(csv_line_count_0466(b"a,b"), 1);
    assert_eq!(csv_line_count_0466(b"a,b\r\n"), 2);
    assert_eq!(csv_line_count_0466(b"a,b\r\nc,d"), 2);
    assert_eq!(csv_line_count_0466(b"a,\"b\nc\""), 2);
}

const MIXED: &[u8] = b"A\x82\xa0B\x82\xa2C";

#[test]
fn varact_copy_cut_count_cp932_characters_from_one() {
    assert_eq!(str_char_count_with(Codec::Cp932, MIXED), 5);
    assert_eq!(copy_chars(MIXED, 2, 3, Codec::Cp932), b"\x82\xa0B\x82\xa2");
    assert_eq!(copy_chars(MIXED, 1, 2, Codec::Cp932), b"A\x82\xa0");
    assert_eq!(cut_chars(MIXED, 2, 2, Codec::Cp932), b"A\x82\xa2C");
}

#[test]
fn varact_upper_lower_touch_ascii_half_width_only() {
    let mixed = b"aZ\x82\x81\x82\x79\x82\xa01";
    assert_eq!(ascii_case(mixed, true, Codec::Cp932), b"AZ\x82\x81\x82\x79\x82\xa01");
    assert_eq!(ascii_case(mixed, false, Codec::Cp932), b"az\x82\x81\x82\x79\x82\xa01");
    assert_eq!(ascii_case(b"\xb1\xb2", true, Codec::Cp932), b"\xb1\xb2");
}

#[test]
fn varact_full_width_case_is_a_port_contract() {
    assert_eq!(
        fullwidth_case(b"\x82\x81\x82\x82\x82\x9a", true, Codec::Cp932),
        b"\x82\x60\x82\x61\x82\x79"
    );
    assert_eq!(
        fullwidth_case(b"\x82\x60\x82\x61\x82\x79", false, Codec::Cp932),
        b"\x82\x81\x82\x82\x82\x9a"
    );
    assert_eq!(fullwidth_case(b"ab\x82\xa0", true, Codec::Cp932), b"AB\x82\xa0");
}

#[test]
fn math3d_project_matches_euphoria_hd_unicorn_vectors() {
    let evidence = evidence!("p1_math3d_and_blends_vectors.flat.tsv");
    let array = |path: &str| -> Vec<f64> { yu_test_support::evidence::floats(get(&evidence, path)) };
    let ints = |path: &str| -> Vec<i64> { yu_test_support::evidence::ints(get(&evidence, path)) };
    let mut names: Vec<&str> = Vec::new();
    for (path, _) in &evidence {
        if let Some(rest) = path.strip_prefix("euphoria_hd_math3d.")
            && let Some((name, tail)) = rest.split_once('.')
            && !tail.is_empty()
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    let mut checked = 0;
    for name in names {
        let case = format!("euphoria_hd_math3d.{name}");
        if !evidence.iter().any(|(path, _)| path == &format!("{case}.int_in")) {
            continue;
        }
        let int_in = ints(&format!("{case}.int_in"));
        let flt = array(&format!("{case}.flt_in"));
        let scale = yu_test_support::evidence::float(get(&evidence, &format!("{case}.pos_scale")));
        let expected = array(&format!("{case}.exe_out_31_34"));
        let read = |n: i64| flt.get(n as usize).copied().unwrap_or(0.0);
        let (x, y, zx, zy) = math3d_project(yu_vm::vm::handlers::media_info::math3d::Math3dProjection {
            lno: int_in[1],
            lbg: int_in[2],
            parent: int_in[4],
            wsx: int_in[5] as f64,
            wsy: int_in[6] as f64,
            tip: int_in[7],
            pos_scale: scale,
            f: &read,
        });
        assert_eq!([x, y, zx, zy].to_vec(), expected, "{case}");
        checked += 1;
    }
    assert_eq!(checked, 4);
}
