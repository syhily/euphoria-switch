use crate::matrix::Change::Paint;
use crate::matrix::Rect;
use crate::matrix::Step;
use crate::matrix::Step::Alpha;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Child;
use crate::matrix::Step::DropGroup;
use crate::matrix::Step::DropNested;
use crate::matrix::Step::End;
use crate::matrix::Step::FreezePicture;
use crate::matrix::Step::GroupAlpha;
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::Modify;
use crate::matrix::Step::NestedImage;
use crate::matrix::Step::Picture;
use crate::matrix::Step::PlaceGroup;
use crate::matrix::Step::Render;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::ScreenTile;
use crate::matrix::Step::ShowPicture;
use crate::matrix::Step::Tint;
use crate::matrix::Step::TintPicture;
use crate::matrix::legal_steps::legal;
use crate::matrix::runner::Runner;

#[derive(Clone, Copy)]
pub(super) enum PictureView {
    Resident,
    Frozen,
    Crop(Rect),
    Cell(Rect, u32),
}

impl PictureView {
    pub(super) fn append(self, steps: &mut Vec<Step>, screen: bool) {
        let region = match self {
            Self::Resident => return,
            Self::Frozen => None,
            Self::Crop(rect) | Self::Cell(rect, _) => Some(rect),
        };
        steps.push(FreezePicture(screen, region));
        if let Self::Cell(_, gain) = self {
            steps.extend([
                ShowPicture(screen, false),
                TintPicture(screen, gain),
                ShowPicture(screen, true),
            ]);
        }
    }
}

pub(super) fn composite_alpha_cases(runner: &mut Runner) {
    for alpha in [0, 1, 2, 63, 64, 127, 128, 129, 254, 255, 256] {
        for attrs in [false, true] {
            for kind in 0..4 {
                let screen = kind != 3;
                let mut steps = if screen {
                    vec![Canvas(0, (3, 3)), Modify(0, Paint(1, 0x173651, None))]
                } else {
                    vec![Child(0, 0, 0, 0, true), Tint(0, 0x173651)]
                };
                match kind {
                    0 => steps.extend([
                        Picture {
                            screen,
                            rgb: 0x835ad2,
                            x: 1,
                            y: 0,
                            z: 1,
                        },
                        Alpha(1, alpha),
                    ]),
                    1 => steps.extend([ScreenTile(1, 0), Modify(1, Paint(3, 0x81835ad2, None)), Alpha(1, alpha)]),
                    _ => steps.extend([
                        NestedImage(screen, 0x835ad2, 0, 0),
                        PlaceGroup(screen, 1, 0, 1, true),
                        GroupAlpha(screen, alpha),
                    ]),
                }
                if attrs {
                    steps.push(Render);
                }
                if screen {
                    steps.extend([ScreenCopy(attrs), if kind == 2 { DropNested } else { End(1) }, End(0)]);
                } else {
                    steps.extend([
                        GroupCopy(3, attrs, None),
                        GroupAlpha(false, 256 - alpha),
                        GroupCopy(2, attrs, None),
                        DropGroup,
                    ]);
                }
                steps.push(Render);
                assert!(legal(&steps), "{steps:?}");
                runner
                    .run((3, 3), 42, &steps)
                    .unwrap_or_else(|err| panic!("{steps:?} {err:?}"));
            }
        }
    }
}

#[test]
pub(super) fn composite_layer_alpha() {
    composite_alpha_cases(&mut Runner::new(false));
}
