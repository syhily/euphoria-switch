use yu_gfx::error;
use yu_gfx::frame::Viewport;
use yu_gfx::layer::CopyId;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::op::ImageAction;
use yu_gfx::state::*;
use yu_gfx::table::ParamTable;
use yu_gfx::text::TextDraw;
use yu_gfx::text::TextStyle;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

use crate::support::snapshot_image_op;

pub(super) fn state() -> GfxState {
    let table = yu_format::script::yscm::CommandTable {
        version: 474,
        commands: Vec::new(),
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
}

#[test]
fn size4_value_selects_box_filter_or_supersampler() {
    use yu_model::event::VmEvent;

    let params = ["ID", "ID2", "SIZE4", "SX", "SY"];
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::script::yscm::Command {
                name: "CGACT".into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::script::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "ID2")),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let slot = |n: &str| table.params("CGACT").unwrap().iter().position(|p| p.name == n).unwrap() as u8;
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let assets = yu_gfx::ResidentAssets::default();
    let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"a.png".as_slice());
    let pixels = std::rc::Rc::new(yu_gfx::surface::Texture {
        width: 5,
        height: 4,
        rgba: (0..20u8).flat_map(|i| [i, 10 + i, 20 + i, 30 + i]).collect(),
    });
    assets.publish(key.clone(), &pixels);
    let a = LayerId::new(b":/W0/A");
    let b = LayerId::new(b":/W0/B");
    let size = SizeU32 { width: 5, height: 4 };
    state.create_image(&a, TextureRef::Asset(std::sync::Arc::from(&key[..])), Some(size));
    state.create_image(&b, TextureRef::SolidBlack1x1, Some(size));
    state.set_resident_assets(assets);
    let act = |state: &mut GfxState, value: i64| {
        let args = vec![
            ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
            ArgValue::new(slot("ID2"), Value::Str(b"B".to_vec())),
            ArgValue::new(slot("SIZE4"), Value::Int(value)),
            ArgValue::new(slot("SX"), Value::Int(3)),
            ArgValue::new(slot("SY"), Value::Int(3)),
        ];
        let before = state.diagnostics().len();
        state.on_event(
            &(VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args,
                script: None,
                pc: None,
            }),
        );
        state.diagnostics()[before..]
            .iter()
            .map(|d| (d.code.clone(), d.severity))
            .collect::<Vec<_>>()
    };
    let source = state.layer_surface(&a).unwrap();
    let shown = |state: &GfxState| match &state.nodes[&b].layer.texture {
        TextureRef::Snapshot(id) => state.frozen_surface(*id).unwrap().to_texture().rgba,
        other => panic!("B shows {other:?}"),
    };
    assert!(act(&mut state, 4).is_empty());
    assert_eq!(
        shown(&state),
        source
            .clone()
            .size4(SizeU32 { width: 3, height: 3 }, None, state.config.scale_profile)
            .unwrap()
            .to_texture()
            .rgba
    );
    let second = act(&mut state, 1);
    assert!(second.is_empty(), "{second:?} all={:?}", state.diagnostics());
    assert_eq!(
        shown(&state),
        source
            .size4_supersample(SizeU32 { width: 3, height: 3 }, None)
            .unwrap()
            .to_texture()
            .rgba
    );
    let supersampled = shown(&state);
    let diags = act(&mut state, 2);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].1, "Unimplemented");
    assert_eq!(shown(&state), supersampled);
}

