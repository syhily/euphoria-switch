use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::FrozenSurface;
use yu_gfx::Pixels;
use yu_gfx::SurfaceCommand;
use yu_gfx::surface::Paint;
use yu_gfx::surface::command::SurfaceOp;
use yu_gfx::surface::session::GpuSurface;
use yu_gfx::surface::session::SurfaceInput;
use yu_gfx::surface::session::SurfaceOutcome;

use crate::wgpu::surface_sink::RectPaint;
use crate::wgpu::surface_sink::WgpuSurfaceSink;
use crate::wgpu::surface_sink::ops::frame::shared_composite_crop;
use crate::wgpu::surface_sink::ops::scale::TransformPass;
use crate::wgpu::surface_sink::ops::scale::transform_passes;
use crate::wgpu::surface_sink::ops::transition::TransitionArgs;
use crate::wgpu::surface_sink::ops::transition::TransitionRequest;

impl WgpuSurfaceSink {
    pub(crate) fn source_pixels(&self, surface: &Rc<FrozenSurface>) -> Result<Option<Pixels>, Diag> {
        if self.shared.borrow().resident(surface) {
            return Ok(None);
        }
        surface.read_pixels(yu_gfx::HoldKind::Readback).map(Some)
    }

    pub(crate) fn scale(
        &mut self,
        source: &Rc<FrozenSurface>,
        dst: yu_gfx::SizeU32,
        (left, top, right, bottom): (i64, i64, i64, i64),
        linear: bool,
        hundredths: bool,
    ) -> SurfaceOutcome {
        if dst.width == 0 || dst.height == 0 || right < left || bottom < top {
            return SurfaceOutcome::Cpu;
        }
        let (dw, dh) = (dst.width, dst.height);
        let axes: Vec<i32> = if linear {
            let (l, t, r, b) = if hundredths {
                (left, top, right, bottom)
            } else {
                (left * 100, top * 100, right * 100, bottom * 100)
            };
            let mut axes = Vec::with_capacity((dw + dh) as usize * 2);
            for col in 0..dw {
                let (ix, fx) = yu_gfx::surface::scale::axis(l, r, dw, col);
                axes.extend_from_slice(&[ix as i32, fx as i32]);
            }
            for row in 0..dh {
                let (iy, fy) = yu_gfx::surface::scale::axis(t, b, dh, row);
                axes.extend_from_slice(&[iy as i32, fy as i32]);
            }
            axes
        } else {
            let width = (right - left + 1).max(1);
            let height = (bottom - top + 1).max(1);
            let step_x = (width << 16) / i64::from(dw);
            let step_y = (height << 16) / i64::from(dh);
            let mut axes = Vec::with_capacity((dw + dh) as usize * 2);
            for col in 0..dw {
                axes.extend_from_slice(&[(left + ((i64::from(col) * step_x) >> 16)) as i32, 0]);
            }
            for row in 0..dh {
                axes.extend_from_slice(&[(top + ((i64::from(row) * step_y) >> 16)) as i32, 0]);
            }
            axes
        };
        let map_mode = if linear { 2 } else { 1 };
        let Ok(pixels) = self.source_pixels(source) else {
            return SurfaceOutcome::Cpu;
        };
        match self.shared.borrow_mut().resample(
            source,
            pixels.as_ref().map(|pixels| pixels.get()),
            dst,
            map_mode,
            &axes,
        ) {
            Ok(outcome) => SurfaceOutcome::Gpu(outcome),
            Err(diag) => {
                log::warn!(target: "yu-render", "[surface-sink] scale falls back to the cpu kernel: {diag}");
                SurfaceOutcome::Cpu
            }
        }
    }

    pub(crate) fn transform(&mut self, source: &Rc<FrozenSurface>, passes: Vec<TransformPass>) -> SurfaceOutcome {
        let Ok(pixels) = self.source_pixels(source) else {
            return SurfaceOutcome::Cpu;
        };
        match self
            .shared
            .borrow_mut()
            .transform(source, pixels.as_ref().map(|pixels| pixels.get()), &passes)
        {
            Ok(outcome) => SurfaceOutcome::Gpu(outcome),
            Err(diag) => {
                log::warn!(target: "yu-render", "[surface-sink] transform falls back to the cpu kernel: {diag}");
                SurfaceOutcome::Cpu
            }
        }
    }

