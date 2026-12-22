use crate::matrix::Step;
use crate::matrix::Step::AffinePicture;
use crate::matrix::Step::BitmapAtlas;
use crate::matrix::Step::BitmapDraw;
use crate::matrix::Step::BitmapEnd;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::CellDraw;
use crate::matrix::Step::CellTint;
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
use crate::matrix::Step::PageClear;
use crate::matrix::Step::Picture;
use crate::matrix::Step::PlaceGroup;
use crate::matrix::Step::Priority;
use crate::matrix::Step::Rotate;
use crate::matrix::Step::Scale;
use crate::matrix::Step::Scale4;
use crate::matrix::Step::ScaleTo;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::ScreenCopyRegion;
use crate::matrix::Step::ScreenTile;
use crate::matrix::Step::Swap;
use crate::matrix::Step::Text;
use crate::matrix::Step::Tint;
use crate::matrix::Step::TintPicture;
use crate::matrix::Step::Transition;
use crate::matrix::campaign::OpName;

pub(super) fn track_sources(
    step: Step,
    alpha: &[i64; 4],
    op: OpName,
    sources: &mut [Option<&'static str>; 4],
    bitmap: &mut Option<&'static str>,
    group_picture: &mut Option<&'static str>,
    screen_picture: &mut Option<&'static str>,
) {
    match step {
        Picture { screen: true, .. } => {
            *screen_picture = Some("PICTURE_SCREEN");
            sources[1] = None;
        }
        GroupTransition(true, ..) => *screen_picture = Some("GROUP_TRANSITION_SCREEN"),
        GroupTransition(false, ..) => *group_picture = Some("GROUP_TRANSITION_GROUP"),
        Transition(true, ..) => *screen_picture = Some("TRANSITION_SCREEN"),
        Transition(false, ..) => *group_picture = Some("TRANSITION_GROUP"),
        Mode(true, _) => *screen_picture = Some("BLEND_SCREEN"),
        Mode(false, 0) => *group_picture = Some("ALPHA_GROUP"),
        Mode(false, _) => *group_picture = Some("BLEND_GROUP"),
        AffinePicture(false, x, y) if x.abs() > 1 || y.abs() > 1 => *group_picture = Some("SCALE_GROUP"),
        AffinePicture(true, x, y) if x.abs() > 1 || y.abs() > 1 => *screen_picture = Some("SCALE_SCREEN"),
        AffinePicture(false, ..) => *group_picture = Some("AFFINE_GROUP"),
        AffinePicture(true, ..) => *screen_picture = Some("AFFINE_SCREEN"),
        GroupAlpha(false, _) => *group_picture = Some("ALPHA_GROUP"),
        GroupAlpha(true, _) => *screen_picture = Some("ALPHA_SCREEN"),
        PlaceGroup(false, ..) => *group_picture = Some("NESTED_GROUP"),
        PlaceGroup(true, ..) => *screen_picture = Some("NESTED_SCREEN"),
        DropNested => *screen_picture = None,
        Picture { screen: false, .. } => *group_picture = Some("PICTURE_GROUP"),
        FreezePicture(true, None) => *screen_picture = Some("FROZEN_SCREEN"),
        FreezePicture(false, None) => *group_picture = Some("FROZEN_GROUP"),
        FreezePicture(true, Some(_)) => *screen_picture = Some("CROP_SCREEN"),
        FreezePicture(false, Some(_)) => *group_picture = Some("CROP_GROUP"),
        TintPicture(true, _) => *screen_picture = Some("CELL_SCREEN"),
        TintPicture(false, _) => *group_picture = Some("CELL_GROUP"),
        DropGroup | Tint(1, _) => *group_picture = None,
        ScreenTile(..) => {
            *screen_picture = None;
            sources[1] = None;
        }
        ScreenCopy(_) if alpha[1] < 255 && *screen_picture == Some("PICTURE_SCREEN") => {
            sources[3] = Some("ALPHA_PICTURE")
        }
        ScreenCopy(_) if alpha[1] < 255 && screen_picture.is_none() => sources[3] = Some("ALPHA_FILL"),
        ScreenCopy(_) if sources[1] == Some("CROP") && screen_picture.is_none() => {
            sources[3] = Some("CROP_FILL_SCREEN")
        }
        ScreenCopyRegion(..) => sources[3] = Some("REGION_SCREEN"),
        ScreenCopy(_) => sources[3] = Some(screen_picture.unwrap_or("SCREEN")),
        GroupCopy(i, ..) => sources[i] = Some(group_picture.unwrap_or("GROUP")),
        Text(1, ..) => {
            *screen_picture = Some("TEXT_SCREEN");
            sources[1] = Some("TEXT");
        }
        GroupText(..) => *group_picture = Some("TEXT_GROUP"),
        GroupBitmap => *group_picture = Some("BITMAP_TEXT_GROUP"),
        BitmapDraw(1, ..) => {
            *screen_picture = Some("BITMAP_TEXT_SCREEN");
            sources[1] = *bitmap;
        }
        Text(i, ..) => sources[i] = Some("TEXT"),
        BitmapAtlas(_) => *bitmap = Some("BITMAP"),
        ColdBitmapAtlas(_) => *bitmap = Some("COLD_BITMAP"),
        BitmapEnd => *bitmap = None,
        BitmapDraw(i, ..) => sources[i] = *bitmap,
        ColdCellCopy(i, ..) | ColdFullCopy(i, ..) => sources[i] = Some("COLD_CELL"),
        CellTint(i, _) if sources[i] == Some("COLD_CELL") => sources[i] = Some("COLD_TINTED_CELL"),
        Scale(i, ..) if sources[i] == Some("COLD_TINTED_CELL") => sources[i] = Some("COLD_SCALED_CELL"),
        CellDraw(_, i, ..) if sources[i] == Some("TEXT") && matches!(op, "ALPHA_CELL_MERGE" | "ALPHA_CELL_MERGE2") => {
            sources[i] = Some("ALPHA_CELL_TEXT")
        }
        CellDraw(src, i, ..) if sources[src] == Some("COLD_SCALED_CELL") => sources[i] = Some("COLD_CELL_BITMAP"),
        CellTint(i, _) => sources[i] = Some("TINTED_CELL"),
        Scale(i, ..) if matches!(sources[i], Some("TINTED_CELL" | "SCALED_CELL")) => sources[i] = Some("SCALED_CELL"),
        CellDraw(_, i, ..) => sources[i] = Some("CELL_BITMAP"),
        Swap(a, b) => sources.swap(a, b),
        Create(i) => sources[i] = Some("ASSET"),
        Copy(_, i, _, Some(_)) => sources[i] = Some("CROP"),
        Canvas(i, _)
        | End(i)
        | PageClear(i)
        | Copy(_, i, ..)
        | ScaleTo(_, i, ..)
        | Scale(i, ..)
        | Scale4(i, ..)
        | Modify(i, _)
        | Priority(i, ..)
        | Rotate(i, ..)
        | Merge(_, i, ..)
        | Mask(_, i) => sources[i] = None,
        _ => {}
    }
}
