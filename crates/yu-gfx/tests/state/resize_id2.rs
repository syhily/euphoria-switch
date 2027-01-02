use std::rc::Rc;

use yu_gfx::frame::Viewport;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::TextureRef;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;
use yu_test_support::repo_str;

#[test]
fn resize_into_id2_matches_the_engine() {
    use yu_test_support::evidence::children;
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::ints;
    use yu_test_support::evidence::rows;

    let named: [(&str, u8); 9] = [
        ("ID", 0),
        ("ID2", 1),
        ("X", 8),
        ("Y", 9),
        ("X2", 10),
        ("Y2", 11),
        ("SX", 12),
        ("SY", 13),
        ("RESIZE", 37),
    ];
    let cg_named: [(&str, u8); 6] = [("ID", 0), ("E", 1), ("Z", 5), ("SX", 6), ("SY", 7), ("FILE", 29)];
    let command = |name: &str, argc: u8, named: &[(&str, u8)]| yu_format::script::yscm::Command {
        name: name.into(),
        argc,
        args: (0..argc)
            .map(|slot| yu_format::script::yscm::Arg {
                name: named
                    .iter()
                    .find(|(_, s)| *s == slot)
                    .map_or_else(|| format!("@{slot}").into(), |(n, _)| (*n).into()),
                flag: u8::from(named.iter().any(|(n, _)| *n == "FILE") && slot == 29),
                kind: 0,
            })
            .collect(),
    };
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![command("CG", 38, &cg_named), command("CGACT", 61, &named)],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let parse_args = |text: &str| -> Vec<yu_model::event::ArgValue> {
        text.trim_matches(|c| c == '[' || c == ']')
            .split("],[")
            .filter(|item| !item.is_empty())
            .map(|item| {
                let mut parts = item.splitn(2, ',');
                let slot: u8 = parts.next().unwrap().parse().unwrap();
                let raw = parts.next().unwrap();
                let value = if let Some(text) = raw.strip_prefix('"') {
                    Value::Str(text.trim_matches('"').as_bytes().to_vec())
                } else {
                    Value::Int(raw.parse().unwrap())
                };
                yu_model::event::ArgValue::new(slot, value)
            })
            .collect()
    };
    let mut cases = 0;
    for text in [
        repo_str!("/reverse/evidence/resize_id2_vectors.flat.tsv"),
        repo_str!("/reverse/evidence/resize_id2_vectors_game.flat.tsv"),
    ] {
        let evidence = rows(text);
        for case in ["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "R9"] {
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(1024, 768)));
            let (w, h) = (
                get(&evidence, &format!("{case}.source.layer.w"))
                    .parse::<u32>()
                    .unwrap(),
                get(&evidence, &format!("{case}.source.layer.h"))
                    .parse::<u32>()
                    .unwrap(),
            );
            let src = LayerId::new(b":/W0/SRC");
            let new = LayerId::new(b":/W0/NEW");
            let assets = yu_gfx::ResidentAssets::default();
            let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"tip_c01.png".as_slice());
            let pixels = yu_gfx::Pixels::new(yu_gfx::surface::Texture {
                width: w,
                height: h,
                rgba: (0..w as usize * h as usize)
                    .flat_map(|n| [(n % w as usize) as u8, (n / w as usize) as u8, 7, 200])
                    .collect(),
            });
            assets.publish(key.clone(), &pixels);
            assets.set_alpha_channel(key.clone(), true);
            state.assets.set_resident_assets(assets);
            state.create_image(
                &src,
                TextureRef::Asset(std::sync::Arc::from(&key[..])),
                Some(yu_gfx::layer::SizeU32 { width: w, height: h }),
            );
            {
                let node = state.tree.nodes.get_mut(&src).unwrap();
                let layer = Rc::make_mut(&mut node.layer);
                layer.z = 9;
            }
            for pre in children(&evidence, &format!("{case}.pre")) {
                let path = format!("{case}.pre.{pre}");
                let name = get(&evidence, &format!("{path}.command")).trim_matches('"');
                state.on_event(
                    &(VmEvent::DomainCall {
                        frame: 0,
                        domain: Domain::Graphics,
                        name: name.into(),
                        args: parse_args(get(&evidence, &format!("{path}.args"))),
                        script: None,
                        pc: None,
                    }),
                );
            }
            assert_eq!(
                state.tree.nodes.contains_key(&new),
                get(&evidence, &format!("{case}.existed_before")) == "true",
                "{case}: existed before"
            );
            state.on_event(
                &(VmEvent::DomainCall {
                    frame: 0,
                    domain: Domain::Graphics,
                    name: "CGACT".into(),
                    args: parse_args(get(&evidence, &format!("{case}.args"))),
                    script: None,
                    pc: None,
                }),
            );
            assert!(
                state
                    .diag
                    .diagnostics()
                    .iter()
                    .all(|d| matches!(d.severity, "Info" | "Verbose")),
                "{case}: {:?}",
                state.diag.diagnostics()
            );
            assert_eq!(
                state.tree.nodes.contains_key(&new),
                get(&evidence, &format!("{case}.created")) == "true",
                "{case}: created"
            );
            let target = if get(&evidence, &format!("{case}.target")).trim_matches('"') == "NEW" {
                &new
            } else {
                &src
            };
            let layer = &state.tree.nodes[target].layer;
            assert_eq!(
                layer.z,
                get(&evidence, &format!("{case}.layer.z")).parse::<i64>().unwrap(),
                "{case}: z"
            );
            assert_eq!(layer.alpha, 256, "{case}: alpha");
            assert!(layer.visible, "{case}: visible");
            assert_eq!(
                u8::from(layer.alpha_aware),
                get(&evidence, &format!("{case}.layer.flag7e")).parse::<u8>().unwrap(),
                "{case}: flag7e"
            );
            let size = state.layer_surface_size(target).expect("target size");
            assert_eq!(
                (size.width, size.height),
                (
                    get(&evidence, &format!("{case}.layer.w")).parse::<u32>().unwrap(),
                    get(&evidence, &format!("{case}.layer.h")).parse::<u32>().unwrap()
                ),
                "{case}: size"
            );
            let deltas: Vec<i64> = ints(get(&evidence, &format!("{case}.resize_kernel_calls")));
            let (dx, dy) = (deltas[0], deltas[2]);
            let surface = state.layer_surface(target).expect("frozen target");
            let (sx, sy) = ((-dx).max(0), (-dy).max(0));
            let (px, py) = (dx.max(0) + sx, dy.max(0) + sy);
            assert_eq!(
                surface.pixel(px, py),
                Some([sx as u8, sy as u8, 7, 200]),
                "{case}: retained rectangle origin"
            );
            if dx > 0 || dy > 0 {
                assert_eq!(
                    surface.pixel(dx.max(0) - 1, dy.max(0)),
                    Some([128, 128, 128, 0]),
                    "{case}: expanded border fill"
                );
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 18);
    let diff = evidence!("resize_id2_vectors_game_diff.flat.tsv");
    for (path, value) in &diff {
        if path.ends_with(".identical") {
            assert_eq!(value, "true", "{path}");
        }
    }
}
