pub(super) fn exact_row(
    mode: i64,
    alpha: i64,
    pixel_alpha: bool,
    _dst_byte_offset: usize,
    dst: &mut [u8],
    src: &[u8],
    state: &mut yu_gfx::surface::engine_row::MmxRowState,
) {
    let mut dst_b = Vec::with_capacity(dst.len());
    let mut src_b = Vec::with_capacity(src.len());
    for px in dst.chunks_exact(4) {
        dst_b.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    for px in src.chunks_exact(4) {
        src_b.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    yu_gfx::surface::engine_row::blend_unmasked_engine_row(
        &yu_gfx::surface::engine_row::UnmaskedRowParams {
            mode_code: mode as u8,
            job67: pixel_alpha,
            layer_a: i32::try_from(alpha).unwrap(),
            build: yu_gfx::surface::kernels::KernelBuild::Game,
        },
        &mut dst_b,
        &src_b,
        _dst_byte_offset,
        state,
    );
    for (px, bpx) in dst.chunks_exact_mut(4).zip(dst_b.chunks_exact(4)) {
        px.copy_from_slice(&[bpx[2], bpx[1], bpx[0], bpx[3]]);
    }
}

pub(super) struct ExactMaskStream(yu_gfx::surface::engine_row::MaskedRowStream);

impl ExactMaskStream {
    pub(super) fn new(mode: i64, alpha: i64, pixel_alpha: bool, t: i64, ta: i64) -> Self {
        Self(yu_gfx::surface::engine_row::MaskedRowStream::new(
            yu_gfx::surface::engine_row::MaskedRowParams::new(
                t as i32,
                ta as i32,
                alpha as i32,
                pixel_alpha,
                mode as u8,
            ),
        ))
    }

    pub(super) fn blend_row(&mut self, dst: &mut [u8], src: &[u8], mask: &[u8]) {
        self.0.blend_row(dst, src, mask);
    }
}

use crate::matrix::Change::Paint;
use crate::matrix::Step;
use crate::matrix::Step::Alpha;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Child;
use crate::matrix::Step::Create;
use crate::matrix::Step::DropGroup;
use crate::matrix::Step::End;
use crate::matrix::Step::FreezePicture;
use crate::matrix::Step::GroupAlpha;
use crate::matrix::Step::GroupCopy;
use crate::matrix::Step::Mode;
use crate::matrix::Step::Modify;
use crate::matrix::Step::NestedImage;
use crate::matrix::Step::Picture;
use crate::matrix::Step::PlaceGroup;
use crate::matrix::Step::Render;
use crate::matrix::Step::ScreenCopy;
use crate::matrix::Step::ScreenTile;
use crate::matrix::Step::Tint;
use crate::matrix::legal_steps::legal;
use crate::matrix::rng::Rng;
use crate::matrix::rng::consume_source;
use crate::matrix::runner::Runner;

const MODES: [i64; 7] = [1, 2, 3, 5, 6, 7, 9];

#[derive(Clone, Copy)]
enum Source {
    Picture,
    Crop,
    Fill,
    Group,
}

impl Source {
    pub(super) fn sequence(self, size: (usize, usize), mode: i64, alpha: i64, attrs: bool, rgb: u32) -> Vec<Step> {
        let screen = !matches!(self, Self::Group);
        let mut steps = if screen {
            vec![Canvas(0, size), Modify(0, Paint(1, !rgb, None))]
        } else {
            vec![Child(0, 0, 0, 0, true), Tint(0, !rgb)]
        };
        match self {
            Self::Picture | Self::Crop => {
                steps.push(Picture {
                    screen,
                    rgb,
                    x: 0,
                    y: 0,
                    z: 1,
                });
                if matches!(self, Self::Crop) {
                    steps.push(FreezePicture(true, Some([1, 0, 1, 1])));
                }
            }
            Self::Fill => steps.extend([ScreenTile(0, 0), Modify(1, Paint(3, rgb, None))]),
            Self::Group => steps.extend([NestedImage(false, rgb, 0, 0), PlaceGroup(false, 0, 0, 1, true)]),
        }
        steps.push(if screen {
            Alpha(1, alpha)
        } else {
            GroupAlpha(false, alpha)
        });
        steps.push(Mode(screen, mode));
        if attrs {
            steps.push(Render);
        }
        if screen {
            steps.extend([ScreenCopy(attrs), End(1), End(0)]);
        } else {
            steps.extend([
                GroupCopy(3, attrs, None),
                Mode(false, 0),
                GroupCopy(1, false, None),
                DropGroup,
                End(1),
            ]);
        }
        steps
    }
}

pub(super) fn cases(runner: &mut Runner) {
    for mode in MODES {
        for source in [Source::Picture, Source::Crop, Source::Fill, Source::Group] {
            for alpha in [1, 128, 256] {
                for attrs in [false, true] {
                    let mut steps = source.sequence((3, 3), mode, alpha, attrs, 0x81dc328a);
                    steps.push(Render);
                    assert!(legal(&steps), "{steps:?}");
                    runner
                        .run((3, 3), 0, &steps)
                        .unwrap_or_else(|err| panic!("{steps:?}: {err:?}"));
                }
            }
        }
    }
}

pub(super) fn generate(rng: &mut Rng, size: (usize, usize), steps: &mut Vec<Step>) {
    for source in [
        [Source::Picture, Source::Crop, Source::Fill][rng.take(3)],
        Source::Group,
    ] {
        let mode = MODES[rng.take(MODES.len())];
        let alpha = 1 + rng.take(256) as i64;
        steps.extend(source.sequence(size, mode, alpha, rng.take(2) == 0, rng.next()));
        steps.extend([Create(2), consume_source(rng, size, 3, 2), Render, End(2), End(3)]);
    }
}