    pub(crate) fn transition(&mut self, input: &[SurfaceInput], args: TransitionArgs) -> SurfaceOutcome {
        let [
            SurfaceInput::Surface(base),
            SurfaceInput::Surface(from),
            SurfaceInput::Surface(to),
            rest @ ..,
        ] = input
        else {
            return SurfaceOutcome::Cpu;
        };
        let (anchored, dx, dy, blend, blend2) = (args.anchored, args.dx, args.dy, args.blend, args.blend2);
        let mask = match (args.masked, rest) {
            (true, [SurfaceInput::Surface(mask), ..]) => Some(mask),
            (false, []) => None,
            _ => return SurfaceOutcome::Cpu,
        };
        let (Ok(base_pixels), Ok(from_pixels), Ok(to_pixels)) = (
            self.source_pixels(base),
            self.source_pixels(from),
            self.source_pixels(to),
        ) else {
            return SurfaceOutcome::Cpu;
        };
        let mask_pixels = match mask {
            Some(mask) => match self.source_pixels(mask) {
                Ok(pixels) => Some((Rc::clone(mask), pixels)),
                Err(_) => return SurfaceOutcome::Cpu,
            },
            None => None,
        };
        match self.shared.borrow_mut().transition(TransitionRequest {
            base,
            base_pixels: base_pixels.as_ref().map(|pixels| pixels.get()),
            from,
            from_pixels: from_pixels.as_ref().map(|pixels| pixels.get()),
            to,
            to_pixels: to_pixels.as_ref().map(|pixels| pixels.get()),
            mask: mask_pixels
                .as_ref()
                .map(|(surface, pixels)| (surface, pixels.as_ref().map(|pixels| pixels.get()))),
            anchored,
            dx,
            dy,
            blend,
            blend2,
        }) {
            Ok(outcome) => SurfaceOutcome::Gpu(outcome),
            Err(diag) => {
                log::warn!(target: "yu-render", "[surface-sink] transition falls back to the cpu kernel: {diag}");
                SurfaceOutcome::Cpu
            }
        }
    }

    pub(crate) fn compose_frame(
        &mut self,
        frame: &yu_gfx::CompositorFrame,
        target: &yu_gfx::pass::PassTarget,
        fallback: &[SurfaceInput],
        region: yu_gfx::CopyRegion,
        display: yu_gfx::SizeU32,
    ) -> SurfaceOutcome {
        let mut shared = self.shared.borrow_mut();
        let composed = match shared.compose_frame(frame, target) {
            Ok(texture) => Some(texture),
            Err(diag) => {
                log::warn!(target: "yu-render", "[surface-sink] frame falls back to the composite: {diag}");
                None
            }
        };
        if let Some(composed) = composed {
            let size = yu_gfx::SizeU32 {
                width: composed.width,
                height: composed.height,
            };
            let composed = shared.stage_composed(composed, size);
            return match shared.copy_crop(&composed, None, region, display) {
                Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                Err(diag) => {
                    log::warn!(target: "yu-render", "[surface-sink] frame crop falls back to the cpu kernel: {diag}");
                    SurfaceOutcome::Cpu
                }
            };
        }
        let Some(SurfaceInput::Surface(cpu)) = fallback.first() else {
            return SurfaceOutcome::Cpu;
        };
        if let FrozenSurface::Asset(asset) = cpu.as_ref()
            && let Some(spec) = asset.unmaterialized_composite_plan()
        {
            return shared_composite_crop(&mut shared, &spec, region, display);
        }
        SurfaceOutcome::Cpu
    }

