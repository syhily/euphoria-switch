use super::{FrozenSurface, Texture};
use crate::{SizeU32, TextImage};

pub struct ImageGlyph<'a> {
    src: &'a Texture,
    cell: (u32, u32, u32, u32),
    size: SizeU32,
    tint: Option<[u32; 3]>,
}

pub fn meido_channel(x: u8, v: u8) -> u8 {
    let x = i32::from(x);
    let hi = i32::from(v.saturating_sub(0x80));
    let lo = i32::from(0x80u8.saturating_sub(v));
    let delta = (((255 - x) * hi) >> 7) - ((x * lo) >> 7);
    ((x + delta) & 0xff) as u8
}

pub fn apply_meido(texture: &mut Texture, set: i64) {
    let [_, r, g, b] = (set as u32).to_be_bytes();
    for pixel in texture.rgba.chunks_exact_mut(4) {
        for (channel, target) in pixel.iter_mut().zip([r, g, b]) {
            *channel = meido_channel(*channel, target);
        }
    }
}

impl<'a> ImageGlyph<'a> {
    pub(crate) fn from_tinted(src: &'a Texture) -> Self {
        Self {
            src,
            cell: (0, 0, src.width, src.height),
            size: SizeU32 {
                width: src.width,
                height: src.height,
            },
            tint: None,
        }
    }

    pub fn new(image: &TextImage, src: &'a Texture) -> Option<Self> {
        let (x, y, w, h) = image.cell.unwrap_or((0, 0, src.width, src.height));
        let w = w.min(src.width.saturating_sub(x));
        let h = h.min(src.height.saturating_sub(y));
        if w == 0 || h == 0 {
            return None;
        }
        Some(Self {
            src,
            cell: (x, y, w, h),
            size: SizeU32 {
                width: if image.width == 0 { w } else { image.width },
                height: if image.height == 0 { h } else { image.height },
            },
            tint: image
                .tint
                .map(|c| [(c >> 16) & 255, (c >> 8) & 255, c & 255]),
        })
    }

    pub fn size(&self) -> SizeU32 {
        self.size
    }

    pub fn paint(&self, dst: &mut [u8], w: u32, h: u32, x: i64, y: i64) -> bool {
        let (cx, cy, cw, ch) = self.cell;
        let SizeU32 { width, height } = self.size;
        let end_x = x.saturating_add(i64::from(width));
        let end_y = y.saturating_add(i64::from(height));
        if end_x > i64::from(w) || end_y > i64::from(h) {
            return false;
        }
        let mut painted = false;
        for row in y.max(0)..end_y {
            let sy = cy + ((row - y) as u64 * u64::from(ch) / u64::from(height)) as u32;
            for col in x.max(0)..end_x {
                let sx = cx + ((col - x) as u64 * u64::from(cw) / u64::from(width)) as u32;
                let si = (sy as usize * self.src.width as usize + sx as usize) * 4;
                let a = u32::from(self.src.rgba[si + 3]);
                if a == 0 {
                    continue;
                }
                let di = (row as usize * w as usize + col as usize) * 4;
                let inv = 255 - a;
                for c in 0..3 {
                    let mut channel = self.src.rgba[si + c];
                    if let Some(tint) = self.tint {
                        channel = meido_channel(channel, tint[c] as u8);
                    }
                    let channel = u32::from(channel);
                    dst[di + c] = ((channel * a + u32::from(dst[di + c]) * inv + 127) / 255) as u8;
                }
                dst[di + 3] = (a + u32::from(dst[di + 3]) * inv / 255) as u8;
                painted = true;
            }
        }
        painted
    }
}

impl FrozenSurface {
    pub(crate) fn can_tint_glyph(&self) -> bool {
        let size = match self {
            Self::Asset(asset) => asset.covered,
            Self::Fill(fill) => fill.canvas,
        };
        (1..=512).contains(&size.width) && (1..=512).contains(&size.height)
    }

    pub(crate) fn tint_glyph(self, gain: i64) -> Self {
        let Self::Asset(mut asset) = self else {
            return self.edit_pixels(|pixels| apply_meido(pixels, gain));
        };
        let SizeU32 { width, height } = asset.covered;
        if (width, height) != (asset.pixels().width, asset.pixels().height) {
            let (x, y) = asset.origin;
            let stride = asset.pixels().width as usize * 4;
            let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
            for row in y..y + height {
                let start = row as usize * stride + x as usize * 4;
                rgba.extend_from_slice(&asset.pixels().rgba[start..start + width as usize * 4]);
            }
            asset.storage = super::PixelStorage::Ready(std::rc::Rc::new(Texture {
                width,
                height,
                rgba,
            }));
            asset.origin = (0, 0);
        }
        apply_meido(asset.storage.make_mut(), gain);
        Self::Asset(asset)
    }
}

