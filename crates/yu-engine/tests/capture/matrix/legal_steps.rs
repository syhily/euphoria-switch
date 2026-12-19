use crate::matrix::Change::Paint;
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

pub(super) fn legal(steps: &[Step]) -> bool {
    let mut live = [false; 4];
    let mut children = [0; 2];
    let mut nested_screen = false;
    #[derive(Clone, Copy, PartialEq)]
    enum Font {
        Cold,
        Ready,
        Copied,
        Tinted,
    }
    let mut font = None;
    let mut cells = [None; 4];
    for (index, &step) in steps.iter().enumerate() {
        match step {
            Copy(_, i, _, Some(_)) => cells[i] = Some(false),
            Swap(a, b) => cells.swap(a, b),
            End(i)
            | Create(i)
            | Canvas(i, _)
            | Modify(i, _)
            | Copy(_, i, ..)
            | ScaleTo(_, i, ..)
            | Merge(_, i, ..)
            | Mask(_, i)
            | CellDraw(_, i, ..)
            | Text(i, ..)
            | PageClear(i)
            | BitmapDraw(i, ..)
            | Priority(i, ..)
            | Rotate(i, ..)
            | GroupCopy(i, ..) => cells[i] = None,
            ScreenTile(..) => cells[1] = None,
            ScreenCopy(_) | ScreenCopyRegion(..) => cells[3] = None,
            _ => {}
        }
        match step {
            BitmapAtlas(_) => font = Some(Font::Ready),
            ColdBitmapAtlas(_) => font = Some(Font::Cold),
            ColdCellCopy(i, ..) | ColdFullCopy(i, ..) if font == Some(Font::Cold) => {
                font = Some(Font::Copied);
                live[i] = true;
                cells[i] = Some(false);
            }
            BitmapTint(_) if matches!(font, Some(Font::Cold | Font::Ready)) => font = Some(Font::Tinted),
            BitmapDraw(i, ..) if live[i] && font == Some(Font::Tinted) => {}
            BitmapEnd if font.is_some() => font = None,
            CellTint(i, _) if live[i] && cells[i] == Some(false) => cells[i] = Some(true),
            CellDraw(src, dst, ..) if live[src] && live[dst] && src != dst && cells[src] == Some(true) => {}
            NestedImage(false, ..) if matches!(children[1], 0 | 6) => children[1] = 5,
            PlaceGroup(false, ..) if children[1] == 5 => children[1] = 6,
            NestedImage(true, ..) if live == [true, false, false, false] && children == [0; 2] && !nested_screen => {
                nested_screen = true
            }
            PlaceGroup(true, ..) if matches!(steps[..index], [.., NestedImage(true, ..)]) => {}
            GroupAlpha(false, _) | Mode(false, _) | AffinePicture(false, ..) if children[1] == 6 => {}
            AffinePicture(true, ..)
                if live[1]
                    && matches!(
                        steps[..index],
                        [.., Picture { screen: true, .. }] | [.., FreezePicture(true, _)]
                    ) => {}
            Mode(true, _) if live[1] && matches!(steps[..index], [.., Alpha(1, _)]) => {}
            GroupAlpha(true, _) if nested_screen && matches!(steps[..index], [.., PlaceGroup(true, ..)]) => {}
            ScreenCopy(_)
                if nested_screen
                    && children == [0; 2]
                    && live == [true, false, false, false]
                    && matches!(
                        steps[..index],
                        [
                            ..,
                            PlaceGroup(true, ..) | GroupAlpha(true, _) | GroupTransition(true, ..)
                        ] | [.., PlaceGroup(true, ..) | GroupAlpha(true, _), Render]
                    ) =>
            {
                live[3] = true
            }
            DropNested if nested_screen => nested_screen = false,
            Picture { screen: false, .. } if children[1] == 0 => children[1] = 3,
            Picture { screen: true, .. } | ScreenTile(..) if live == [true, false, false, false] => live[1] = true,
            FreezePicture(false, _) if children[1] == 3 => children[1] = 4,
            FreezePicture(true, _) if live[1] && matches!(steps[..index], [.., Picture { screen: true, .. }]) => {}
            ShowPicture(s, false) if matches!(steps[..index], [.., FreezePicture(p, Some(_))] if p == s) => {}
            TintPicture(s, _) if matches!(steps[..index], [.., ShowPicture(p, false)] if p == s) => {}
            ShowPicture(s, true) if matches!(steps[..index], [.., TintPicture(p, _)] if p == s) => {}
            ScreenCopy(_) | ScreenCopyRegion(..) if live == [true, true, false, false] && children == [0; 2] => {
                let prefix = match &steps[..index] {
                    [rest @ .., Render, Modify(1, Paint(1 | 3, _, None))] => rest,
                    prefix => prefix,
                };
                let mut prefix = prefix;
                while let [rest @ .., Render | Show(..) | Alpha(..)] = prefix {
                    prefix = rest;
                }
                let prefix = match prefix {
                    [rest @ .., AffinePicture(true, ..)] => rest,
                    [rest @ .., Alpha(1, _), Mode(true, _)] | [rest @ .., Alpha(1, _)] => rest,
                    [
                        rest @ ..,
                        ShowPicture(true, false),
                        TintPicture(true, _),
                        ShowPicture(true, true),
                    ] => rest,
                    _ => prefix,
                };
                let prefix = match prefix {
                    [rest @ .., FreezePicture(true, _) | Copy(1, 1, false, Some(_))] => rest,
                    _ => prefix,
                };
                if !matches!(
                    prefix,
                    [
                        ..,
                        Modify(0, Paint(1, _, None)),
                        ScreenTile(..),
                        Modify(1, Paint(1 | 3, _, None))
                    ] | [.., Modify(0, Paint(1, _, None)), Picture { screen: true, .. }]
                ) {
                    return false;
                }
                live[3] = true
            }
            GroupText(_) if children[1] == 2 => {}
            GroupBitmap if children[1] == 2 && font == Some(Font::Tinted) => {}
            TransitionMask(_) if !live[2] && (live[1] || children[1] == 2) => live[2] = true,
            Transition(true, ..) if live[1] && live[2] => {}
            Transition(false, ..) if children[1] == 2 && live[2] => {}
            GroupTransition(true, ..) if nested_screen && live[2] => {}
            GroupTransition(false, ..) if children[1] == 6 && live[2] => {}
            Child(i, ..) if children[i] == 0 => children[i] = 1,
            Tint(i, _) if children[i] > 0 => children[i] = 2,
            GroupCopy(i, ..) if children.iter().all(|&state| state >= 2 && state != 5) => live[i] = true,
            DropGroup if children != [0; 2] => children = [0; 2],
            Text(i, ..) | PageClear(i) if live[i] => {}
            Create(i) | Canvas(i, _) if !live[i] => live[i] = true,
            End(i) if live[i] => live[i] = false,
            Copy(a, b, ..) | ScaleTo(a, b, ..) if live[a] => live[b] = true,
            Modify(i, _) | Priority(i, ..) | Rotate(i, ..) | Scale(i, ..) | Scale4(i, ..) if live[i] => {}
            Show(_, _) | Alpha(_, _) => {}
            Swap(a, b) | Merge(a, b, ..) | Mask(a, b) if live[a] && live[b] => {}
            Render => {}
            _ => return false,
        }
    }
    true
}
