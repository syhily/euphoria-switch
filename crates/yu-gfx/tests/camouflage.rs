#![allow(clippy::unwrap_used)]

use yu_gfx::CAMOUFLAGE_ASSETS;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;
use yu_gfx::frame::Viewport;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

fn state() -> GfxState {
    let table = yu_format::script::yscm::CommandTable {
        version: 474,
        commands: Vec::new(),
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    let mut state = GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)));
    state.script.cg_names = vec![Some("ID".into()), Some("Z".into()), Some("FILE".into())];
    state
}

#[test]
fn script_camouflage_files_resolve_to_embedded_ascii_emergency_assets() {
    for (script_path, expected_key) in CAMOUFLAGE_ASSETS {
        assert!(expected_key.is_ascii(), "asset key must be ASCII: {expected_key:?}");
        let mut state = state();
        state.apply_cg_parts(
            b"CAMOUFLAGE",
            None,
            &[
                ArgValue::new(0, Value::Str(b"CAMOUFLAGE".to_vec())),
                ArgValue::new(1, Value::Int(1145)),
                ArgValue::new(2, Value::Str(script_path.to_vec())),
            ],
            1,
            Some(20),
            Some(87),
        );
        let layer = state
            .tree
            .layer(&LayerId::new(b":/W0/CAMOUFLAGE"))
            .expect("camouflage layer created");
        assert_eq!(
            layer.texture,
            TextureRef::Asset(std::sync::Arc::from(expected_key)),
            "CG FILE for {script_path:?} must load {expected_key:?}"
        );
    }
}

#[test]
fn unrelated_cg_files_keep_their_original_asset_keys() {
    let mut state = state();
    state.apply_cg_parts(
        b"BG",
        None,
        &[
            ArgValue::new(0, Value::Str(b"BG".to_vec())),
            ArgValue::new(1, Value::Int(1)),
            ArgValue::new(2, Value::Str(b"cgsys/dummy.png".to_vec())),
        ],
        1,
        None,
        None,
    );
    let layer = state.tree.layer(&LayerId::new(b":/W0/BG")).expect("bg layer created");
    assert_eq!(
        layer.texture,
        TextureRef::Asset(std::sync::Arc::from(&b"cgsys/dummy.png"[..]))
    );
}
