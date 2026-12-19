use std::rc::Rc;

mod ymv;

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
        self.invalidate_frame();
        self.movie_metas.insert(key.to_vec(), info);
    }

    pub fn movie_meta(&self, key: &[u8]) -> Option<MovieInfo> {
        self.movie_metas.get(key).copied()
    }

    pub fn set_movie_overlay(&mut self, overlay: Option<MovieOverlay>) {
        if self.movie_overlay == overlay {
            return;
        }

        let leaving_movie = self.movie_overlay.is_some() && overlay.is_none();
        self.movie_overlay = overlay;
        if leaving_movie {
            self.baked_copies.borrow_mut().clear();
        }
        self.invalidate_frame();
    }

    pub fn movie_overlay(&self) -> Option<&MovieOverlay> {
        self.movie_overlay.as_ref()
    }

    pub fn set_subtitle_overlay(&mut self, overlay: Option<SubtitleOverlay>) {
        if self.subtitle_overlay == overlay {
            return;
        }
        self.subtitle_overlay = overlay;
        self.invalidate_frame();
    }

    pub fn subtitle_overlay(&self) -> Option<&SubtitleOverlay> {
        self.subtitle_overlay.as_ref()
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
            texture: TextureRef::Asset(overlay.asset.clone()),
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
        f.dx_mode = self.config.dx_mode;
        f.filter = self.config.filter;
        f.image_probe_order.clone_from(&self.config.image_probe_order);
        f.color_space = ColorSpace::GammaEncodedSrgb8;
        let layer = Rc::new(Layer {
            id: LayerId::new(b":/MOVIE"),
            kind: LayerKind::Image {
                size: Some(SizeU32 {
                    width: overlay.rect.width.max(1) as u32,
                    height: overlay.rect.height.max(1) as u32,
                }),
            },
            texture: TextureRef::Asset(overlay.asset.clone()),
            transform: crate::layer::Transform {
                x: overlay.rect.x as f64,
                y: overlay.rect.y as f64,
                affine: Default::default(),
            },
            ..Default::default()
        });
        f.layers.push(Rc::clone(&layer));
        let mut pass = Pass::new(PassTarget::Screen);
        pass.ops.push(Op::Layer(layer));

        if let Some(sub) = &self.subtitle_overlay {
            let sub_layer = Self::subtitle_layer_arc(sub);
            f.layers.push(Rc::clone(&sub_layer));
            pass.ops.push(Op::Layer(sub_layer));
        }
        f.passes.push(pass);
        f
    }
}
