use yu_gfx::frame::Viewport;
use yu_gfx::layer::EngineValue;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;

use crate::support::add;
use crate::support::apply_cg_named_test;

#[test]
fn float_typed_integer_keywords_truncate_toward_zero() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;

    let evidence = evidence!("p0_arg_range_vectors.flat.tsv");
    let cg_params = ["ID", "E", "A", "X", "Y", "Z", "SX", "SY", "MODE", "FILE"];
    let table = yu_format::script::yscm::CommandTable {
        version: 474,
        commands: vec![yu_format::script::yscm::Command {
            name: "CG".into(),
            argc: cg_params.len() as u8,
            args: cg_params
                .iter()
                .map(|a| yu_format::script::yscm::Arg {
                    name: (*a).into(),
                    flag: 0,
                    kind: 0,
                })
                .collect(),
        }],
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    let cases: [(&str, &str, f64); 11] = [
        ("X=28.7", "X", 28.7),
        ("X=-28.7", "X", -28.7),
        ("X=0.999", "X", 0.999),
        ("X=-0.999", "X", -0.999),
        ("X=2500000000.0", "X", 2.5e9),
        ("X=-2500000000.0", "X", -2.5e9),
        ("Y=7.5", "Y", 7.5),
        ("A=100.6", "A", 100.6),
        ("A=256.9", "A", 256.9),
        ("A=256.0", "A", 256.0),
        ("Z=10.5", "Z", 10.5),
    ];
    let mut fast = GfxState::new(params.clone(), GfxConfig::new(Viewport::new(1024, 768)));
    let id = add(&mut fast, "A", 256, 0);
    let mut slow = GfxState::new(params.clone(), GfxConfig::new(Viewport::new(1024, 768)));
    let slow_id = add(&mut slow, "A", 256, 0);
    for (label, kw, value) in cases {
        let base = format!("cg.float_args.{label}");
        assert_eq!(int(get(&evidence, &format!("{base}.ret"))), 0, "{label}");
        assert_eq!(get(&evidence, &format!("{base}.errors")).trim(), "[]", "{label}");
        let slot = |n: &str| params.params("CG").unwrap().iter().position(|p| p.name == n).unwrap() as u8;
        fast.apply_cg_parts(
            b"A",
            None,
            &[ArgValue::new(slot(kw), Value::Float(value))],
            1,
            None,
            None,
        );
        apply_cg_named_test(
            &mut slow,
            b"A",
            None,
            &[(std::rc::Rc::from(kw), EngineValue::Float(value), false)],
        );
        for (name, state, id) in [("fast", &fast, &id), ("general", &slow, &slow_id)] {
            let layer = &state.tree.nodes[id].layer;
            let low_dword = |v: f64| (v as i64) as i32 as i64;
            assert_eq!(
                low_dword(layer.transform.x),
                int(get(&evidence, &format!("{base}.x"))),
                "{label} ({name} path) x"
            );
            assert_eq!(
                low_dword(layer.transform.y),
                int(get(&evidence, &format!("{base}.y"))),
                "{label} ({name} path) y"
            );
            assert_eq!(
                i64::from(layer.pending_alpha),
                int(get(&evidence, &format!("{base}.pendA"))),
                "{label} ({name} path) pending alpha"
            );
            assert!(
                state.diag.diagnostics().is_empty(),
                "{label} ({name}): {:?}",
                state.diag.diagnostics()
            );
        }
    }
}