#[test]
fn diagnostic_cache_and_extra_image_diagnostics_remain_sorted() {
    let mut state = state();
    state.push_diag("ZTEST", error::verbose("zz.test", "last"));
    state.push_diag("ATEST", error::verbose("aa.test", "first"));
    let id = LayerId::new(b"TEXT");
    state
        .text_draws
        .entry(id.clone())
        .or_default()
        .draws
        .push_back(TextDraw {
            target: id,
            bytes: vec![b'A'],
            codec: yu_format::Codec::Cp932,
            x: 0,
            y: 0,
            style: TextStyle::default(),
            set: 0,
            bno: None,
            image: Some(yu_gfx::text::TextImage {
                asset: b"glyph.png".to_vec(),
                cell: None,
                width: 1,
                height: 1,
                tint: None,
            }),
        });

    for _ in 0..2 {
        let frame = state.frame();
        assert!(
            frame
                .diagnostics
                .windows(2)
                .all(|pair| (&pair[0].code, &pair[0].command, &pair[0].detail)
                    <= (&pair[1].code, &pair[1].command, &pair[1].detail))
        );
        assert_eq!(
            frame
                .diagnostics
                .iter()
                .filter(|diag| diag.code == "gfx.text.image_draws")
                .count(),
            1
        );
    }
}

#[test]
fn reusing_a_source_only_layer_prunes_mutable_image_reads() {
    let mut state = state();
    let path = LayerId::new(b"tmp");
    let mut op = snapshot_image_op(571, &path, CopyId(551));
    op.target = Some(LayerId::new(b"dest"));
    op.source_texture = None;
    state.push_image_log(op);
    state.frame_start_seq = 1000;
    state.create_image(&path, TextureRef::SolidBlack1x1, None);
    assert!(state.image_log.is_empty());
    assert!(state.image_source_counts.is_empty());
}

#[test]
fn create_image_rebuilds_snapshot_readers_after_pruning_old_layers() {
    let mut state = state();
    let path = LayerId::new(b"tmp");
    state.push_image_log(snapshot_image_op(571, &path, CopyId(551)));
    state.push_image_log(snapshot_image_op(574, &path, CopyId(553)));
    state.frame_start_seq = 1_000;

    state.create_image(&path, TextureRef::SolidBlack1x1, None);

    assert_eq!(state.snapshot_readers(), state.scan_snapshot_readers());
    assert!(!state.snapshot_reads.contains_key(&CopyId(551)));
    assert!(!state.snapshot_reads.contains_key(&CopyId(553)));
}

#[test]
fn deferred_image_op_retries_after_target_creation() {
    let mut state = state();
    let source = LayerId::new(b"src");
    let target = LayerId::new(b"dst");
    state.create_image(&source, TextureRef::SolidBlack1x1, None);
    let mut op = snapshot_image_op(10, &source, CopyId(1));
    op.target = Some(target.clone());
    op.source_texture = None;
    op.action = ImageAction::Merge;
    state.push_image_log(op);
    state.on_event(&VmEvent::FrameStart { frame: 1 });
    assert_eq!(state.image_log.len(), 1);
    assert_eq!(state.image_log[0].seq, 10);
    state.create_image(&target, TextureRef::SolidBlack1x1, None);
    state.on_event(&VmEvent::FrameStart { frame: 2 });
    assert!(state.image_log.iter().all(|entry| entry.seq != 10));
}

#[test]
fn trace_snapshot_escapes_bytes_as_json() {
    let mut state = state();
    let id = LayerId::new(b":/W0/a\"b\\c\x94\x5c\x01");
    let mask = LayerId::new(b"m\x81\x40");
    state.create_image(
        &id,
        TextureRef::Asset(std::sync::Arc::from(&b"cg/\x93\x5c\x01.png"[..])),
        None,
    );
    let node = state.nodes.get_mut(&id).unwrap();
    std::rc::Rc::make_mut(&mut node.layer).mask = Some(mask);
    let line = state.trace_snapshot();
    assert!(
        line.contains(":/W0/a\\\"b\\\\c\\u0094\\\\\\u0001\",\"image\","),
        "{line}"
    );
    assert!(line.contains(",\"asset:cg/\\u0093\\\\\\u0001.png\","), "{line}");
    assert!(line.ends_with("\"m\\u0081@\"]]}"), "{line}");
}
