use std::rc::Rc;

use yu_gfx::frame::Viewport;
use yu_gfx::layer::LayerKind;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::state::frame::TextureSampler;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;

use crate::support::add;

#[test]
fn cginfo_color_reads_packed_pixels_and_rejects_outside() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;

    struct R6Sampler;
    impl TextureSampler for R6Sampler {
        fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
            Some(SizeU32 { width: 2, height: 2 })
        }
        fn sample(&mut self, _: &TextureRef, x: i64, y: i64) -> Option<[u8; 4]> {
            Some(match (x, y) {
                (0, 0) => [0x33, 0x22, 0x11, 0x00],
                (1, 0) => [0x66, 0x55, 0x44, 0x80],
                (0, 1) => [0x80, 0x80, 0x80, 0x00],
                (1, 1) => [0xcc, 0xbb, 0xaa, 0x00],
                _ => [0, 0, 0, 0],
            })
        }
    }
    let evidence = evidence!("render_residual_vectors.flat.tsv");
    let params = ["ID", "COLOR", "SET", "SET2"];
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::script::yscm::Command {
                name: "CGINFO".into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::script::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(*n == "ID"),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let mut state = GfxState::new(table, GfxConfig::new(Viewport::new(16, 16)));
    let id = add(&mut state, "L", 256, 0);
    let l = Rc::make_mut(&mut state.tree.nodes.get_mut(&id).expect("layer").layer);
    l.kind = LayerKind::Image {
        size: Some(SizeU32 { width: 2, height: 2 }),
    };
    l.transform.x = 0.0;
    l.transform.y = 0.0;
    let params = state.script.params.clone();
    let slot = |n: &str| {
        params
            .params("CGINFO")
            .unwrap()
            .iter()
            .position(|p| p.name == n)
            .unwrap() as u8
    };
    let q = |state: &mut GfxState, x: i64, y: i64| {
        state
            .query_info_with(
                "CGINFO",
                &[
                    yu_model::event::ArgValue {
                        slot: slot("ID"),
                        value: Value::Str(b"L".to_vec()),
                        offset: false,
                        compound: 0,
                        reference: None,
                    },
                    yu_model::event::ArgValue {
                        slot: slot("COLOR"),
                        value: Value::Int(1),
                        offset: false,
                        compound: 0,
                        reference: None,
                    },
                    yu_model::event::ArgValue {
                        slot: slot("SET"),
                        value: Value::Int(x),
                        offset: false,
                        compound: 0,
                        reference: None,
                    },
                    yu_model::event::ArgValue {
                        slot: slot("SET2"),
                        value: Value::Int(y),
                        offset: false,
                        compound: 0,
                        reference: None,
                    },
                ],
                Some(&mut R6Sampler),
            )
            .unwrap()
    };
    let base = "r6_cginfo_color";
    let query = |name: &str| -> (i64, i64) {
        let (x, y) = get(&evidence, &format!("{base}.{name}.query"))
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split_once(',')
            .expect("pair");
        (x.trim().parse().unwrap(), y.trim().parse().unwrap())
    };
    let _ = int(get(&evidence, &format!("{base}.in_0_0.value")));
    for name in [
        "in_0_0",
        "in_1_0",
        "in_0_1_transparent_grey",
        "in_1_1",
        "oob_neg_x",
        "oob_neg_y",
        "oob_x_eq_w",
        "oob_y_eq_h",
    ] {
        let (x, y) = query(name);
        let expected = int(get(&evidence, &format!("{base}.{name}.value")));
        match q(&mut state, x, y) {
            Value::Int(v) => assert_eq!(v, expected, "{name} at ({x},{y})"),
            other => panic!("{name}: {other:?}"),
        }
    }
    assert_eq!(int(get(&evidence, &format!("{base}.world_offset_10_20.value"))), -1);
    assert_eq!(
        get(&evidence, "r6_save_thumbnail.tiny_2x2.pixels_byte_identical"),
        "true"
    );
    assert_eq!(
        get(&evidence, "r6_save_thumbnail.euphoria_112x84.pixels_byte_identical"),
        "true"
    );
}
