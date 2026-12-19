use crate::matrix::Step;
use crate::matrix::Step::*;

pub(super) fn input_source(step: Step, sources: &[Option<&'static str>; 4]) -> Option<&'static str> {
    match step {
        Text(src, ..)
        | BitmapDraw(src, ..)
        | CellDraw(src, ..)
        | CellTint(src, _)
        | Copy(src, ..)
        | Modify(src, _)
        | Priority(src, ..)
        | Rotate(src, ..)
        | Scale(src, ..)
        | Scale4(src, ..)
        | ScaleTo(src, ..)
        | Merge(src, ..)
        | Mask(src, _) => sources[src],
        _ => None,
    }
}
