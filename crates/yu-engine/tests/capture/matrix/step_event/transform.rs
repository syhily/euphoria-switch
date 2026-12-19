use yu_gfx::ParamTable;
use yu_vm::event::ArgValue;
use yu_vm::event::VmEvent;
use yu_vm::value::Value;

use crate::arg;
use crate::call;
use crate::matrix::Change::H;
use crate::matrix::Change::Invert;
use crate::matrix::Change::Paint;
use crate::matrix::Change::V;
use crate::matrix::NAMES;
use crate::matrix::Step;
use crate::matrix::Step::*;

pub(super) fn transform_event(
    table: &ParamTable,
    frame: u64,
    step: Step,
    args: &mut Vec<ArgValue>,
    bounds: &mut Option<[i64; 4]>,
) -> Option<VmEvent> {
    let id = |i: usize| Value::Str(NAMES[i].to_vec());
    let act = |key, value| arg(table, "CGACT", key, value);
    let _child = |i: usize| Value::Str([b"panel/a", b"panel/b"][i].to_vec());
    let _font = || Value::Str(b"font".to_vec());
    match step {
        Merge(src, dst, second, x, y) | CellDraw(src, dst, second, x, y) => {
            args.extend([
                act("ID", id(src)),
                act("ID2", id(dst)),
                act(if second { "MERGE2" } else { "MERGE" }, Value::Int(1)),
                act("X", Value::Int(x)),
                act("Y", Value::Int(y)),
            ]);
            None
        }
        Copy(a, b, attrs, rect) => {
            args.extend([
                act("ID", id(a)),
                act("ID2", id(b)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            *bounds = rect;
            None
        }
        Swap(a, b) => {
            args.extend([act("ID", id(a)), act("ID2", id(b)), act("SWAP2", Value::Int(1))]);
            None
        }
        Scale4(i, (w, h), rect) => {
            *bounds = rect;
            args.extend([
                act("ID", id(i)),
                act("SIZE4", Value::Int(4)),
                act("SX", Value::Int(w as i64)),
                act("SY", Value::Int(h as i64)),
            ]);
            None
        }
        Scale(i, (w, h), linear, rect) | ScaleTo(i, _, (w, h), linear, rect) => {
            if let ScaleTo(_, dst, ..) = step {
                args.push(act("ID2", id(dst)));
            }
            *bounds = rect;
            args.extend([
                act("ID", id(i)),
                act(if linear { "SIZE2" } else { "SIZE" }, Value::Int(1)),
                act("SX", Value::Int(w as i64)),
                act("SY", Value::Int(h as i64)),
            ]);
            None
        }
        Rotate(i, angle) => Some(call(
            frame,
            "CGACT",
            vec![
                arg(table, "CGACT", "ID", Value::Str(NAMES[i].to_vec())),
                arg(table, "CGACT", "ROTATION", Value::Int(1)),
                arg(table, "CGACT", "SET", Value::Int(angle)),
            ],
        )),
        Priority(i, kind) => {
            args.extend([
                act("ID", id(i)),
                act("RECTPAINT3", Value::Int(1)),
                act("SET", Value::Int(0)),
            ]);
            if kind == 0 {
                args.extend([
                    act("MEIDO", Value::Int(1)),
                    act("SIZE", Value::Int(1)),
                    act("SX", Value::Int(4)),
                    act("SY", Value::Int(4)),
                ]);
            } else {
                args.push(act("REVERSE", Value::Int(1)));
            }
            None
        }
        Modify(i, op) => {
            args.push(act("ID", id(i)));
            let name = match op {
                H => "HORIZONTAL",
                V => "VERTICAL",
                Invert => "REVERSE",
                Paint(mode, value, rect) => {
                    args.push(act("SET", Value::Int(i64::from(value))));
                    *bounds = rect;
                    ["RECTPAINT", "RECTPAINT2", "RECTPAINT3"][mode as usize - 1]
                }
            };
            args.push(act(name, Value::Int(1)));
            None
        }
        Render => return Some(VmEvent::FrameEnd { frame }),
        _ => None,
    }
}
