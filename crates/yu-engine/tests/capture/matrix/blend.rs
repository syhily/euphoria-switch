use super::legal_steps::legal;
use super::rng::Rng;
use super::rng::consume_source;
use super::runner::Runner;
use super::*;

const MODES: [i64; 7] = [1, 2, 3, 5, 6, 7, 9];

#[derive(Clone, Debug)]
pub(super) struct Job {
    mode: i64,
    alpha: i64,
    pixel_alpha: bool,
    width: usize,
    misaligned: bool,
    index: usize,
    screen: [[u32; 4]; 2],
    mm3: [u32; 4],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Path {
    Scalar,
    Mmx,
}

#[inline]
fn sat(value: i64) -> u8 {
    value.clamp(0, 255) as u8
}

#[inline]
fn lerp(d: i64, t: i64, eff: i64) -> i64 {
    d + ((t - d) * eff >> 8)
}

#[inline]
fn high(a: u64, b: u64) -> u64 {
    (a * b) >> 16
}

fn lookup(mode: i64, d: i64, s: i64) -> i64 {
    let product = d * s / 255;
    match mode {
        3 => product,
        4 => {
            if d == 0 {
                if s == 0 { 0 } else { 255 }
            } else {
                (s * 255 / d).min(255)
            }
        }
        5 => d + s - product,
        6 => d.max(s),
        7 => d.min(s),
        8 => (d - s).abs(),
        9 => d + s - 2 * product,
        _ => unreachable!("no table for mode {mode}"),
    }
}

#[inline]
fn pixel_eff(sa: i64, a: i64) -> i64 {
    if a >= 256 { sa + 1 } else { ((sa + 1) * a) >> 8 }
}

impl Job {
    pub(super) fn new(mode: i64, alpha: i64, pixel_alpha: bool, dst_offset: usize, width: usize) -> Self {
        Self {
            mode,
            alpha,
            pixel_alpha,
            width,
            misaligned: dst_offset % 8 != 0,
            index: 0,
            screen: [[0; 4]; 2],
            mm3: [0; 4],
        }
    }

    pub(super) fn with_mm3(mut self, mm3: [u32; 4]) -> Self {
        self.mm3 = mm3;
        self
    }

    pub(super) fn mm3(&self) -> [u32; 4] {
        self.mm3
    }

    pub(super) fn head(&self) -> bool {
        self.mode == 0 && self.misaligned
    }

    fn path(&self) -> Path {
        let head = usize::from(self.head());
        if self.index < head {
            return Path::Scalar;
        }
        if self.mode == 3 {
            return Path::Mmx;
        }
        let paired = self.width - head;
        if self.index - head < paired & !1 {
            Path::Mmx
        } else {
            Path::Scalar
        }
    }

    pub(super) fn screen_full(&mut self, slot: usize, d: [i64; 4], s: [i64; 4]) -> [u8; 4] {
        let words = [
            ((d[0] << 8) as u64) | u64::from(self.screen[slot][1] & 0xff),
            (d[1] << 8) as u64,
            ((d[2] << 8) as u64) | u64::from(self.screen[slot][2] & 0xff),
            (d[3] << 8) as u64,
        ];
        let product = std::array::from_fn::<u32, 4, _>(|c| high(words[c], (s[c] + 1) as u64) as u32);
        let out = std::array::from_fn(|c| sat(d[c] + (s[c] - i64::from(product[c])).max(0)));
        self.screen[slot] = product;
        out
    }

