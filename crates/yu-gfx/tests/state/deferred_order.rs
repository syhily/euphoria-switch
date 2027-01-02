use std::rc::Rc;

use yu_gfx::TextureRef;
use yu_gfx::frame::Viewport;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::op::CopyKind;
use yu_gfx::path;
use yu_gfx::state::CopyOffsetPair;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

fn layer_id(name: &str) -> LayerId {
    path::normalize(name.as_bytes(), None, false).path
}

fn full_table() -> ParamTable {
    let names = ["ID", "ID2", "MERGE", "COPY2", "SIZE", "SX", "SY", "LOAD", "FILE", "SET"];
    let table = yu_format::script::yscm::CommandTable {
        version: 474,
        commands: vec![yu_format::script::yscm::Command {
            name: "CGACT".into(),
            argc: names.len() as u8,
            args: names
                .iter()
                .map(|n| yu_format::script::yscm::Arg {
                    name: (*n).into(),
                    flag: u8::from(matches!(*n, "ID" | "ID2" | "FILE")),
                    kind: 0,
                })
                .collect(),
        }],
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    ParamTable::new(YscmTable::from_format(table).unwrap())
}

fn act(state: &mut GfxState, args: &[(&str, Value)]) {
    let table = full_table();
    let slot = |n: &str| table.params("CGACT").unwrap().iter().position(|p| p.name == n).unwrap() as u8;
    let args: Vec<ArgValue> = args.iter().map(|(k, v)| ArgValue::new(slot(k), v.clone())).collect();
    state.on_event(&yu_model::event::VmEvent::DomainCall {
        frame: 1,
        domain: yu_model::event::Domain::Graphics,
        name: "CGACT".into(),
        args,
        script: None,
        pc: None,
    });
}

fn scene() -> GfxState {
    GfxState::new(full_table(), GfxConfig::new(Viewport::new(8, 8)))
}

fn asset_layer(state: &mut GfxState, name: &str) -> LayerId {
    let id = layer_id(name);
    state.create_image(
        &id,
        TextureRef::Asset(std::sync::Arc::from(format!("{name}.png").as_bytes())),
        Some(SizeU32 { width: 1, height: 1 }),
    );
    id
}

fn publish(state: &mut GfxState, key: &[u8], rgba: [u8; 4], keep: &mut Vec<Rc<yu_gfx::surface::Texture>>) {
    let assets = state.assets.resident_assets();
    let tex = Rc::new(yu_gfx::surface::Texture {
        width: 1,
        height: 1,
        rgba: rgba.to_vec(),
    });
    assets.publish(Rc::from(key), &tex);
    keep.push(tex);
}

fn copy2(state: &mut GfxState, source: &LayerId, dest: &LayerId) {
    state.cgact_copy(
        CopyKind::Copy2,
        source,
        dest,
        CopyOffsetPair {
            x: None,
            y: None,
            x2: None,
            y2: None,
        },
    );
}

#[test]
fn empty_screen_copy_freezes_the_clear_colour() {
    let mut state = GfxState::new(full_table(), GfxConfig::new(Viewport::new(1024, 768)));
    let dest = layer_id("SHOT");
    copy2(&mut state, &layer_id(":/W0/"), &dest);
    let frozen = state.layer_surface(&dest).expect("the empty screen freezes");
    assert_eq!(
        frozen.canvas(),
        SizeU32 {
            width: 1024,
            height: 768
        }
    );
    assert_eq!(frozen.pixel(0, 0), Some([0, 0, 0, 255]));
    assert_eq!(frozen.pixel(1023, 767), Some([0, 0, 0, 255]));
}

#[test]
fn reads_of_a_layer_with_a_queued_op_wait_for_that_op() {
    let mut state = scene();
    let mut keep = Vec::new();
    let a = asset_layer(&mut state, "A");
    let b = layer_id("B");
    let c = layer_id("C");
    state.create_image(&b, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 1, height: 1 }));
    state.create_image(&c, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 1, height: 1 }));
    let name = |id: &LayerId| Value::Str(id.display().into_bytes());
    act(
        &mut state,
        &[("ID", name(&a)), ("ID2", name(&b)), ("MERGE", Value::Int(1))],
    );
    assert_eq!(state.surfaces.pending_op_count(), 1, "the merge waits for the asset");
    copy2(&mut state, &b, &c);
    assert_eq!(state.surfaces.pending_op_count(), 2, "the copy waits behind the merge");
    assert!(
        state
            .diag
            .diagnostics()
            .iter()
            .any(|d| d.detail.contains("queued behind a pending op"))
    );

    publish(&mut state, b"A.png", [200, 40, 60, 255], &mut keep);
    state.retry_pending_ops();
    assert_eq!(state.surfaces.pending_op_count(), 0);
    let merged = state.layer_surface(&b).expect("merged").to_texture().rgba;
    assert_eq!(merged, [200, 40, 60, 255]);
    assert_eq!(
        state.layer_surface(&c).expect("copied").to_texture().rgba,
        merged,
        "the copy sees the merged pixels"
    );
}

#[test]
fn load_drops_ops_queued_on_the_layer() {
    let mut state = scene();
    let mut keep = Vec::new();
    let a = asset_layer(&mut state, "A");
    let dest = layer_id("DST");
    state.create_image(&dest, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 1, height: 1 }));
    let name = |id: &LayerId| Value::Str(id.display().into_bytes());
    act(
        &mut state,
        &[("ID", name(&a)), ("ID2", name(&dest)), ("MERGE", Value::Int(1))],
    );
    assert_eq!(state.surfaces.pending_op_count(), 1);

    assert!(state.install_captured(&dest, SizeU32 { width: 1, height: 1 }, vec![10, 20, 30, 255]));
    assert_eq!(
        state.surfaces.pending_op_count(),
        0,
        "LOAD drops the op queued on the layer"
    );
    publish(&mut state, b"A.png", [200, 40, 60, 255], &mut keep);
    state.retry_pending_ops();
    assert_eq!(
        state.layer_surface(&dest).unwrap().to_texture().rgba,
        [10, 20, 30, 255],
        "the loaded pixels stay"
    );
}

#[test]
fn screen_copy_waits_for_a_child_queued_op() {
    let mut state = scene();
    let mut keep = Vec::new();
    let a = asset_layer(&mut state, "A");
    let b = layer_id("B");
    let shot = layer_id("SHOT");
    state.create_image(&b, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 1, height: 1 }));
    let name = |id: &LayerId| Value::Str(id.display().into_bytes());
    act(
        &mut state,
        &[("ID", name(&a)), ("ID2", name(&b)), ("MERGE", Value::Int(1))],
    );
    copy2(&mut state, &layer_id(":/W0/"), &shot);
    assert_eq!(
        state.surfaces.pending_op_count(),
        2,
        "the screen copy waits behind the child's merge"
    );
    assert!(state.layer_surface(&shot).is_none());

    publish(&mut state, b"A.png", [200, 40, 60, 255], &mut keep);
    state.retry_pending_ops();
    assert_eq!(state.surfaces.pending_op_count(), 0);
    let frozen = state
        .layer_surface(&shot)
        .expect("the screen froze after the merge ran");
    assert_eq!(frozen.pixel(0, 0), Some([200, 40, 60, 255]));
}
