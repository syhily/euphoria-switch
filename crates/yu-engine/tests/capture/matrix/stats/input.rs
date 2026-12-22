use crate::matrix::Step;
use crate::matrix::Step::BitmapDraw;
use crate::matrix::Step::CellDraw;
use crate::matrix::Step::CellTint;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Mask;
use crate::matrix::Step::Merge;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Priority;
use crate::matrix::Step::Rotate;
use crate::matrix::Step::Scale;
use crate::matrix::Step::Scale4;
use crate::matrix::Step::ScaleTo;
use crate::matrix::Step::Text;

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
