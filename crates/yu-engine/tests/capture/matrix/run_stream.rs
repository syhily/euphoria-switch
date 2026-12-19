use std::sync::Arc;

use yu_engine::capture::GfxCapture;
use yu_format::Codec;
use yu_gfx::CompositorFrame;
use yu_gfx::GfxConfig;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::SizeU32;
use yu_gfx::Viewport;
use yu_model::event::VmEvent;
use yu_model::value::Value;
use yu_render::wgpu::WgpuRenderer;
use yu_vfs::SharedMem;

use crate::arg;
use crate::glyph_helpers::OTHER;
use crate::glyph_helpers::cold_glyph_source;
use crate::matrix::Model;
use crate::matrix::NAMES;
use crate::matrix::Step;
use crate::matrix::Step::BitmapAtlas;
use crate::matrix::Step::BitmapEnd;
use crate::matrix::Step::BitmapTint;
use crate::matrix::Step::CellTint;
use crate::matrix::Step::ColdBitmapAtlas;
use crate::matrix::Step::ColdCellCopy;
use crate::matrix::Step::ColdFullCopy;
use crate::matrix::Step::FreezePicture;
use crate::matrix::Step::Mask;
use crate::matrix::Step::NestedImage;
use crate::matrix::Step::PageClear;
use crate::matrix::Step::Picture;
use crate::matrix::Step::Render;
use crate::matrix::Step::Scale;
use crate::matrix::Step::ScaleTo;
use crate::matrix::Step::TransitionMask;
use crate::matrix::fixtures::bitmap_fixture;
use crate::matrix::fixtures::fixture;
use crate::matrix::runner::Runner;
use crate::matrix::step::Failure;
use crate::matrix::step::check_state;
use crate::matrix::step::compare;
use crate::matrix::step::empty_store;
use crate::matrix::step::send_step_model;

