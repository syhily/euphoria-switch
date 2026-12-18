use super::*;
#[derive(Clone, Debug, PartialEq)]
pub enum FrozenSurface {
    Fill(FrozenFill),
    Asset(FrozenAsset),
}

impl FrozenSurface {
    pub fn pending_depth(&self) -> u8 {
        match self {
            Self::Asset(FrozenAsset {
                storage: PixelStorage::Composite(op),
                ..
            }) => op.depth(),
            _ => 0,
        }
    }

    pub(crate) fn source_file(&self) -> Option<&Rc<[u8]>> {
        match self {
            Self::Asset(asset) => asset.source_file.as_ref(),
            Self::Fill(fill) => fill.source_file.as_ref(),
        }
    }

    pub(crate) fn set_source_file(&mut self, file: Option<Rc<[u8]>>) {
        match self {
            Self::Asset(asset) => asset.source_file = file,
            Self::Fill(fill) => fill.source_file = file,
        }
    }

    pub fn canvas(&self) -> SizeU32 {
        match self {
            Self::Fill(fill) => fill.canvas,
            Self::Asset(asset) => asset.canvas,
        }
    }

    pub fn to_texture(&self) -> Texture {
        let SizeU32 { width, height } = self.canvas();
        let stride = width as usize * 4;
        let mut rgba = vec![0; stride * height as usize];
        match self {
            Self::Asset(asset) => {
                let (x, y) = asset.origin;
                let len = asset.covered.width as usize * 4;
                for row in 0..asset.covered.height as usize {
                    let start =
                        ((y as usize + row) * asset.pixels().width as usize + x as usize) * 4;
                    rgba[row * stride..row * stride + len]
                        .copy_from_slice(&asset.pixels().rgba[start..start + len]);
                }
            }
            Self::Fill(fill) => {
                if fill.padding != [0; 4] {
                    for pixel in rgba.chunks_exact_mut(4) {
                        pixel.copy_from_slice(&fill.padding);
                    }
                }
                let row = fill.rgba.repeat(fill.covered.width as usize);
                for dst in rgba
                    .chunks_exact_mut(stride)
                    .take(fill.covered.height as usize)
                {
                    dst[..row.len()].copy_from_slice(&row);
                }
            }
        }
        Texture {
            width,
            height,
            rgba,
        }
    }

    pub(crate) fn repaint(self, paint: Paint, region: Option<(i64, i64, i64, i64)>) -> Self {
        let canvas = self.canvas();
        let display = self.size();
        let (x, y, x2, y2) = region.unwrap_or((0, 0, i64::MAX, i64::MAX));
        let (_, w) = clip_axis(x, x2, canvas.width);
        let (_, h) = clip_axis(y, y2, canvas.height);
        if w == 0 || h == 0 {
            return self;
        }
        if (w, h) == (canvas.width, canvas.height) {
            let source_file = self.source_file().cloned();
            let color = match (&self, paint) {
                (_, Paint::Color(rgba)) => Some(rgba),
                (Self::Fill(fill), Paint::Alpha(_)) if fill.covered == canvas => {
                    Some(paint.color(fill.rgba))
                }
                _ => None,
            };
            if let Some(rgba) = color {
                return Self::Fill(FrozenFill {
                    canvas,
                    covered: canvas,
                    display,
                    source_file,
                    rgba,
                    padding: [0; 4],
                });
            }
        }
        self.edit_pixels(|texture| paint.apply(texture, region))
    }

    pub fn scaled(
        mut self,
        size: SizeU32,
        linear: bool,
        region: Option<[i32; 4]>,
        profile: scale::ScaleProfile,
    ) -> Self {
        let src = self.canvas();
        if let Self::Fill(fill) = &mut self {
            if !linear && fill.covered == src && region.is_none() {
                fill.canvas = size;
                fill.covered = size;
                fill.display = size;
                return self;
            }
        }
        let full = [0, 0, i64::from(src.width) - 1, i64::from(src.height) - 1];
        let rect = region.map(|r| r.map(i64::from)).unwrap_or(full);
        if src == size && rect == full {
            match &mut self {
                Self::Fill(fill) => fill.display = size,
                Self::Asset(asset) => asset.display = size,
            }
            return self;
        }
        let source = self.to_texture();
        let rgba = if linear {
            scale::bilinear(&source, size, rect, profile)
        } else {
            scale::nearest(&source, size, rect)
        };
        self.scaled_asset(rgba, size)
    }

