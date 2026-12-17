use yu_engine::engine::Engine;
use yu_rt::value::{Value, VarRef, VarSpace};

const ESC_MODE_VAR: VarRef = VarRef::new(VarSpace::At, 0x0474);
const ESC_MODE_INDICES: [i64; 2] = [115, 17];

fn emergency_escape_mode(current: Option<i64>) -> Option<i64> {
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

#[cfg(test)]
mod tests {
    use super::emergency_escape_mode;

    #[test]
    fn tray_minimize_esc_mode_becomes_the_emergency_screen() {
        assert_eq!(emergency_escape_mode(Some(0)), Some(1));
        assert_eq!(emergency_escape_mode(Some(1)), None);
        assert_eq!(emergency_escape_mode(Some(2)), None);
        assert_eq!(emergency_escape_mode(Some(3)), None);
        assert_eq!(emergency_escape_mode(Some(4)), None);
        assert_eq!(emergency_escape_mode(None), None);
    }
}
