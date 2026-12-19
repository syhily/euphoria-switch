use std::rc::Rc;

use crate::SizeU32;
use crate::surface::FrozenAsset;
use crate::surface::PixelStorage;
use crate::surface::Texture;
use crate::surface::frozen::FrozenSurface;

impl FrozenSurface {
    pub fn scaled(
        mut self,
        size: SizeU32,
        linear: bool,
        region: Option<[i32; 4]>,
        profile: crate::surface::scale::ScaleProfile,
    ) -> Self {
        let src = self.canvas();
        if let Self::Fill(fill) = &mut self
            && !linear
            && fill.covered == src
            && region.is_none()
        {
            fill.canvas = size;
            fill.covered = size;
            fill.display = size;
            return self;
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
            crate::surface::scale::bilinear(&source, size, rect, profile)
        } else {
            crate::surface::scale::nearest(&source, size, rect)
        };
        self.scaled_asset(rgba, size)
    }

    pub(crate) fn scaled_hundredths(
        self,
        size: SizeU32,
        region: [i64; 4],
        profile: crate::surface::scale::ScaleProfile,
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
        let rgba = crate::surface::scale::bilinear_hundredths(&source, size, region, profile);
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
        profile: crate::surface::scale::ScaleProfile,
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
            crate::surface::scale::size4(&source, size, rect, profile)?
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
        let rgba = crate::surface::scale::size4_supersample(&self.to_texture(), size, rect)?;
        Some(self.clone().scaled_asset(rgba, size))
    }
}
