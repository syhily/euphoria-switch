#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageAction {
    RectPaint,
    RectPaint2,
    RectPaint3,
    Text,
    SizeNearest,
    SizeBilinear,
    SizeBox,
    SizeSupersample,
    Rotation,
    Resize,
    Trim,
    Merge,
    Merge2,

    Reverse,

    Horizontal,

    Vertical,
    Other(&'static str),
}

impl ImageAction {
    pub fn name(&self) -> &str {
        match self {
            Self::RectPaint => "rectpaint",
            Self::RectPaint2 => "rectpaint2",
            Self::RectPaint3 => "rectpaint3",
            Self::Text => "text",
            Self::SizeNearest => "size",
            Self::SizeBilinear => "size2",
            Self::SizeBox => "size4",
            Self::SizeSupersample => "size4supersample",
            Self::Rotation => "rotation",
            Self::Resize => "resize",
            Self::Trim => "trim",
            Self::Merge => "merge",
            Self::Merge2 => "merge2",
            Self::Reverse => "reverse",
            Self::Horizontal => "horizontal",
            Self::Vertical => "vertical",
            Self::Other(s) => s,
        }
    }

    pub fn is_scale(&self) -> bool {
        matches!(
            self,
            Self::SizeNearest
                | Self::SizeBilinear
                | Self::SizeBox
                | Self::SizeSupersample
                | Self::Other("size3" | "size5")
        )
    }

    pub fn is_resize(&self) -> bool {
        matches!(self, Self::Resize)
    }

    pub fn is_trim(&self) -> bool {
        matches!(self, Self::Trim)
    }

    pub fn is_meido(&self) -> bool {
        matches!(self, Self::Other("meido"))
    }

    #[must_use]
    pub fn is_color_filter(&self) -> bool {
        matches!(self, Self::Other("meido" | "saido" | "akarusa" | "mono" | "sepia"))
    }

    pub fn is_in_place_filter(&self) -> bool {
        if matches!(self, Self::Rotation | Self::Resize | Self::Trim) {
            return true;
        }
        matches!(
            self,
            Self::Other(
                "meido"
                    | "saido"
                    | "akarusa"
                    | "mono"
                    | "sepia"
                    | "mosaic"
                    | "blur"
                    | "blur2"
                    | "blur3"
                    | "blur4"
                    | "blur5"
                    | "blur6"
                    | "diffusion"
                    | "whirlpool"
                    | "raster"
                    | "raster1"
                    | "raster2"
                    | "raster3"
                    | "rotation2"
            )
        )
    }

    pub fn is_layer_composite(&self) -> bool {
        matches!(
            self,
            Self::Merge | Self::Merge2 | Self::Other("xor" | "and" | "mask_alpha")
        )
    }

    pub fn changes_extent(&self) -> bool {
        self.is_resize() || self.is_trim()
    }

    #[must_use]
    pub fn reads_source_pixels(&self) -> bool {
        !matches!(self, Self::RectPaint | Self::RectPaint2 | Self::RectPaint3)
    }

    pub fn is_bilinear_scale(&self) -> bool {
        matches!(
            self,
            Self::SizeBilinear | Self::SizeBox | Self::SizeSupersample | Self::Other("size3" | "size5")
        )
    }
}