    pub(super) fn blend(&mut self, dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
        let path = self.path();
        let slot = self.index.saturating_sub(usize::from(self.head())) % 2;
        self.index += 1;
        if self.alpha <= 0 {
            return dst;
        }
        let (d, s) = (dst.map(i64::from), src.map(i64::from));
        let (a, sa) = (self.alpha, s[3]);
        let full = a >= 256;
        let mmx = path == Path::Mmx;
        let mut out = dst;
        let per_pixel = |eff: i64, t: [i64; 4], out: &mut [u8; 4]| {
            for c in 0..3 {
                out[c] = sat(lerp(d[c], t[c], eff));
            }
        };
        let all = |f: &dyn Fn(usize) -> i64, out: &mut [u8; 4]| {
            for c in 0..4 {
                out[c] = sat(f(c));
            }
        };
        match self.mode {
            0 if !self.pixel_alpha => {
                if full {
                    return src;
                }
                all(
                    &|c| {
                        if !mmx || a < 128 {
                            lerp(d[c], s[c], a)
                        } else if a == 128 {
                            (d[c] + s[c] + 1) >> 1
                        } else {
                            lerp(s[c], d[c], 256 - a)
                        }
                    },
                    &mut out,
                );
            }
            0 if mmx => {
                if full {
                    let words = std::array::from_fn::<u64, 4, _>(|c| ((d[c] << 8) as u64) | u64::from(self.mm3[c]));
                    let product = std::array::from_fn::<u32, 4, _>(|c| high(words[c], (256 - sa) as u64) as u32);
                    self.mm3 = [product[1] & 0xff, product[2] >> 8, product[2] & 0xff, product[1] >> 8];
                    return std::array::from_fn(|c| sat((s[c] * (sa + 1) >> 8) + i64::from(product[c])));
                }
                let e = ((a * sa) >> 8) as u64;
                return std::array::from_fn(|c| {
                    sat(high((s[c] as u64) << 8, e + 1) as i64 + high((d[c] as u64) << 8, (e ^ 0xff) + 1) as i64)
                });
            }
            0 => {
                let eff = if full { sa + 1 } else { (((sa * a) >> 8) & 0xff) + 1 };
                per_pixel(eff, s, &mut out);
            }
            1 => {
                let t = std::array::from_fn(|c| (d[c] + s[c]).min(255));
                if !self.pixel_alpha {
                    all(
                        &|c| {
                            if full {
                                d[c] + s[c]
                            } else if mmx {
                                d[c] + (s[c] * a >> 8)
                            } else {
                                lerp(d[c], t[c], a)
                            }
                        },
                        &mut out,
                    );
                } else {
                    per_pixel(pixel_eff(sa, a), t, &mut out);
                }
            }
            2 => {
                let t = std::array::from_fn(|c| (s[c] - d[c]).max(0));
                if !self.pixel_alpha {
                    all(&|c| lerp(d[c], t[c], if full { 256 } else { a }), &mut out);
                } else {
                    per_pixel(pixel_eff(sa, a), t, &mut out);
                }
            }
            3 => {
                let t = std::array::from_fn(|c| lookup(self.mode, d[c], s[c]));
                if !self.pixel_alpha {
                    if full {
                        all(&|c| if mmx { (d[c] * (s[c] + 1)) >> 8 } else { t[c] }, &mut out);
                    } else {
                        all(&|c| lerp(d[c], t[c], a), &mut out);
                    }
                } else {
                    per_pixel(pixel_eff(sa, a), t, &mut out);
                }
            }
            5 => {
                let t = std::array::from_fn(|c| lookup(self.mode, d[c], s[c]));
                if !self.pixel_alpha {
                    if full {
                        if mmx {
                            return self.screen_full(slot, d, s);
                        }
                        for c in 0..4 {
                            out[c] = t[c] as u8;
                        }
                    } else {
                        all(&|c| lerp(d[c], t[c], a), &mut out);
                    }
                } else {
                    per_pixel(pixel_eff(sa, a), t, &mut out);
                }
            }
            4 | 6 | 7 | 8 | 9 => {
                let t = std::array::from_fn(|c| lookup(self.mode, d[c], s[c]));
                if !self.pixel_alpha {
                    all(
                        &|c| {
                            if full {
                                t[c]
                            } else if self.mode == 8 {
                                d[c] + (t[c] - d[c]) * a / 256
                            } else {
                                lerp(d[c], t[c], a)
                            }
                        },
                        &mut out,
                    );
                } else {
                    per_pixel(pixel_eff(sa, a), t, &mut out);
                }
            }
            _ => unreachable!("every other mode maps to Normal"),
        }
        out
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