    pub(crate) fn scaled_hundredths(
        self,
        size: SizeU32,
        region: [i64; 4],
        profile: scale::ScaleProfile,
    ) -> Self {
        let src = self.canvas();
        let full = [
            0,
            0,
            i64::from(src.width) * 100 - 100,
            i64::from(src.height) * 100 - 100,
        ];
        if src == size && region == full {
            return match self {
                Self::Fill(mut fill) => {
                    fill.display = size;
                    Self::Fill(fill)
                }
                Self::Asset(mut asset) => {
                    asset.display = size;
                    Self::Asset(asset)
                }
            };
        }
        let source = self.to_texture();
        let rgba = scale::bilinear_hundredths(&source, size, region, profile);
        self.scaled_asset(rgba, size)
    }

    pub(crate) fn scaled_asset(self, rgba: Vec<u8>, size: SizeU32) -> Self {
        let (key, source_file) = match self {
            Self::Asset(asset) => (asset.key, asset.source_file),
            Self::Fill(fill) => (Rc::default(), fill.source_file),
        };
        Self::Asset(FrozenAsset {
            key,
            source_file,
            storage: PixelStorage::Ready(Rc::new(Texture {
                width: size.width,
                height: size.height,
                rgba,
            })),
            canvas: size,
            origin: (0, 0),
            covered: size,
            display: size,
        })
    }

    pub fn size4(
        self,
        size: SizeU32,
        region: Option<[i32; 4]>,
        profile: scale::ScaleProfile,
    ) -> Option<Self> {
        let full = [
            0,
            0,
            i64::from(self.canvas().width) - 1,
            i64::from(self.canvas().height) - 1,
        ];
        let rect = region.map(|r| r.map(i64::from)).unwrap_or(full);
        let source = self.to_texture();
        let rgba = if rect == full && source.width == size.width && source.height == size.height {
            source.rgba.clone()
        } else {
            scale::size4(&source, size, rect, profile)?
        };
        Some(self.scaled_asset(rgba, size))
    }

    pub fn size4_supersample(&self, size: SizeU32, region: Option<[i32; 4]>) -> Option<Self> {
        let full = [
            0,
            0,
            i64::from(self.canvas().width) - 1,
            i64::from(self.canvas().height) - 1,
        ];
        let rect = region.map(|r| r.map(i64::from)).unwrap_or(full);
        let rgba = scale::size4_supersample(&self.to_texture(), size, rect)?;
        Some(self.clone().scaled_asset(rgba, size))
    }

    pub(crate) fn rotated(self, source: &Self, degrees: i64, reuse: bool) -> Self {
        if degrees % 360 < 0 && !reuse {
            return self.edit_pixels(|target| target.rgba.fill(0xcc));
        }
        self.edit_pixels(|target| {
            let source = source.to_texture();
            rotation::apply(&source, target, degrees);
        })
    }

    pub(crate) fn resized(&self, x: i64, y: i64, x2: i64, y2: i64) -> Option<Self> {
        let (w, h) = (
            i64::from(self.canvas().width),
            i64::from(self.canvas().height),
        );
        let (new_w, new_h) = (w + x + x2, h + y + y2);
        if new_w < 1 || new_h < 1 || new_w > 0x2000 || new_h > 0x2000 {
            return None;
        }
        let source = self.to_texture();
        let mut out = Texture {
            width: new_w as u32,
            height: new_h as u32,
            rgba: vec![128, 128, 128, 0].repeat(new_w as usize * new_h as usize),
        };
        let (sx0, sy0) = ((-x).max(0), (-y).max(0));
        let (dx0, dy0) = (x.max(0), y.max(0));
        let copy_w = (w - sx0).min(new_w - dx0);
        let copy_h = (h - sy0).min(new_h - dy0);
        for row in 0..copy_h.max(0) {
            let si = ((sy0 + row) as usize * w as usize + sx0 as usize) * 4;
            let di = ((dy0 + row) as usize * new_w as usize + dx0 as usize) * 4;
            let count = copy_w.max(0) as usize * 4;
            out.rgba[di..di + count].copy_from_slice(&source.rgba[si..si + count]);
        }
        Some(Self::Asset(FrozenAsset {
            key: Rc::default(),
            source_file: self.source_file().cloned(),
            storage: PixelStorage::Ready(Rc::new(out)),
            canvas: SizeU32 {
                width: new_w as u32,
                height: new_h as u32,
            },
            origin: (0, 0),
            covered: SizeU32 {
                width: new_w as u32,
                height: new_h as u32,
            },
            display: SizeU32 {
                width: new_w as u32,
                height: new_h as u32,
            },
        }))
    }

