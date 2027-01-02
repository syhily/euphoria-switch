use yu_engine::engine::Engine;
use yu_gfx::LayerId;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;

const ESC_MODE_VAR: VarRef = VarRef::new(VarSpace::At, 0x0474);
const ESC_MODE_INDICES: [i64; 2] = [115, 17];
const TRIGGER_GRACE_TICKS: u32 = 30;
const RESTORE_COOLDOWN_TICKS: u32 = 2;

const CAMOUFLAGE_LAYER_ID: &[u8] = b":/W0/CAMOUFLAGE";

pub fn tray_mode_replacement(current: Option<i64>) -> Option<i64> {
    matches!(current, Some(0)).then_some(1)
}

#[derive(Debug, Default)]
pub struct EmergencyEscape {
    saved_mode: Option<i64>,
    trigger_ticks: u32,
    cooldown_ticks: u32,
}

impl EmergencyEscape {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sync(&mut self, engine: &mut Engine) {
        if self.cooldown_ticks > 0 {
            self.cooldown_ticks -= 1;
            return;
        }
        let camouflage_active = engine
            .gfx_state()
            .is_some_and(|g| g.tree.layer(&LayerId::new(CAMOUFLAGE_LAYER_ID)).is_some());
        let esc_counter_next = engine.input_counter_after_next_tick("KEY_ESC");

        if self.saved_mode.is_some() {
            if camouflage_active {
                self.trigger_ticks = 0;
                return;
            }
            self.trigger_ticks = self.trigger_ticks.saturating_add(1);
            let still_triggering = esc_counter_next == Some(1);
            if self.trigger_ticks <= TRIGGER_GRACE_TICKS || still_triggering {
                return;
            }
            self.restore_saved(engine);
            return;
        }

        if camouflage_active || esc_counter_next != Some(1) {
            return;
        }
        let current = read_mode(engine);
        if let Some(replacement) = tray_mode_replacement(current)
            && write_mode(engine, replacement)
        {
            self.saved_mode = current;
            self.trigger_ticks = 0;
        }
    }

    pub fn finish(&mut self, engine: &mut Engine) {
        self.restore_saved(engine);
    }

    fn restore_saved(&mut self, engine: &mut Engine) {
        let Some(saved) = self.saved_mode.take() else {
            return;
        };
        if write_mode(engine, saved) {
            self.trigger_ticks = 0;
            self.cooldown_ticks = RESTORE_COOLDOWN_TICKS;
        } else {
            self.saved_mode = Some(saved);
        }
    }
}

fn read_mode(engine: &Engine) -> Option<i64> {
    engine
        .read_variable(ESC_MODE_VAR, &ESC_MODE_INDICES)
        .and_then(Result::ok)
        .and_then(|value| match value {
            Value::Int(v) => Some(v),
            _ => None,
        })
}

fn write_mode(engine: &mut Engine, mode: i64) -> bool {
    matches!(
        engine.write_variable(ESC_MODE_VAR, &ESC_MODE_INDICES, &Value::Int(mode)),
        Some(Ok(()))
    )
}
