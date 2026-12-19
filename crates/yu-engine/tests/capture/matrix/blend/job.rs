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
    d + (((t - d) * eff) >> 8)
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

#[derive(Clone, Debug)]
pub(crate) struct Job {
    mode: i64,
    alpha: i64,
    pixel_alpha: bool,
    width: usize,
    misaligned: bool,
    index: usize,
    screen: [[u32; 4]; 2],
    mm3: [u32; 4],
}

impl Job {
    pub(crate) fn new(mode: i64, alpha: i64, pixel_alpha: bool, dst_offset: usize, width: usize) -> Self {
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

    pub(crate) fn with_mm3(mut self, mm3: [u32; 4]) -> Self {
        self.mm3 = mm3;
        self
    }

    pub(crate) fn mm3(&self) -> [u32; 4] {
        self.mm3
    }

    pub(crate) fn head(&self) -> bool {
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

    pub(crate) fn screen_full(&mut self, slot: usize, d: [i64; 4], s: [i64; 4]) -> [u8; 4] {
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

    pub(crate) fn blend(&mut self, dst: [u8; 4], src: [u8; 4]) -> [u8; 4] {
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
            for ((o, &dv), &tv) in out.iter_mut().zip(d.iter()).zip(t.iter()).take(3) {
                *o = sat(lerp(dv, tv, eff));
            }
        };
        let all = |f: &dyn Fn(usize) -> i64, out: &mut [u8; 4]| {
            for (c, o) in out.iter_mut().enumerate() {
                *o = sat(f(c));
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
                    return std::array::from_fn(|c| sat(((s[c] * (sa + 1)) >> 8) + i64::from(product[c])));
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
                                d[c] + ((s[c] * a) >> 8)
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
