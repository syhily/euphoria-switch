use yu_engine::engine::Engine;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

const ESC_MODE_VAR: VarRef = VarRef::new(VarSpace::At, 0x0474);
const ESC_MODE_INDICES: [i64; 2] = [115, 17];

pub fn emergency_escape_mode(current: Option<i64>) -> Option<i64> {
    matches!(current, Some(0)).then_some(1)
}

pub fn enable_emergency_escape(engine: &mut Engine) -> bool {
    let current = engine
        .read_variable(ESC_MODE_VAR, &ESC_MODE_INDICES)
        .and_then(Result::ok)
        .and_then(|value| match value {
            Value::Int(v) => Some(v),
            _ => None,
        });
    let Some(mode) = emergency_escape_mode(current) else {
        return false;
    };
    matches!(
        engine.write_variable(ESC_MODE_VAR, &ESC_MODE_INDICES, &Value::Int(mode)),
        Some(Ok(()))
    )
}
