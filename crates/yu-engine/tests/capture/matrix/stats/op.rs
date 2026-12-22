use crate::matrix::Change::H;
use crate::matrix::Change::Invert;
use crate::matrix::Change::Paint;
use crate::matrix::Change::V;
use crate::matrix::Step;
use crate::matrix::Step::AffinePicture;
use crate::matrix::Step::Alpha;
use crate::matrix::Step::BitmapAtlas;
use crate::matrix::Step::BitmapDraw;
use crate::matrix::Step::BitmapEnd;
use crate::matrix::Step::BitmapTint;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::CellDraw;
use crate::matrix::Step::CellTint;
use crate::matrix::Step::Child;
use crate::matrix::Step::ColdBitmapAtlas;
use crate::matrix::Step::ColdCellCopy;
use crate::matrix::Step::ColdFullCopy;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::DropGroup;
use crate::matrix::Step::DropNested;
use crate::matrix::Step::End;
use crate::matrix::Step::FreezePicture;
use crate::matrix::Step::GroupAlpha;
use crate::matrix::Step::GroupBitmap;
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::GroupText;
use crate::matrix::Step::GroupTransition;
use crate::matrix::Step::Mask;
use crate::matrix::Step::Merge;
use crate::matrix::Step::Mode;
use crate::matrix::Step::Modify;
use crate::matrix::Step::NestedImage;
use crate::matrix::Step::PageClear;
use crate::matrix::Step::Picture;
use crate::matrix::Step::PlaceGroup;
use crate::matrix::Step::Priority;
use crate::matrix::Step::Render;
use crate::matrix::Step::Rotate;
use crate::matrix::Step::Scale;
use crate::matrix::Step::Scale4;
use crate::matrix::Step::ScaleTo;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::ScreenCopyRegion;
use crate::matrix::Step::ScreenTile;
use crate::matrix::Step::Show;
use crate::matrix::Step::ShowPicture;
use crate::matrix::Step::Swap;
use crate::matrix::Step::Text;
use crate::matrix::Step::Tint;
use crate::matrix::Step::TintPicture;
use crate::matrix::Step::Transition;
use crate::matrix::Step::TransitionMask;
use crate::matrix::campaign::OpName;

pub(super) fn classify_op(
    step: Step,
    alpha: &[i64; 4],
    live: &mut [bool; 4],
    visible: &mut [bool; 4],
    rendered: &mut bool,
    frames: &mut u64,
) -> OpName {
    match step {
        Picture { screen, .. } => {
            if screen {
                live[1] = true;
                visible[1] = true;
                "SCREEN_PICTURE"
            } else {
                "GROUP_PICTURE"
            }
        }
        NestedImage(..) => "NESTED_IMAGE",
        PlaceGroup(..) => "PLACE_GROUP",
        AffinePicture(..) => "AFFINE",
        GroupAlpha(..) => "GROUP_ALPHA",
        Mode(..) => "MODE",
        DropNested => "NESTED_END",
        FreezePicture(_, None) => "FREEZE_PICTURE",
        FreezePicture(_, Some(_)) => "CROP_PICTURE",
        ShowPicture(screen, show) => {
            if screen {
                visible[1] = show;
            }
            "SHOW_PICTURE"
        }
        TintPicture(..) => "TINT_PICTURE",
        ScreenTile(..) => {
            live[1] = true;
            visible[1] = true;
            "SCREEN_TILE"
        }
        ScreenCopyRegion(attrs, _) => {
            live[3] = true;
            visible[3] = true;
            if attrs { "SCREEN_COPY" } else { "SCREEN_COPY2" }
        }
        ScreenCopy(attrs) => {
            live[3] = true;
            visible[3] = true;
            if attrs { "SCREEN_COPY" } else { "SCREEN_COPY2" }
        }
        Child(..) => "GROUP_CHILD",
        Tint(..) => "GROUP_PAINT",
        DropGroup => "GROUP_END",
        GroupCopy(i, attrs, _) => {
            if attrs || !live[i] {
                visible[i] = true;
            }
            live[i] = true;
            if attrs { "GROUP_COPY" } else { "GROUP_COPY2" }
        }
        ColdBitmapAtlas(_) => "COLD_BITMAP_ATLAS",
        ColdFullCopy(i, attrs) => {
            live[i] = true;
            if attrs { "COLD_COPY" } else { "COLD_COPY2" }
        }
        ColdCellCopy(i, attrs, _) => {
            visible[i] = !attrs && (!live[i] || visible[i]);
            live[i] = true;
            if attrs { "COLD_CELL_COPY" } else { "COLD_CELL_COPY2" }
        }
        BitmapAtlas(_) => "BITMAP_ATLAS",
        BitmapTint(_) | CellTint(..) => "MEIDO",
        CellDraw(src, dst, second, ..) if alpha[src] < 256 || alpha[dst] < 256 => {
            if second {
                "ALPHA_CELL_MERGE2"
            } else {
                "ALPHA_CELL_MERGE"
            }
        }
        CellDraw(_, _, second, ..) => {
            if second {
                "CELL_MERGE2"
            } else {
                "CELL_MERGE"
            }
        }
        BitmapDraw(..) => "BITMAP",
        BitmapEnd => "BITMAP_END",
        Text(..) => "TEXT",
        PageClear(..) => "PAGE_CLEAR",
        GroupText(..) => "GROUP_TEXT",
        GroupBitmap => "GROUP_BITMAP",
        TransitionMask(..) => "TRANSITION_MASK",
        Transition(..) => "TRANSITION",
        GroupTransition(..) => "GROUP_TRANSITION",
        Create(i) | Canvas(i, _) => {
            live[i] = true;
            visible[i] = true;
            if matches!(step, Create(_)) { "CG" } else { "CANVAS" }
        }
        End(i) => {
            live[i] = false;
            "CGEND"
        }
        Show(i, v) => {
            visible[i] = v;
            if v { "SHOW" } else { "HIDE" }
        }
        Copy(a, b, attrs, _) => {
            if attrs {
                visible[b] = visible[a];
            } else if !live[b] {
                visible[b] = true;
            }
            live[b] = true;
            if attrs { "COPY" } else { "COPY2" }
        }
        Alpha(..) => "ALPHA",
        Mask(..) => "MID",
        Merge(_, _, second, ..) => {
            if second {
                "MERGE2"
            } else {
                "MERGE"
            }
        }
        Swap(a, b) => {
            visible.swap(a, b);
            "SWAP2"
        }
        ScaleTo(_, dst, _, linear, _) => {
            if !live[dst] {
                visible[dst] = true;
            }
            live[dst] = true;
            if linear { "SIZE2_TO" } else { "SIZE_TO" }
        }
        Rotate(..) => "ROTATION",
        Scale4(..) => "SIZE4",
        Scale(_, _, linear, _) => {
            if linear {
                "SIZE2"
            } else {
                "SIZE"
            }
        }
        Priority(_, 0) => "SIZE",
        Priority(_, 1) => "REVERSE",
        Priority(..) => "UNKNOWN",
        Modify(_, change) => match change {
            H => "HORIZONTAL",
            V => "VERTICAL",
            Invert => "REVERSE",
            Paint(mode, ..) => ["RECTPAINT", "RECTPAINT2", "RECTPAINT3"][mode as usize - 1],
        },
        Render => {
            *rendered = true;
            *frames += 1;
            "FRAME"
        }
    }
}
