use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use crate::error::FrameDiag;
use crate::frame::Clear;
use crate::frame::ColorSpace;
use crate::frame::ScreenSnapshot;
use crate::frame::TextureFilter;
use crate::frame::Viewport;
use crate::frame::WindowState;
use crate::frame::default_probe_order;
use crate::frame::layers_same;
use crate::frame::passes_same;
use crate::frame::snapshots_same;
use crate::layer::ImageFormat;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::pass::Pass;
use crate::text::TextDraw;
use crate::text::TextLayoutFrame;
use crate::text::TextRun;

#[derive(Clone, Debug, PartialEq)]
pub struct CompositorFrame {
    pub frame: u64,
    pub viewport: Viewport,

    pub dx_mode: u32,
    pub clear: Clear,
    pub color_space: ColorSpace,
    pub filter: TextureFilter,

    pub image_probe_order: Vec<ImageFormat>,

    pub windows: Vec<WindowState>,

    pub layers: Vec<Rc<Layer>>,

    pub active_layers: Option<Vec<Rc<Layer>>>,

    pub passes: Vec<Pass>,

    pub image_prefixes: BTreeMap<LayerId, u64>,

    pub text: Vec<TextRun>,

    pub text_layout: Option<TextLayoutFrame>,

    pub text_draws: std::sync::Arc<[TextDraw]>,

    pub text_revisions: BTreeMap<LayerId, u64>,

    pub diagnostics: Vec<FrameDiag>,

    pub frozen_pixels: BTreeMap<crate::layer::CopyId, crate::FrozenSurface>,
    pub screen_snapshots: BTreeMap<crate::layer::CopyId, Rc<ScreenSnapshot>>,
}

impl CompositorFrame {
    pub fn same_output(&self, other: &Self) -> bool {
        self.viewport == other.viewport
            && self.dx_mode == other.dx_mode
            && self.clear == other.clear
            && self.color_space == other.color_space
            && self.filter == other.filter
            && self.image_probe_order == other.image_probe_order
            && self.windows == other.windows
            && layers_same(&self.layers, &other.layers)
            && match (&self.active_layers, &other.active_layers) {
                (Some(a), Some(b)) => layers_same(a, b),
                (None, None) => true,
                _ => false,
            }
            && passes_same(&self.passes, &other.passes)
            && self.image_prefixes == other.image_prefixes
            && self.text == other.text
            && self.text_layout == other.text_layout
            && (Arc::ptr_eq(&self.text_draws, &other.text_draws) || self.text_draws == other.text_draws)
            && self.text_revisions == other.text_revisions
            && self.frozen_pixels == other.frozen_pixels
            && snapshots_same(&self.screen_snapshots, &other.screen_snapshots)
    }
}

impl CompositorFrame {
    pub fn new(frame: u64, viewport: Viewport) -> Self {
        Self {
            frame,
            viewport,
            dx_mode: 0,
            clear: Clear::default_black(),
            color_space: ColorSpace::GammaEncodedSrgb8,
            filter: TextureFilter::unknown(),
            image_probe_order: default_probe_order(),
            windows: Vec::new(),
            layers: Vec::new(),
            active_layers: None,
            passes: Vec::new(),
            image_prefixes: BTreeMap::new(),
            text: Vec::new(),
            text_layout: None,
            text_draws: std::sync::Arc::from(Vec::new()),
            text_revisions: BTreeMap::new(),
            diagnostics: Vec::new(),
            frozen_pixels: BTreeMap::new(),
            screen_snapshots: BTreeMap::new(),
        }
    }
}
