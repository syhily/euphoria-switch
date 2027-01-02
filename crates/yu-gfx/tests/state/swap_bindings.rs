use std::rc::Rc;

use yu_gfx::frame::Viewport;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

const KW_NAMES: [&str; 63] = [
    "ID",
    "ID2",
    "ID3",
    "ID4",
    "Z2",
    "SET",
    "SET2",
    "SETSTR",
    "X",
    "Y",
    "X2",
    "Y2",
    "SX",
    "SY",
    "FX",
    "FY",
    "FX2",
    "FY2",
    "FSX",
    "FSY",
    "SIZE",
    "SIZE2",
    "SIZE3",
    "SIZE4",
    "SIZE5",
    "ROTATION",
    "ROTATION2",
    "SAIDO",
    "MEIDO",
    "SEPIA",
    "MERGE",
    "MERGE2",
    "TRANSITION",
    "TRANSITION2",
    "XOR",
    "AND",
    "TRIM",
    "RESIZE",
    "AKARUSA",
    "MONO",
    "VERTICAL",
    "HORIZONTAL",
    "MOSAIC",
    "BLUR",
    "BLUR2",
    "BLUR3",
    "BLUR4",
    "DIFFUSION",
    "RASTER",
    "RASTER2",
    "RASTER3",
    "REVERSE",
    "RECTPAINT",
    "RECTPAINT2",
    "RECTPAINT3",
    "WHIRLPOOL",
    "BNO",
    "TEXT",
    "COPY",
    "COPY2",
    "SWAP",
    "SWAP2",
    "TEXCOPY",
];

fn full_table() -> ParamTable {
    ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::script::yscm::Command {
                name: "CGACT".into(),
                argc: KW_NAMES.len() as u8,
                args: KW_NAMES
                    .iter()
                    .enumerate()
                    .map(|(i, n)| yu_format::script::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(i, 0..=3 | 7)),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    )
}

fn publish_layer(state: &mut GfxState, name: &str) -> LayerId {
    let id = LayerId::new(format!(":/W0/{name}").into_bytes());
    let key: Rc<[u8]> = Rc::from(format!("{name}.png").into_bytes());
    state.create_image(
        &id,
        TextureRef::Asset(std::sync::Arc::from(&key[..])),
        Some(SizeU32 { width: 1, height: 1 }),
    );
    let node = state.tree.nodes.get_mut(&id).unwrap();
    Rc::make_mut(&mut node.layer).z = 10;
    id
}

fn act(state: &mut GfxState, args: &[(&str, Value)]) {
    let table = full_table();
    let slot = |n: &str| table.params("CGACT").unwrap().iter().position(|p| p.name == n).unwrap() as u8;
    let args: Vec<ArgValue> = args.iter().map(|(k, v)| ArgValue::new(slot(k), v.clone())).collect();
    state.on_event(&VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args,
        script: None,
        pc: None,
    });
}

#[test]
fn swap_renames_recorded_image_and_copy_bindings() {
    let mut state = GfxState::new(full_table(), GfxConfig::new(Viewport::new(64, 64)));
    let a = publish_layer(&mut state, "A");
    let b = publish_layer(&mut state, "B");
    let c = publish_layer(&mut state, "C");
    let name = |id: &LayerId| Value::Str(id.display().into_bytes());
    act(
        &mut state,
        &[("ID", name(&a)), ("ID2", name(&b)), ("MERGE", Value::Int(1))],
    );
    act(
        &mut state,
        &[("ID", name(&a)), ("ID2", name(&c)), ("COPY2", Value::Int(1))],
    );
    act(
        &mut state,
        &[("ID", name(&a)), ("ID2", name(&b)), ("SWAP", Value::Int(1))],
    );

    let assets = yu_gfx::surface::ResidentAssets::default();
    let keepalive = yu_gfx::Pixels::new(yu_gfx::surface::Texture {
        width: 1,
        height: 1,
        rgba: vec![10, 20, 30, 255],
    });
    for key in ["A.png", "B.png", "C.png"] {
        assets.publish(Rc::from(key.as_bytes()), &keepalive);
    }
    state.assets.set_resident_assets(assets);
    state.on_event(&VmEvent::FrameStart { frame: 2 });
    let merged = state
        .surfaces
        .surface_version(&a)
        .expect("the deferred merge followed the identity and answers to A");
    assert_eq!(merged.kind, yu_gfx::SurfaceCommandKind::Merge);
    assert_eq!(
        merged.sources.as_slice(),
        [
            yu_gfx::SurfaceSource::Texture(TextureRef::Asset(std::sync::Arc::from(&b"B.png"[..]))),
            yu_gfx::SurfaceSource::Texture(TextureRef::Asset(std::sync::Arc::from(&b"A.png"[..]))),
        ],
        "the merge source now answers to B"
    );
    let copied = state
        .surfaces
        .surface_version(&c)
        .expect("the deferred copy followed its source and landed on C");
    assert_eq!(copied.kind, yu_gfx::SurfaceCommandKind::Copy);
    assert_eq!(
        copied.sources.as_slice(),
        [yu_gfx::SurfaceSource::Texture(TextureRef::Asset(std::sync::Arc::from(
            &b"A.png"[..]
        )))]
    );
    assert!(state.diag.diagnostics().is_empty(), "{:?}", state.diag.diagnostics());
}
