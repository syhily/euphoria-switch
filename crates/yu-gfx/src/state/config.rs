use yu_format::text::DisplayConfig;

use crate::frame::Clear;
use crate::frame::TextureFilter;
use crate::frame::Viewport;
use crate::layer::ImageFormat;
use crate::layer::LayerId;
#[derive(Clone, Debug)]
pub struct GfxConfig {
    pub viewport: Viewport,
    pub clear: Clear,
    pub filter: TextureFilter,

    pub image_probe_order: Vec<ImageFormat>,

    pub dx_mode: u32,

    pub main_layer_set: LayerId,

    pub display: DisplayConfig,

    pub button_number_info: bool,

    pub scale_profile: crate::ScaleProfile,

    pub compact_image_log: bool,

    pub window_title: Vec<u8>,
}

impl GfxConfig {
    pub fn new(viewport: Viewport) -> Self {
        Self {
            viewport,
            clear: Clear::default_black(),
            filter: TextureFilter::unknown(),

            image_probe_order: Vec::new(),
            dx_mode: 0,
            main_layer_set: LayerId::new(b":/W0".to_vec()),
            display: DisplayConfig::default(),
            button_number_info: false,
            scale_profile: crate::ScaleProfile::default(),
            compact_image_log: false,
            window_title: Vec::new(),
        }
    }

    pub fn with_display(mut self, display: DisplayConfig) -> Self {
        self.display = display;
        self
    }

    pub fn with_image_probe_order(mut self, order: Vec<ImageFormat>) -> Self {
        self.image_probe_order = order;
        self
    }

    pub fn with_button_number_info(mut self, enabled: bool) -> Self {
        self.button_number_info = enabled;
        self
    }

    pub fn with_scale_profile(mut self, profile: crate::ScaleProfile) -> Self {
        self.scale_profile = profile;
        self
    }

    pub fn with_compact_image_log(mut self, enabled: bool) -> Self {
        self.compact_image_log = enabled;
        self
    }

    pub fn with_dx_mode(mut self, dx_mode: u32) -> Self {
        self.dx_mode = dx_mode;
        self
    }
}
