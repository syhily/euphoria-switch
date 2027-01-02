use yu_gfx::error;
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
    GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
}

#[test]
fn absent_cgend_diagnostic_dedupes_across_different_layer_names() {
    let mut state = state();
    state.script.cgend_names = vec![Some(std::rc::Rc::from("ID"))];
    for id in [b"MISSING_A".as_slice(), b"MISSING_B".as_slice()] {
        state.apply_cgend(&[ArgValue::new(0, Value::Str(id.to_vec()))]);
    }
    let frame = state.frame();
    let diagnostics: Vec<_> = frame
        .diagnostics
        .iter()
        .filter(|diag| diag.code == error::code::LAYER_ALREADY_ABSENT)
        .collect();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(
        diagnostics[0].detail,
        "deleting layer that never existed (idempotent no-op)"
    );
}