    pub(crate) fn execute_on_gpu(&mut self, command: &SurfaceCommand, input: &[SurfaceInput]) -> SurfaceOutcome {
        let Some(SurfaceInput::Surface(source)) = input.first() else {
            return SurfaceOutcome::Cpu;
        };
        let (paint, region, alpha_rule) = match &command.op {
            SurfaceOp::Repaint { paint, region } => (*paint, region.unwrap_or((0, 0, i64::MAX, i64::MAX)), None),
            SurfaceOp::Filter {
                region: Some(region),
                op,
            } => {
                let Some((rule, set)) = RectPaint::of(op) else {
                    return SurfaceOutcome::Cpu;
                };
                let [b, g, r, a] = (set as u32).to_le_bytes();
                let paint = match rule {
                    RectPaint::Opaque => Paint::Color([r, g, b, 255]),
                    RectPaint::Alpha => Paint::Alpha(b),
                    RectPaint::Color => Paint::Color([r, g, b, a]),
                };
                (paint, *region, Some((rule, set)))
            }
            SurfaceOp::Copy { region, display } => {
                if let FrozenSurface::Asset(asset) = source.as_ref()
                    && let Some(spec) = asset.unmaterialized_composite_plan()
                {
                    return shared_composite_crop(&mut self.shared.borrow_mut(), &spec, *region, *display);
                }
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self.shared.borrow_mut().copy_crop(
                    source,
                    pixels.as_ref().map(|pixels| pixels.get()),
                    *region,
                    *display,
                ) {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] copy falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Text(draw) => {
                let canvas = source.canvas();
                if canvas.width == 0 || canvas.height == 0 {
                    return SurfaceOutcome::Cpu;
                }
                let placements = match self.shared.borrow().text_placements(draw, canvas) {
                    Ok(placements) => placements,
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] text falls back to the cpu kernel: {diag}");
                        return SurfaceOutcome::Cpu;
                    }
                };
                if placements.is_empty() {
                    let mut shared = self.shared.borrow_mut();
                    shared.stats.executed = shared.stats.executed.saturating_add(1);
                    drop(shared);
                    return SurfaceOutcome::Gpu(GpuSurface {
                        surface: Rc::clone(source),
                        alpha_aware: None,
                    });
                }
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self.shared.borrow_mut().queue_text(
                    source,
                    pixels.as_ref().map(|pixels| pixels.get()),
                    placements,
                ) {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] text falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Meido(gain) => {
                return self.transform(source, vec![([3, *gain as i32, 0, 0], [0.0; 4], [0; 4])]);
            }
            SurfaceOp::Filter { region: None, op } => {
                let Some(passes) = transform_passes(op) else {
                    return SurfaceOutcome::Cpu;
                };
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self.shared.borrow_mut().transform(
                    source,
                    pixels.as_ref().map(|pixels| pixels.get()),
                    &passes,
                ) {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] filter falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Size4 {
                size,
                region,
                supersample,
            } => {
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self.shared.borrow_mut().size4(
                    source,
                    pixels.as_ref().map(|pixels| pixels.get()),
                    *size,
                    *region,
                    *supersample,
                ) {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] size4 falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Rotation { degrees, .. } if degrees % 360 >= 0 => {
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self.shared.borrow_mut().rotate(
                    source,
                    pixels.as_ref().map(|pixels| pixels.get()),
                    *degrees,
                ) {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] rotation falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Transform(transform) => {
                let mode = match transform {
                    yu_gfx::surface::PixelTransform::Reverse => 0,
                    yu_gfx::surface::PixelTransform::Horizontal => 1,
                    yu_gfx::surface::PixelTransform::Vertical => 2,
                };
                return self.transform(source, vec![([mode, 0, 0, 0], [0.0; 4], [0; 4])]);
            }
            SurfaceOp::Rotation { degrees, reuse } if degrees % 360 < 0 && !reuse => {
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self.shared.borrow_mut().fill(
                    source,
                    pixels.as_ref().map(|pixels| pixels.get()),
                    [0xcc; 4],
                ) {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] rotation falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Resize { x, y, x2, y2 } => {
                let Ok(pixels) = self.source_pixels(source) else {
                    return SurfaceOutcome::Cpu;
                };
                return match self.shared.borrow_mut().resize(
                    source,
                    pixels.as_ref().map(|pixels| pixels.get()),
                    (*x, *y, *x2, *y2),
                ) {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] resize falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::Transition {
                masked,
                dx,
                dy,
                blend,
                blend2,
            } => {
                return self.transition(
                    input,
                    TransitionArgs {
                        masked: *masked,
                        anchored: *masked || *dx != 0 || *dy != 0,
                        dx: *dx,
                        dy: *dy,
                        blend: *blend,
                        blend2: blend2.unwrap_or(0),
                    },
                );
            }
            SurfaceOp::Merge(blend) => {
                let [SurfaceInput::Surface(_), SurfaceInput::Surface(upper)] = input else {
                    return SurfaceOutcome::Cpu;
                };
                let (Ok(source_pixels), Ok(upper_pixels)) = (self.source_pixels(source), self.source_pixels(upper))
                else {
                    return SurfaceOutcome::Cpu;
                };
                return match self.shared.borrow_mut().merge(
                    source,
                    source_pixels.as_ref().map(|pixels| pixels.get()),
                    upper,
                    upper_pixels.as_ref().map(|pixels| pixels.get()),
                    *blend,
                ) {
                    Ok(outcome) => SurfaceOutcome::Gpu(outcome),
                    Err(diag) => {
                        log::warn!(target: "yu-render", "[surface-sink] merge falls back to the cpu kernel: {diag}");
                        SurfaceOutcome::Cpu
                    }
                };
            }
            SurfaceOp::ScaleHundredths { size, region } => {
                return self.scale(source, *size, (region[0], region[1], region[2], region[3]), true, true);
            }
            SurfaceOp::Scale { size, linear, region } => {
                let (left, top, right, bottom) = region.map_or_else(
                    || {
                        let canvas = source.canvas();
                        (0, 0, i64::from(canvas.width) - 1, i64::from(canvas.height) - 1)
                    },
                    |r| (i64::from(r[0]), i64::from(r[1]), i64::from(r[2]), i64::from(r[3])),
                );
                return self.scale(source, *size, (left, top, right, bottom), *linear, false);
            }
            _ => return SurfaceOutcome::Cpu,
        };
        let canvas = source.canvas();
        let covers_whole = region.0 <= 0
            && region.1 <= 0
            && region.2 >= i64::from(canvas.width) - 1
            && region.3 >= i64::from(canvas.height) - 1
            && region.2 >= region.0
            && region.3 >= region.1;
        let alpha_aware = alpha_rule.and_then(|(rule, set)| rule.alpha_aware(set, covers_whole));
        let Ok(pixels) = self.source_pixels(source) else {
            return SurfaceOutcome::Cpu;
        };
        match self.shared.borrow_mut().paint(
            source,
            pixels.as_ref().map(|pixels| pixels.get()),
            paint,
            region,
            alpha_aware,
        ) {
            Ok(outcome) => SurfaceOutcome::Gpu(outcome),
            Err(diag) => {
                log::warn!(target: "yu-render", "[surface-sink] paint falls back to the cpu kernel: {diag}");
                SurfaceOutcome::Cpu
            }
        }
    }
}
