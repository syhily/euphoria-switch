use yu_gfx::ParamTable;
use yu_model::event::ArgValue;
use yu_model::event::VmEvent;
use yu_model::value::Value;

use crate::arg;
use crate::call;
use crate::matrix::NAMES;
use crate::matrix::Step;
use crate::matrix::Step::BitmapAtlas;
use crate::matrix::Step::BitmapDraw;
use crate::matrix::Step::BitmapEnd;
use crate::matrix::Step::BitmapTint;
use crate::matrix::Step::CellTint;
use crate::matrix::Step::ColdBitmapAtlas;
use crate::matrix::Step::ColdCellCopy;
use crate::matrix::Step::ColdFullCopy;
use crate::matrix::Step::DropNested;
use crate::matrix::Step::FreezePicture;
use crate::matrix::Step::NestedImage;
use crate::matrix::Step::Picture;
use crate::matrix::Step::PlaceGroup;
use crate::matrix::Step::ShowPicture;
use crate::matrix::Step::TintPicture;

pub(super) fn bitmap_event(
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
        BitmapAtlas(_) | ColdBitmapAtlas(_) => {
            let key = if matches!(step, ColdBitmapAtlas(_)) {
                b"cold".as_slice()
            } else {
                b"glyph"
            };
            Some(call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", font()),
                    arg(table, "CG", "Z", Value::Int(0)),
                    arg(table, "CG", "FILE", Value::Str(key.to_vec())),
                    arg(table, "CG", "E", Value::Int(0)),
                ],
            ))
        }
        ColdFullCopy(i, attrs) => {
            args.extend([
                act("ID", font()),
                act("ID2", id(i)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            None
        }
        ColdCellCopy(i, attrs, rect) => {
            args.extend([
                act("ID", font()),
                act("ID2", id(i)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            *bounds = Some(rect);
            None
        }
        BitmapTint(gain) | CellTint(_, gain) => {
            args.extend([
                act("ID", if let CellTint(i, _) = step { id(i) } else { font() }),
                act("MEIDO", Value::Int(1)),
                act("SET", Value::Int(i64::from(gain))),
            ]);
            None
        }
        BitmapDraw(i, x, y, second) => {
            args.extend([
                act("ID", font()),
                act("ID2", id(i)),
                act(if second { "MERGE2" } else { "MERGE" }, Value::Int(1)),
                act("X", Value::Int(x)),
                act("Y", Value::Int(y)),
            ]);
            None
        }
        BitmapEnd => Some(call(frame, "CGEND", vec![arg(table, "CGEND", "ID", font())])),
        NestedImage(screen, _, x, y) => {
            let name = if screen {
                b"sub/pic".as_slice()
            } else {
                b"panel/sub/pic"
            };
            let cg = |key, value| arg(table, "CG", key, value);
            Some(call(
                frame,
                "CG",
                vec![
                    cg("ID", Value::Str(name.to_vec())),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(b"glyph".to_vec())),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                ],
            ))
        }
        PlaceGroup(screen, x, y, z, show) => {
            let name = if screen { b"sub/".as_slice() } else { b"panel/sub/" };
            let cg = |key, value| arg(table, "CG", key, value);
            Some(call(
                frame,
                "CG",
                vec![
                    cg("ID", Value::Str(name.to_vec())),
                    cg("SX", Value::Int(2)),
                    cg("SY", Value::Int(2)),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                    cg("Z", Value::Int(z)),
                    cg("E", Value::Int(i64::from(show))),
                ],
            ))
        }
        DropNested => Some(call(
            frame,
            "CGEND",
            vec![arg(table, "CGEND", "ID", Value::Str(b"sub/".to_vec()))],
        )),
        Picture { screen, x, y, z, .. } => {
            let cg = |key, value| arg(table, "CG", key, value);
            Some(call(
                frame,
                "CG",
                vec![
                    cg("ID", if screen { id(1) } else { child(1) }),
                    cg("FILE", Value::Str(b"glyph".to_vec())),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                    cg("Z", Value::Int(z)),
                ],
            ))
        }
        FreezePicture(screen, rect) => {
            let name = if screen { id(1) } else { child(1) };
            args.extend([act("ID", name.clone()), act("ID2", name), act("COPY2", Value::Int(1))]);
            *bounds = rect;
            None
        }
        ShowPicture(screen, show) => {
            let name = if screen { id(1) } else { child(1) };
            Some(call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", name),
                    arg(table, "CG", "E", Value::Int(i64::from(show))),
                ],
            ))
        }
        TintPicture(screen, gain) => {
            args.extend([
                act("ID", if screen { id(1) } else { child(1) }),
                act("MEIDO", Value::Int(1)),
                act("SET", Value::Int(i64::from(gain))),
            ]);
            None
        }
        _ => None,
    }
}
