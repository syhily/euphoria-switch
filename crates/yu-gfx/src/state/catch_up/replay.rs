use std::rc::Rc;

use rustc_hash::FxHashMap;

use crate::CopySource;
use crate::FrozenFill;
use crate::FrozenSurface;
use crate::ImageAction;
use crate::Layer;
use crate::LayerId;
use crate::SizeU32;
use crate::TextureRef;
use crate::layer::EngineValue;
use crate::op::ImageOp;
use crate::op::OpStatus;
use crate::state::GfxState;
use crate::state::catch_up::CatchUpBudget;
use crate::state::catch_up::FallbackReason;
use crate::state::cgact::exact_cgact_filter_op;
use crate::surface::merge::Blend;

type ReplayResult<T> = Result<T, FallbackReason>;

const NO_KERNEL_ACTIONS: [&str; 11] = [
    "transition",
    "transition2",
    "xor",
    "and",
    "diffusion",
    "whirlpool",
    "rotation2",
    "blur5",
    "blur6",
    "size3",
    "size5",
];

pub(super) struct Replay<'a> {
    state: &'a GfxState,
    budget: CatchUpBudget,
    memo: FxHashMap<(LayerId, Option<u64>), Rc<FrozenSurface>>,
    pixel_ops: u64,
}

impl<'a> Replay<'a> {
    pub(super) fn new(state: &'a GfxState, budget: CatchUpBudget) -> Self {
        Self {
            state,
            budget,
            memo: FxHashMap::default(),
            pixel_ops: 0,
        }
    }

    pub(super) fn pixel_ops(&self) -> u64 {
        self.pixel_ops
    }

    pub(super) fn pixels(&mut self, id: &LayerId, depth: u8, before: Option<u64>) -> ReplayResult<Rc<FrozenSurface>> {
        if let Some(hit) = self.memo.get(&(id.clone(), before)) {
            return Ok(Rc::clone(hit));
        }
        let surface = Rc::new(self.compute(id, depth, before)?);
        self.memo.insert((id.clone(), before), Rc::clone(&surface));
        Ok(surface)
    }

    fn charge(&mut self, pixels: u64) -> ReplayResult<()> {
        self.pixel_ops = self.pixel_ops.saturating_add(pixels);
        if self.pixel_ops > self.budget.max_pixel_ops {
            return Err(FallbackReason::PixelOpBudget);
        }
        Ok(())
    }

    fn compute(&mut self, id: &LayerId, depth: u8, before: Option<u64>) -> ReplayResult<FrozenSurface> {
        let Some(node) = self.state.nodes.get(id) else {
            return Err(FallbackReason::MissingField);
        };
        let layer = &node.layer;
        if layer.is_group() || self.state.is_main_group(id) {
            return Err(FallbackReason::SnapshotSource);
        }
        if depth > self.budget.max_depth {
            return Err(FallbackReason::Depth);
        }
        if self.state.pixel_history_lost(id) {
            return Err(FallbackReason::HistoryLost);
        }
        let ops = self.ops_for(id, layer, before);
        let mut surface = self.base(layer, depth)?;
        self.charge_canvas(&surface)?;
        for op in ops {
            let before_pixels = Self::pixels_of(&surface);
            surface = self.apply(surface, op, depth)?;
            self.charge(before_pixels.max(Self::pixels_of(&surface)))?;
        }
        Ok(surface)
    }

    fn charge_canvas(&self, surface: &FrozenSurface) -> ReplayResult<()> {
        if Self::pixels_of(surface) > u64::from(self.budget.max_canvas_pixels) {
            return Err(FallbackReason::CanvasBudget);
        }
        Ok(())
    }

    fn pixels_of(surface: &FrozenSurface) -> u64 {
        let SizeU32 { width, height } = surface.canvas();
        u64::from(width) * u64::from(height)
    }

    fn ops_for<'p>(&self, id: &LayerId, layer: &Layer, before: Option<u64>) -> Vec<&'p ImageOp>
    where
        'a: 'p,
    {
        let mut ops: Vec<&ImageOp> = self
            .state
            .images()
            .iter()
            .filter(|op| {
                op.status == OpStatus::Executable
                    && op.target.as_ref().unwrap_or(&op.source) == id
                    && before.is_none_or(|limit| op.seq < limit)
                    && op.target_base.as_ref().is_none_or(|base| base.texture == layer.texture)
            })
            .collect();
        ops.sort_by_key(|op| op.seq);
        ops
    }

