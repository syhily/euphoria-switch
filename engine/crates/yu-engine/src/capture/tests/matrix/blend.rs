use super::*;
use yu_gfx::surface::kernels::RowKernel;

const MODES: [i64; 7] = [1, 2, 3, 5, 6, 7, 9];

pub(super) fn reference_crop(
    dst: &mut [u8],
    src: &[u8],
    layer: i64,
    mode: i64,
    x: usize,
    y: usize,
    width: usize,
    mm3: &mut [u32; 4],
) {
    let mut kernel = RowKernel::new(
        yu_gfx::BlendMode::from_code(mode).unwrap(),
        layer as i16,
        true,
        (y * width + x) * 4,
        width,
    )
    .with_mm3(*mm3);
    let out = kernel.blend(dst.try_into().unwrap(), src.try_into().unwrap());
    dst.copy_from_slice(&out);
    *mm3 = kernel.mm3();
}

pub(super) fn reference(dst: &mut [u8], src: &[u8], layer: i64, mode: i64) {
    if mode == 0 {
        return reference_over(dst, src, layer);
    }
    let factor = (layer as f64 / 255.0).clamp(0.0, 1.0);
    let unorm = |x: f64| (x * 255.0).round().clamp(0.0, 255.0) / 255.0;
    let a = unorm(f64::from(src[3]) / 255.0 * factor);
    for (i, byte) in dst.iter_mut().enumerate() {
        let d = f64::from(*byte) / 255.0;
        let tex = f64::from(src[i]) / 255.0;
        let s = if i == 3 {
            a
        } else {
            unorm(match mode {
                1 => tex,
                3 | 7 => 1.0 - a * (1.0 - tex),
                _ => tex * a,
            })
        };
        let result = match mode {
            1 => d + a * s,
            2 => d * (1.0 - s),
            3 => d * s,
            5 => 1.0 - (1.0 - d) * (1.0 - s),
            6 => d.max(s),
            7 => d.min(s),
            9 => d * (1.0 - s) + s * (1.0 - d),
            _ => unreachable!(),
        };
        *byte = (result * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

#[derive(Clone, Copy)]
enum Source {
    Picture,
    Crop,
    Fill,
    Group,
}

impl Source {
    fn sequence(
        self,
        size: (usize, usize),
        mode: i64,
        alpha: i64,
        attrs: bool,
        rgb: u32,
    ) -> Vec<Step> {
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
            Self::Group => steps.extend([
                NestedImage(false, rgb, 0, 0),
                PlaceGroup(false, 0, 0, 1, true),
            ]),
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
        steps.extend([
            Create(2),
            consume_source(rng, size, 3, 2),
            Render,
            End(2),
            End(3),
        ]);
    }
}

#[test]
fn empty_multiply_group_does_not_clear_parent_alpha() {
    let mut runner = Runner::new(false);
    let mut gfx = GfxState::new(runner.table.clone(), GfxConfig::new(Viewport::new(3, 3)));
    gfx.set_resident_assets(runner.soft.textures().resident_assets());
    runner.publish_bitmap(0x123456);
    for step in [
        Child(0, 0, 0, 0, true),
        Tint(0, 0x173651),
        NestedImage(false, 0x123456, 0, 0),
        PlaceGroup(false, 0, 0, 1, true),
        Mode(false, 3),
    ] {
        gfx.consume_events(&[event(&runner.table, 1, step)]);
    }
    gfx.consume_events(&[
        call(
            1,
            "CG",
            vec![
                arg(
                    &runner.table,
                    "CG",
                    "ID",
                    Value::Str(b"panel/sub/pic".to_vec()),
                ),
                arg(&runner.table, "CG", "E", Value::Int(0)),
            ],
        ),
        event(&runner.table, 1, GroupCopy(3, false, None)),
    ]);
    check_state(&gfx).unwrap();
    let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
    let result = capture.capture(&gfx, b"D").unwrap().unwrap();
    assert_eq!(&result.rgba[..4], &[0x17, 0x36, 0x51, 255]);
}

#[test]
fn fixed_blends_freeze_in_order() {
    cases(&mut Runner::new(false));
}
