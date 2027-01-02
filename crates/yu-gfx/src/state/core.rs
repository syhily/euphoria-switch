use std::rc::Rc;

use yu_model::value::Value;

use crate::error;
use crate::frame::Clear;
use crate::frame::TextureFilter;
use crate::frame::Viewport;
use crate::layer::ImageFormat;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::state::assets_state::Assets;
use crate::state::catch_up_state::CatchUpState;
use crate::state::chrome::Chrome;
use crate::state::diagnostics::Diagnostics;
use crate::state::layer_tree::LayerTree;
use crate::state::pointer_state::PointerState;
use crate::state::query::viewport_to_size;
use crate::state::script_meta::ScriptMeta;
use crate::state::surface_registry::SurfaceRegistry;
use crate::state::text_runtime::TextRuntime;
use crate::state::windows_state::WindowsState;

pub struct GfxState {
    pub config: GfxConfig,

    pub(super) frame: u64,

    pub windows_state: WindowsState,

    pub pointer_state: PointerState,

    pub chrome: Chrome,

    pub text: TextRuntime,

    pub script: ScriptMeta,

    pub assets: Assets,

    pub tree: LayerTree,

    pub surfaces: SurfaceRegistry,

    pub diag: Diagnostics,

    pub catch_up: CatchUpState,
}

impl GfxState {
    pub fn set_viewport(&mut self, viewport: Viewport) {
        self.windows_state.invalidate_frame();
        self.config.viewport = viewport;
        if let Some(w0) = self.tree.nodes.get_mut(&Self::w0()) {
            Rc::make_mut(&mut w0.layer).kind = LayerKind::Group {
                size: Some(viewport_to_size(viewport)),
            };
        }
    }
    pub fn set_filter(&mut self, filter: TextureFilter) {
        self.windows_state.invalidate_frame();
        self.config.filter = filter;
    }

    pub(super) fn arg_slot_missing(&mut self, command: &str, slot: u8) {
        self.push_diag(
            command,
            error::unimplemented(
                error::code::ARG_MISSING,
                format!("slot {slot} is not in `{command}`'s ysc argument table"),
            ),
        );
    }
    pub(super) fn arg_type(&mut self, command: &str, name: &str, expected: &str, value: &Value) {
        self.push_diag(
            command,
            error::recoverable(
                error::code::ARG_TYPE,
                format!("argument `{name}` expects {expected}, got {}", value.type_name()),
            ),
        );
    }
}

#[derive(Clone, Debug)]
pub struct GfxConfig {
    pub viewport: Viewport,
    pub clear: Clear,
    pub filter: TextureFilter,
    pub image_probe_order: Vec<ImageFormat>,
    pub main_layer_set: LayerId,
    pub button_number_info: bool,
    pub scale_profile: crate::ScaleProfile,
    pub window_title: Vec<u8>,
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
            window_title: Vec::new(),
        }
    }

    pub fn with_button_number_info(mut self, enabled: bool) -> Self {
        self.button_number_info = enabled;
        self
    }
}
