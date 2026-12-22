use yu_gfx::ParamTable;
use yu_model::event::ArgValue;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::arg;
use crate::call;
use crate::matrix::NAMES;
use crate::matrix::Step;
use crate::matrix::Step::AffinePicture;
use crate::matrix::Step::Alpha;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Create;
use crate::matrix::Step::End;
use crate::matrix::Step::GroupAlpha;
use crate::matrix::Step::Mask;
use crate::matrix::Step::Mode;
use crate::matrix::Step::Show;

pub(super) fn layer_event(
    table: &ParamTable,
    frame: u64,
    step: Step,
    _args: &mut Vec<ArgValue>,
    _bounds: &mut Option<[i64; 4]>,
) -> Option<VmEvent> {
    let id = |i: usize| Value::Str(NAMES[i].to_vec());
    match step {
        Create(i) => Some(call(
            frame,
            "CG",
            vec![
                arg(table, "CG", "ID", id(i)),
                arg(table, "CG", "Z", Value::Int(0)),
                arg(table, "CG", "FILE", id(i)),
            ],
        )),
        Canvas(i, (w, h)) => Some(call(
            frame,
            "CG",
            vec![
                arg(table, "CG", "ID", id(i)),
                arg(table, "CG", "Z", Value::Int(0)),
                arg(table, "CG", "FILE", Value::Str(Vec::new())),
                arg(table, "CG", "SX", Value::Int(w as i64)),
                arg(table, "CG", "SY", Value::Int(h as i64)),
            ],
        )),
        End(i) => Some(call(frame, "CGEND", vec![arg(table, "CGEND", "ID", id(i))])),
        Show(i, v) => Some(call(
            frame,
            "CG",
            vec![
                arg(table, "CG", "ID", id(i)),
                arg(table, "CG", "E", Value::Int(i64::from(v))),
            ],
        )),
        Mode(screen, mode) => {
            let name = if screen {
                id(1)
            } else {
                Value::Str(b"panel/sub/".to_vec())
            };
            Some(call(
                frame,
                "CG",
                vec![arg(table, "CG", "ID", name), arg(table, "CG", "MODE", Value::Int(mode))],
            ))
        }
        AffinePicture(screen, x, y) => {
            let name = if screen {
                id(1)
            } else {
                Value::Str(b"panel/sub/".to_vec())
            };
            Some(call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", name),
                    arg(table, "CG", "FBX", Value::Int(x * 10000)),
                    arg(table, "CG", "FBY", Value::Int(y * 10000)),
                ],
            ))
        }
        GroupAlpha(screen, alpha) => {
            let name = if screen { b"sub/".as_slice() } else { b"panel/sub/" };
            Some(call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", Value::Str(name.to_vec())),
                    arg(table, "CG", "A", Value::Int(alpha)),
                ],
            ))
        }
        Alpha(i, alpha) => Some(call(
            frame,
            "CG",
            vec![arg(table, "CG", "ID", id(i)), arg(table, "CG", "A", Value::Int(alpha))],
        )),
        Mask(src, dst) => Some(call(
            frame,
            "CG",
            vec![arg(table, "CG", "ID", id(dst)), arg(table, "CG", "MID", id(src))],
        )),
        _ => None,
    }
}
