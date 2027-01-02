mod ymv;

use std::rc::Rc;

use crate::frame::Clear;
use crate::frame::ColorSpace;
use crate::frame::CompositorFrame;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::layer::MovieInfo;
use crate::layer::MovieOverlay;
use crate::layer::SizeU32;
use crate::layer::SubtitleOverlay;
use crate::layer::TextureRef;
use crate::op::Op;
use crate::pass::Pass;
use crate::pass::PassTarget;
use crate::state::GfxState;

impl GfxState {
    pub fn set_movie_meta(&mut self, key: &[u8], info: MovieInfo) {
        self.windows_state.invalidate_frame();
        self.assets.movie_metas.insert(key.to_vec(), info);
    }

    pub fn set_movie_overlay(&mut self, overlay: Option<MovieOverlay>) {
        if self.assets.movie_overlay == overlay {
            return;
        }

        self.assets.movie_overlay = overlay;
        self.windows_state.invalidate_frame();
    }

    pub fn set_subtitle_overlay(&mut self, overlay: Option<SubtitleOverlay>) {
        if self.assets.subtitle_overlay == overlay {
            return;
        }
        self.assets.subtitle_overlay = overlay;
        self.windows_state.invalidate_frame();
    }

    pub(crate) fn subtitle_layer_arc(overlay: &SubtitleOverlay) -> Rc<Layer> {
        Rc::new(Layer {
            id: LayerId::new(b":/SUBTITLE"),
            z: i64::MAX,
            kind: LayerKind::Image {
                size: Some(SizeU32 {
                    width: overlay.rect.width.max(1) as u32,
                    height: overlay.rect.height.max(1) as u32,
                }),
            },
            texture: TextureRef::Asset(std::sync::Arc::from(overlay.asset.as_slice())),
            alpha_aware: true,
            transform: crate::layer::Transform {
                x: overlay.rect.x as f64,
                y: overlay.rect.y as f64,
                affine: Default::default(),
            },
            ..Default::default()
        })
    }

    pub(crate) fn movie_layer_arc(overlay: &MovieOverlay) -> Rc<Layer> {
        Rc::new(Layer {
            id: LayerId::new(b":/MOVIE"),
            kind: LayerKind::Image {
                size: Some(SizeU32 {
                    width: overlay.rect.width.max(1) as u32,
                    height: overlay.rect.height.max(1) as u32,
                }),
            },
            texture: TextureRef::Asset(std::sync::Arc::from(overlay.asset.as_slice())),
            transform: crate::layer::Transform {
                x: overlay.rect.x as f64,
                y: overlay.rect.y as f64,
                affine: Default::default(),
            },
            ..Default::default()
        })
    }

    pub(crate) fn movie_only_frame(&self, overlay: &MovieOverlay) -> CompositorFrame {
        let mut f = CompositorFrame::new(self.frame, self.config.viewport);
        f.clear = Clear::default_black();
        f.filter = self.config.filter;
        f.image_probe_order.clone_from(&self.config.image_probe_order);
        f.color_space = ColorSpace::GammaEncodedSrgb8;
        let layer = Self::movie_layer_arc(overlay);
        f.layers.push(Rc::clone(&layer));
        let mut pass = Pass::new(PassTarget::Screen);
        pass.ops.push(Op::Layer(layer));

        if let Some(sub) = &self.assets.subtitle_overlay {
            let sub_layer = Self::subtitle_layer_arc(sub);
            f.layers.push(Rc::clone(&sub_layer));
            pass.ops.push(Op::Layer(sub_layer));
        }
        f.passes.push(pass);
        f
    }
}
