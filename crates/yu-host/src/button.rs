use yu_engine::engine::Engine;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

const SLOT_NAME_VAR: u16 = 0x04b8;
const SLOT_ENABLED_VAR: u16 = 0x04bd;
const SLOT_ACTIVE_VAR: u16 = 0x04be;
const SLOT_FLAG_BF: u16 = 0x04bf;
const SLOT_TRIGGER_VAR: u16 = 0x0512;
const SLOT_CALLBACK_VAR: u16 = 0x050b;
const MAX_BUTTON_SLOTS: i64 = 1024;

pub fn trigger_game_button(engine: &mut Engine, name: &[u8]) -> bool {
    if engine.lifecycle().is_terminal() {
        return false;
    }
    for slot in 0..MAX_BUTTON_SLOTS {
        if slot_name(engine, slot).as_deref() != Some(name) {
            continue;
        }
        if !button_selectable(engine, slot) {
            return false;
        }
        let written_trigger =
            engine.write_variable(VarRef::new(VarSpace::At, SLOT_TRIGGER_VAR), &[slot], &Value::Int(1));
        let written_callback =
            engine.write_variable(VarRef::new(VarSpace::At, SLOT_CALLBACK_VAR), &[slot], &Value::Int(1));
        return matches!(written_trigger, Some(Ok(()))) && matches!(written_callback, Some(Ok(())));
    }
    false
}

fn slot_name(engine: &Engine, slot: i64) -> Option<Vec<u8>> {
    let value = engine
        .read_variable(VarRef::new(VarSpace::Dollar, SLOT_NAME_VAR), &[slot])?
        .ok()?;
    match value {
        Value::Str(bytes) => Some(bytes),
        _ => None,
    }
}

fn button_selectable(engine: &Engine, slot: i64) -> bool {
    at_int(engine, SLOT_ENABLED_VAR, slot) == 1
        && at_int(engine, SLOT_ACTIVE_VAR, slot) == 1
        && at_int(engine, SLOT_FLAG_BF, slot) == 0
}

fn at_int(engine: &Engine, var: u16, index: i64) -> i64 {
    engine
        .read_variable(VarRef::new(VarSpace::At, var), &[index])
        .and_then(Result::ok)
        .and_then(|value| value.as_int())
        .unwrap_or(0)
}