    fn base(&mut self, layer: &Layer, depth: u8) -> ReplayResult<FrozenSurface> {
        match &layer.texture {
            TextureRef::Asset(key) => self
                .state
                .resident_asset(key)
                .map(FrozenSurface::Asset)
                .ok_or(FallbackReason::MissingField),
            TextureRef::Snapshot(copy_id) => {
                if let Some(surface) = self.state.frozen_surface(*copy_id) {
                    return Ok(surface.clone());
                }
                let copy = self
                    .state
                    .copies()
                    .iter()
                    .find(|copy| copy.id == *copy_id && copy.status == OpStatus::Executable)
                    .ok_or(FallbackReason::HistoryLost)?;
                let CopySource::Layer(source) = &copy.source else {
                    return Err(FallbackReason::SnapshotSource);
                };
                let source = self.pixels(source, depth + 1, Some(copy.seq))?;
                let source = self.state.paint_frozen_texts((*source).clone(), &copy.texts)?;
                let canvas = source.canvas();
                let display = self
                    .state
                    .snapshot_display_size(*copy_id)
                    .or_else(|| {
                        copy.output_size(canvas.width, canvas.height)
                            .map(|(width, height)| SizeU32 { width, height })
                    })
                    .unwrap_or_else(|| source.size());
                Ok(source.copy_region(copy.region, display))
            }
            TextureRef::SolidBlack1x1 => {
                let size = layer.image_size().unwrap_or(SizeU32 { width: 1, height: 1 });
                let fill = layer.fill.ok_or(FallbackReason::MissingField)?;
                FrozenFill::new(size, fill)
                    .map(FrozenSurface::Fill)
                    .ok_or(FallbackReason::MissingField)
            }
            TextureRef::Movie { .. } => Err(FallbackReason::ExternalSource),
            TextureRef::Offscreen(_) => Err(FallbackReason::SnapshotSource),
            TextureRef::None => Err(FallbackReason::MissingField),
        }
    }

    fn source_pixels(&mut self, op: &ImageOp, source: &LayerId, depth: u8) -> ReplayResult<FrozenSurface> {
        let Some(node) = self.state.nodes.get(source) else {
            return Err(FallbackReason::MissingField);
        };
        if op
            .source_texture
            .as_ref()
            .is_some_and(|recorded| *recorded != node.layer.texture)
        {
            return Err(FallbackReason::HistoryLost);
        }
        let surface = self.pixels(source, depth + 1, Some(op.seq))?;
        self.state.paint_frozen_texts((*surface).clone(), &op.texts)
    }

    fn apply(&mut self, surface: FrozenSurface, op: &ImageOp, depth: u8) -> ReplayResult<FrozenSurface> {
        let source = op.source.clone();
        let cross_target = op.target.as_ref().is_some_and(|t| t != &source);
        let set = op.set.as_ref().and_then(EngineValue::as_int);
        let set2 = op.set2.as_ref().and_then(EngineValue::as_int);
        let action = op.action.clone();
        match &action {
            ImageAction::Merge | ImageAction::Merge2
                if [op.sx, op.sy, op.x2, op.y2].iter().all(Option::is_none)
                    && op.set.is_none()
                    && op.set2.is_none()
                    && op.set_str.is_none() =>
            {
                let upper = self.source_pixels(op, &source, depth)?;
                Ok(surface.merged(
                    &upper,
                    Blend {
                        second: action == ImageAction::Merge2,
                        offset: (
                            op.x.unwrap_or_default().round() as i64,
                            op.y.unwrap_or_default().round() as i64,
                        ),
                        src_alpha: i64::from(op.source_alpha).clamp(0, 256) as u32,
                        dst_alpha: i64::from(op.target_alpha).clamp(0, 256) as u32,
                    },
                ))
            }
            ImageAction::SizeNearest
            | ImageAction::SizeBilinear
            | ImageAction::SizeBox
            | ImageAction::SizeSupersample => self.apply_scale(op, depth),
            ImageAction::Resize => self.apply_resize(op, depth),
            ImageAction::Rotation
                if [op.sx, op.sy, op.x, op.y, op.x2, op.y2].iter().all(Option::is_none)
                    && op.set2.is_none()
                    && op.set_str.is_none() =>
            {
                let degrees = set.ok_or(FallbackReason::MissingField)?;
                let input = self.source_pixels(op, &source, depth)?;
                Ok(input.clone().rotated(&input, degrees, cross_target))
            }
            ImageAction::Other("mask_alpha") => {
                let mask = self.source_pixels(op, &source, depth)?;
                if mask.canvas() != surface.canvas() {
                    return Err(FallbackReason::NoKernel);
                }
                Ok(surface.masked(&mask))
            }
            ImageAction::Other(name) if NO_KERNEL_ACTIONS.contains(name) => Err(FallbackReason::NoKernel),
            _ => {
                let fop = exact_cgact_filter_op(&action, set, set2, op.alpha_aware).ok_or(FallbackReason::NoKernel)?;
                let mut input = if cross_target {
                    self.source_pixels(op, &source, depth)?
                } else {
                    surface
                };
                if !op.texts.is_empty() {
                    input = self.state.paint_frozen_texts(input, &op.texts)?;
                }
                let canvas = input.canvas();
                let (def_x2, def_y2) = (f64::from(canvas.width) - 1.0, f64::from(canvas.height) - 1.0);
                let region = if [op.x, op.y, op.x2, op.y2].iter().all(Option::is_none) {
                    None
                } else {
                    Some((
                        op.x.unwrap_or_default().round() as i64,
                        op.y.unwrap_or_default().round() as i64,
                        op.x2.unwrap_or(def_x2).round() as i64,
                        op.y2.unwrap_or(def_y2).round() as i64,
                    ))
                };
                let (out, _new_size, _flag) = input.apply_cgact_filter(region, fop);
                Ok(out)
            }
        }
    }