    pub(crate) fn masked(self, mask: &Self) -> Self {
        debug_assert_eq!(self.canvas(), mask.canvas());
        if let Self::Fill(fill) = mask {
            if fill.covered == fill.canvas {
                return self.repaint(Paint::Alpha(fill.rgba[2]), None);
            }
        }
        self.edit_pixels(|target| {
            let stride = target.width as usize * 4;
            for (y, row) in target.rgba.chunks_exact_mut(stride).enumerate() {
                let mut alphas = row.iter_mut().skip(3).step_by(4);
                match mask {
                    Self::Asset(asset)
                        if asset.covered.width > 0 && y < asset.covered.height as usize =>
                    {
                        let start = ((y + asset.origin.1 as usize) * asset.pixels().width as usize
                            + asset.origin.0 as usize)
                            * 4;
                        let end = start + asset.covered.width as usize * 4;
                        for (blue, alpha) in asset.pixels().rgba[start..end]
                            .iter()
                            .skip(2)
                            .step_by(4)
                            .zip(&mut alphas)
                        {
                            *alpha = *blue;
                        }
                    }
                    Self::Fill(fill) if y < fill.covered.height as usize => {
                        for alpha in alphas.by_ref().take(fill.covered.width as usize) {
                            *alpha = fill.rgba[2];
                        }
                    }
                    _ => {}
                }
                for alpha in alphas {
                    *alpha = match mask {
                        Self::Fill(fill) => fill.padding[2],
                        Self::Asset(_) => 0,
                    };
                }
            }
        })
    }

    pub(crate) fn transform(self, transform: PixelTransform) -> Self {
        match self {
            Self::Fill(mut fill) if fill.covered == fill.canvas => {
                if matches!(transform, PixelTransform::Reverse) {
                    for channel in &mut fill.rgba[..3] {
                        *channel = !*channel;
                    }
                }
                Self::Fill(fill)
            }
            other => other.edit_pixels(|texture| transform.apply(texture)),
        }
    }

    pub(crate) fn edit_pixels(self, edit: impl FnOnce(&mut Texture)) -> Self {
        let canvas = self.canvas();
        let display = self.size();
        let mut asset = match self {
            Self::Asset(asset) if asset.is_full() => asset,
            other => FrozenAsset {
                source_file: other.source_file().cloned(),
                key: match &other {
                    Self::Asset(asset) => Rc::clone(&asset.key),
                    Self::Fill(_) => Rc::default(),
                },
                canvas,
                storage: PixelStorage::Ready(Rc::new(other.to_texture())),
                origin: (0, 0),
                covered: canvas,
                display,
            },
        };
        edit(asset.storage.make_mut());
        Self::Asset(asset)
    }

    pub fn copy_region(self, region: crate::CopyRegion, display: SizeU32) -> Self {
        match self {
            Self::Fill(fill) => Self::Fill(fill.crop(region, display)),
            Self::Asset(mut asset) => {
                let (x, y, x2, y2) = region.resolve(asset.canvas.width, asset.canvas.height);
                let (dx, width) = clip_axis(x, x2, asset.covered.width);
                let (dy, height) = clip_axis(y, y2, asset.covered.height);
                asset.origin.0 += dx;
                asset.origin.1 += dy;
                asset.canvas = display;
                asset.covered = SizeU32 { width, height };
                asset.display = display;
                Self::Asset(asset)
            }
        }
    }

    pub fn pixel(&self, x: i64, y: i64) -> Option<[u8; 4]> {
        let (x, y) = (u32::try_from(x).ok()?, u32::try_from(y).ok()?);
        match self {
            Self::Asset(asset) if x < asset.covered.width && y < asset.covered.height => {
                asset.pixels().pixel(asset.origin.0 + x, asset.origin.1 + y)
            }
            Self::Asset(asset) if x < asset.canvas.width && y < asset.canvas.height => Some([0; 4]),
            Self::Asset(_) => None,
            Self::Fill(fill) if x < fill.covered.width && y < fill.covered.height => {
                Some(fill.rgba)
            }
            Self::Fill(fill) if x < fill.canvas.width && y < fill.canvas.height => {
                Some(fill.padding)
            }
            Self::Fill(_) => None,
        }
    }

    pub fn size(&self) -> SizeU32 {
        match self {
            Self::Fill(fill) => fill.display,
            Self::Asset(asset) => asset.display,
        }
    }
}