impl ImageGlyph<'_> {
    pub(crate) fn at(&self, x: i64, y: i64) -> impl Fn(&mut [u8], u32, u32) + '_ {
        move |rgba, width, height| {
            self.paint(rgba, width, height, x, y);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `reverse/evidence/bno_command_vectors.json` (real `CGACT[TEXT]` blits on an 8×8 layer):
    /// DRAWMODE 0 writes the whole cell (ink from SET with alpha 255, one bits opaque black),
    /// DRAWMODE 1 writes only the ink pixels, and a negative X is clamped to 0 by the command's
    /// coordinate clamp. The port's glyph paint is the same pixel rule given such a cell image.
    /// The engine rejects an 8×8 cell at X=1 or Y=1 on an 8×8 destination as a whole.
    #[test]
    fn text_cell_paint_matches_the_0474_blits() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/bno_command_vectors.flat.tsv"
        ));
        // `[index, [B, G, R, A]]`: the controlled DIB has its single ink pixel at (0, 0).
        let ink_bgra = {
            let v = nested_u8(get(&evidence, "default_drawmode0_full_cell.ink_pixel"));
            assert_eq!(v[0], 0);
            [v[1], v[2], v[3], v[4]]
        };
        let bg_bgra = {
            let v = nested_u8(get(&evidence, "default_drawmode0_full_cell.non_ink_pixel"));
            [v[1], v[2], v[3], v[4]]
        };
        let ink = [ink_bgra[2], ink_bgra[1], ink_bgra[0], ink_bgra[3]];
        let bg = [bg_bgra[2], bg_bgra[1], bg_bgra[0], bg_bgra[3]];
        let image = TextImage {
            asset: Vec::new(),
            cell: None,
            width: 0,
            height: 0,
            tint: None,
        };
        let cell = |background: Option<[u8; 4]>| Texture {
            width: 8,
            height: 8,
            rgba: (0..64)
                .flat_map(|i| {
                    if i == 0 {
                        ink
                    } else {
                        background.unwrap_or([0; 4])
                    }
                })
                .collect(),
        };
        let destination = |fill: [u8; 4]| vec![fill[0], fill[1], fill[2], fill[3]].repeat(64);
        let changed = |before: &[u8], after: &[u8]| -> usize {
            before
                .chunks_exact(4)
                .zip(after.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count()
        };

        // DRAWMODE 0: the whole cell.
        let src = cell(Some(bg));
        let glyph = ImageGlyph::new(&image, &src).unwrap();
        let before = destination([10, 20, 30, 40]);
        let mut dst = before.clone();
        assert!(glyph.paint(&mut dst, 8, 8, 0, 0));
        assert_eq!(
            changed(&before, &dst),
            int(get(&evidence, "default_drawmode0_full_cell.changed_count")) as usize
        );
        assert_eq!(&dst[..4], &ink);
        assert!(dst[4..].chunks_exact(4).all(|p| p == bg));

        // DRAWMODE 1: ink only, other pixels untouched.
        let src = cell(None);
        let glyph = ImageGlyph::new(&image, &src).unwrap();
        let before = destination([10, 20, 30, 40]);
        let mut dst = before.clone();
        assert!(glyph.paint(&mut dst, 8, 8, 0, 0));
        assert_eq!(changed(&before, &dst), 1);
        assert_eq!(&dst[..4], &ink);
        assert_eq!(&dst[4..], &before[4..]);

        // X = -1 is clamped to 0 by the CGACT coordinate clamp before the blit (TEXT is outside
        // the raw-region keyword set), so the glyph paint itself only ever sees X >= 0.
        assert_eq!(
            int(get(&evidence, "negative_x_clamped_to_zero.coordinate")),
            0
        );
        assert_eq!(
            get(&evidence, "right_edge_rejects_whole_cell.unchanged"),
            "true"
        );
        for (x, y) in [(1, 0), (0, 1)] {
            let mut dst = before.clone();
            assert!(!glyph.paint(&mut dst, 8, 8, x, y));
            assert_eq!(dst, before, "overhanging cell at ({x}, {y})");
        }
    }
}