impl Runner {
    pub(super) fn run_stream(
        &mut self,
        size: (usize, usize),
        seed: u64,
        steps: impl IntoIterator<Item = Step>,
        mut render: impl FnMut(&mut Self, &CompositorFrame, &Model, &GfxState) -> Result<(), Failure>,
    ) -> Result<(), (usize, Failure)> {
        let (w, h) = size;
        self.reset_renderers();
        let mut model = Model::new(size, seed);
        model.linear = self.linear;
        let mut config = GfxConfig::new(Viewport::new(w as u32, h as u32));
        if self.linear {
            config.filter.mag = yu_gfx::FilterMode::Linear;
            config.filter.min = yu_gfx::FilterMode::Linear;
        }
        let mut gfx = GfxState::new(self.table.clone(), config);
        let store = self
            .gpu
            .as_ref()
            .map_or_else(|| self.soft.textures(), WgpuRenderer::textures);
        gfx.set_resident_assets(store.resident_assets());
        gfx.set_text_rasterizer(|draw| {
            let glyph = *draw.bytes.first()?;
            let ink = [glyph, 85, 170, 128];
            Some(yu_engine::engine::text_paint(vec![yu_render::core::GlyphPlacement {
                x: draw.x as i32,
                y: draw.y as i32,
                blend: false,
                image: Arc::new(yu_font::GlyphImage {
                    width: 2,
                    height: 2,
                    left: 0,
                    top: 0,
                    advance: 512,
                    rgba: [ink, [0; 4], [32, 64, 96, 255], ink].concat(),
                }),
            }]))
        });
        let mut capture = GfxCapture::new(empty_store(), SharedMem::new(Codec::Cp932));
        for (i, key) in NAMES.iter().enumerate() {
            gfx.set_asset_size(
                key,
                SizeU32 {
                    width: w as u32,
                    height: h as u32,
                },
            );
            self.soft
                .textures_mut()
                .insert_rgba(key, w as u32, h as u32, fixture(w, h, seed, i));
            if let Some(gpu) = &mut self.gpu {
                gpu.textures_mut()
                    .insert_rgba(key, w as u32, h as u32, fixture(w, h, seed, i));
            }
        }
        let mut frame = 1;
        gfx.consume_events(&[VmEvent::FrameStart { frame }]);
        let mut cold = None;
        let mut text_page_seq = 0u64;
        for (n, step) in steps.into_iter().enumerate() {
            model
                .execute(step)
                .unwrap_or_else(|| panic!("illegal test input at {n}: {step:?}"));
            match step {
                ColdBitmapAtlas(color) => {
                    let source = cold_glyph_source(b"cold.png", bitmap_fixture(color).concat());
                    source.connect_glyph_loader(&mut gfx);
                    cold = Some(source);
                }
                Picture { rgb, .. } | NestedImage(_, rgb, ..) => {
                    gfx.set_asset_size(b"glyph", SizeU32 { width: 2, height: 2 });
                    self.publish_bitmap(rgb);
                }
                TransitionMask(color) => {
                    gfx.set_asset_size(b"mask", SizeU32 { width: 2, height: 2 });
                    self.publish_mask(color);
                }
                BitmapAtlas(color) => {
                    cold = None;
                    self.publish_bitmap(color);
                }
                PageClear(i) => {
                    text_page_seq = text_page_seq.wrapping_add(1);
                    gfx.apply_text_frame(&yu_model::text::TextFrame {
                        layer_id: NAMES[i].to_vec(),
                        output_mode: 1,
                        page_clear_seq: text_page_seq,
                        cursor_x: 0,
                        cursor_y: 0,
                        click: false,
                        bytes: Vec::new(),
                        flags: Vec::new(),
                        font: Default::default(),
                        first_step: 0,
                        total_steps: 1,
                        steps: vec![yu_model::text::TextStep::PageClear],
                    });
                }
                BitmapEnd => cold = None,
                CellTint(_, gain) if model.layers[0].is_none() => {
                    let replacement = fixture(w, h, !u64::from(gain), 0);
                    self.soft
                        .textures_mut()
                        .insert_rgba(NAMES[0], w as u32, h as u32, replacement.clone());
                    if let Some(gpu) = &mut self.gpu {
                        gpu.textures_mut()
                            .insert_rgba(NAMES[0], w as u32, h as u32, replacement);
                    }
                }
                _ => {}
            }
            if !matches!(step, PageClear(_)) {
                send_step_model(&mut gfx, &self.table, frame, (w, h), &mut model, step);
            }

            check_state(&gfx).map_err(|err| (n, err))?;
            if matches!(step, FreezePicture(..)) {
                self.publish_bitmap(0x123456);
            }
            if let Some(source) = &cold {
                let mut bridge = source.0.borrow_mut();
                let store = bridge.soft.textures_mut();
                if store.decoded_count() != u64::from(model.pending_bitmap.is_none()) {
                    return Err((n, Failure::Missing(4)));
                }
                if matches!(step, ColdCellCopy(..) | ColdFullCopy(..)) {
                    store.insert_rgba(b"cold", 2, 2, OTHER.repeat(4));
                }
                if let BitmapTint(gain) = step {
                    store.insert_rgba(b"cold", 2, 2, bitmap_fixture(!gain).concat());
                }
            } else if let BitmapTint(gain) = step {
                self.publish_bitmap(!gain);
            }
            if model.tinted {
                let image = capture
                    .capture(&gfx, b"font")
                    .ok()
                    .flatten()
                    .ok_or((n, Failure::Missing(4)))?;
                compare(4, &image.rgba, model.bitmap.as_ref().unwrap().as_flattened()).map_err(|err| (n, err))?;
            } else if matches!(step, BitmapEnd)
                && gfx.layer(&yu_gfx::path::normalize(b"font", None, false).path).is_some()
            {
                return Err((n, Failure::Visibility(4)));
            }
            if let Mask(_, dst) = step {
                let target = gfx
                    .layer(&yu_gfx::path::normalize(NAMES[dst], None, false).path)
                    .ok_or((n, Failure::Missing(dst)))?;
                if target.mask.is_some() || !target.alpha_aware {
                    return Err((n, Failure::MaskBinding(dst)));
                }
            }
            if let Scale(i, (w, h), ..) | ScaleTo(_, i, (w, h), ..) = step {
                for (key, value) in [("SX", w), ("SY", h)] {
                    let result = gfx.query_info(
                        "CGINFO",
                        &[
                            arg(&self.table, "CGINFO", "ID", Value::Str(NAMES[i].to_vec())),
                            arg(&self.table, "CGINFO", key, Value::Int(1)),
                        ],
                    );
                    if result.ok() != Some(Value::Int(value as i64)) {
                        return Err((n, Failure::Missing(i)));
                    }
                }
            }
            if matches!(step, Render) {
                render(self, &gfx.frame(), &model, &gfx).map_err(|err| (n, err))?;
            }
            for (i, expected) in model.layers.iter().enumerate() {
                let layer = gfx.layer(&yu_gfx::path::normalize(NAMES[i], None, false).path);
                if layer.map(|l| (l.visible, i64::from(l.alpha)))
                    != expected.as_ref().map(|_| (model.visible[i], model.alpha[i]))
                {
                    return Err((n, Failure::Visibility(i)));
                }
                let image = capture.capture(&gfx, NAMES[i]).map_err(|_| (n, Failure::Missing(i)))?;
                match (expected, image) {
                    (None, None) => {}
                    (Some(expected), Some(got)) => {
                        let actual = (got.width as usize, got.height as usize);
                        if actual != model.sizes[i] {
                            return Err((n, Failure::Dimensions(i, actual, model.sizes[i])));
                        }
                        compare(i, &got.rgba, expected).map_err(|err| (n, err))?
                    }
                    _ => return Err((n, Failure::Missing(i))),
                }
            }
            if matches!(step, Render) {
                frame += 1;
                gfx.consume_events(&[VmEvent::FrameStart { frame }]);
            }
        }
        Ok(())
    }
}
