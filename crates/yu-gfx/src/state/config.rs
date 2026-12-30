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
    pub main_layer_set: LayerId,
    pub button_number_info: bool,
    pub scale_profile: crate::ScaleProfile,
    pub compact_image_log: bool,
    pub window_title: Vec<u8>,
    pub catch_up: crate::state::catch_up::CatchUpBudget,
}

impl GfxConfig {
    pub fn new(viewport: Viewport) -> Self {
        Self {
            viewport,
            clear: Clear::default_black(),
            filter: TextureFilter::unknown(),
            image_probe_order: Vec::new(),
            main_layer_set: LayerId::new(b":/W0"),
            button_number_info: false,
            scale_profile: crate::ScaleProfile::default(),
            compact_image_log: false,
            window_title: Vec::new(),
            catch_up: crate::state::catch_up::CatchUpBudget::default(),
        }
    }

    pub fn with_button_number_info(mut self, enabled: bool) -> Self {
        self.button_number_info = enabled;
        self
    }
}