    fn apply_scale(&mut self, op: &ImageOp, depth: u8) -> ReplayResult<FrozenSurface> {
        let source = op.source.clone();
        let size = SizeU32 {
            width: op.sx.ok_or(FallbackReason::MissingField)?.round() as u32,
            height: op.sy.ok_or(FallbackReason::MissingField)?.round() as u32,
        };
        let coords = [op.x, op.y, op.x2, op.y2];
        let region = match coords {
            [Some(x), Some(y), Some(x2), Some(y2)] if x <= x2 && y <= y2 => {
                let values = [x, y, x2, y2];
                values
                    .iter()
                    .all(|&v| f64::from(v as i32) == v)
                    .then(|| values.map(|v| v as i32))
            }
            _ => None,
        };
        let hundredths = (region.is_none() && op.region_from_fixed)
            .then_some(coords)
            .filter(|coords| coords.iter().all(Option::is_some))
            .map(|coords| coords.map(|v| (v.unwrap_or_default() * 100.0).round() as i64))
            .filter(|[left, top, right, bottom]| left <= right && top <= bottom);
        let plain = [op.x, op.y, op.x2, op.y2].iter().all(Option::is_none);
        if !(region.is_some() || hundredths.is_some() || plain)
            || !(1..=8192).contains(&size.width)
            || !(1..=8192).contains(&size.height)
            || u64::from(size.width) * u64::from(size.height) > 128 * 1024 * 1024 / 4
        {
            return Err(FallbackReason::NoKernel);
        }
        let input = self.source_pixels(op, &source, depth)?;
        let profile = self.state.config.scale_profile;
        Ok(match &op.action {
            ImageAction::SizeBox => input.size4(size, region, profile).ok_or(FallbackReason::NoKernel)?,
            ImageAction::SizeSupersample => input.size4_supersample(size, region).ok_or(FallbackReason::NoKernel)?,
            _ if hundredths.is_some() => input.scaled_hundredths(size, hundredths.unwrap_or_default(), profile),
            _ => input.scaled(size, op.action.is_bilinear_scale(), region, profile),
        })
    }

    fn apply_resize(&mut self, op: &ImageOp, depth: u8) -> ReplayResult<FrozenSurface> {
        let (base_w, base_h) = op.resize_base.ok_or(FallbackReason::MissingField)?;
        let (def_x2, def_y2) = (f64::from(base_w - 1), f64::from(base_h - 1));
        let dx = op.x.unwrap_or(0.0).round() as i64;
        let dy = op.y.unwrap_or(0.0).round() as i64;
        let dx2 = op.x2.unwrap_or(def_x2).round() as i64;
        let dy2 = op.y2.unwrap_or(def_y2).round() as i64;
        let new_w = i64::from(base_w) + dx + dx2;
        let new_h = i64::from(base_h) + dy + dy2;
        if !(1..=0x2000).contains(&new_w) || !(1..=0x2000).contains(&new_h) {
            return Err(FallbackReason::NoKernel);
        }
        let source = op.source.clone();
        let input = self.source_pixels(op, &source, depth)?;
        input.resized(dx, dy, dx2, dy2).ok_or(FallbackReason::NoKernel)
    }
}
