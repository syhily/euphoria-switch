use yu_gfx::ParamTable;
use yu_model::event::ArgValue;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::arg;
use crate::call;
use crate::matrix::NAMES;
use crate::matrix::Step;
use crate::matrix::Step::Child;
use crate::matrix::Step::DropGroup;
use crate::matrix::Step::GroupBitmap;
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::GroupText;
use crate::matrix::Step::GroupTransition;
use crate::matrix::Step::PageClear;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::ScreenCopyRegion;
use crate::matrix::Step::ScreenTile;
use crate::matrix::Step::Text;
use crate::matrix::Step::Tint;
use crate::matrix::Step::Transition;
use crate::matrix::Step::TransitionMask;

pub(super) fn scene_event(
    table: &ParamTable,
    frame: u64,
    step: Step,
    args: &mut Vec<ArgValue>,
    bounds: &mut Option<[i64; 4]>,
) -> Option<VmEvent> {
    let id = |i: usize| Value::Str(NAMES[i].to_vec());
    let act = |key, value| arg(table, "CGACT", key, value);
    let child = |i: usize| Value::Str([b"panel/a", b"panel/b"][i].to_vec());
    let font = || Value::Str(b"font".to_vec());
    match step {
        ScreenTile(x, y) => {
            let cg = |key, value| arg(table, "CG", key, value);
            Some(call(
                frame,
                "CG",
                vec![
                    cg("ID", id(1)),
                    cg("FILE", Value::Str(Vec::new())),
                    cg("SX", Value::Int(2)),
                    cg("SY", Value::Int(2)),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                    cg("Z", Value::Int(1)),
                ],
            ))
        }
        ScreenCopyRegion(attrs, rect) => {
            args.extend([
                act("ID", Value::Str(b":/W0/".to_vec())),
                act("ID2", id(3)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            *bounds = Some(rect);
            None
        }
        ScreenCopy(attrs) => {
            args.extend([
                act("ID", Value::Str(b":/W0/".to_vec())),
                act("ID2", id(3)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            None
        }
        Text(i, glyph, x, y) => {
            args.extend([
                act("ID", id(i)),
                act("TEXT", Value::Int(1)),
                act("SETSTR", Value::Str(vec![glyph])),
                act("X", Value::Int(x)),
                act("Y", Value::Int(y)),
            ]);
            None
        }
        PageClear(i) => Some(VmEvent::Text {
            frame,
            id: NAMES[i].to_vec(),
            bytes: Vec::new(),
        }),
        TransitionMask(_) => {
            let cg = |key, value| arg(table, "CG", key, value);
            Some(call(
                frame,
                "CG",
                vec![
                    cg("ID", id(2)),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(b"mask".to_vec())),
                    cg("E", Value::Int(0)),
                ],
            ))
        }
        Transition(screen, t, ta) => {
            let cg = |key, value| arg(table, "CG", key, value);
            Some(call(
                frame,
                "CG",
                vec![
                    cg("ID", if screen { id(1) } else { child(1) }),
                    cg("TID", id(2)),
                    cg("T", Value::Int(t)),
                    cg("TA", Value::Int(ta)),
                ],
            ))
        }
        GroupTransition(screen, t, ta) => {
            let cg = |key, value| arg(table, "CG", key, value);
            let name = if screen { b"sub/".as_slice() } else { b"panel/sub/" };
            Some(call(
                frame,
                "CG",
                vec![
                    cg("ID", Value::Str(name.to_vec())),
                    cg("TID", id(2)),
                    cg("T", Value::Int(t)),
                    cg("TA", Value::Int(ta)),
                ],
            ))
        }
        GroupText(glyph) => {
            args.extend([
                act("ID", child(1)),
                act("TEXT", Value::Int(1)),
                act("SETSTR", Value::Str(vec![glyph])),
            ]);
            None
        }
        GroupBitmap => {
            args.extend([act("ID", font()), act("ID2", child(1)), act("MERGE", Value::Int(1))]);
            None
        }
        Child(i, x, y, z, show) => {
            let cg = |key, value| arg(table, "CG", key, value);
            Some(call(
                frame,
                "CG",
                vec![
                    cg("ID", child(i)),
                    cg("FILE", Value::Str(Vec::new())),
                    cg("SX", Value::Int(2)),
                    cg("SY", Value::Int(2)),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                    cg("Z", Value::Int(z)),
                    cg("E", Value::Int(i64::from(show))),
                ],
            ))
        }
        Tint(i, color) => {
            args.extend([
                act("ID", child(i)),
                act("RECTPAINT", Value::Int(1)),
                act("SET", Value::Int(i64::from(color))),
            ]);
            None
        }
        GroupCopy(dst, attrs, rect) => {
            args.extend([
                act("ID", Value::Str(b"panel/".to_vec())),
                act("ID2", id(dst)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            *bounds = rect;
            None
        }
        DropGroup => Some(call(
            frame,
            "CGEND",
            vec![arg(table, "CGEND", "ID", Value::Str(b"panel/".to_vec()))],
        )),
        _ => None,
    }
}
