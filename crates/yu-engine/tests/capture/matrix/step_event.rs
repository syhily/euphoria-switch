mod bitmap;
mod layer;
mod scene;
mod transform;

use yu_gfx::ParamTable;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::arg;
use crate::call;
use crate::matrix::Step;

pub(super) fn event(table: &ParamTable, frame: u64, step: Step) -> VmEvent {
    let mut args = Vec::new();
    let mut bounds = None;
    let early = bitmap::bitmap_event(table, frame, step, &mut args, &mut bounds)
        .or_else(|| scene::scene_event(table, frame, step, &mut args, &mut bounds))
        .or_else(|| layer::layer_event(table, frame, step, &mut args, &mut bounds))
        .or_else(|| transform::transform_event(table, frame, step, &mut args, &mut bounds));
    if let Some(event) = early {
        return event;
    }
    let act = |key, value| arg(table, "CGACT", key, value);
    if let Some(rect) = bounds {
        for (name, value) in ["X", "Y", "X2", "Y2"].into_iter().zip(rect) {
            args.push(act(name, Value::Int(value)));
        }
    }
    call(frame, "CGACT", args)
}
