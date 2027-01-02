mod audit;
mod dispatch;
mod inputs;
mod lifecycle;
mod ops;
mod readback;
mod shared;
mod text;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub(crate) use inputs::ResidentTexture;
pub(crate) use inputs::SINK_INPUT_BUDGET_BYTES;
pub(crate) use lifecycle::SinkHandover;
pub(crate) use ops::scale::transform_passes;
pub(crate) use shared::ProducedTexture;
pub use shared::SinkShared;
use yu_diag::Diag;
use yu_gfx::SurfaceCommand;
use yu_gfx::surface::cgact_filter::CgactFilterOp;
use yu_gfx::surface::command::SurfaceOp;
use yu_gfx::surface::session::SurfaceInput;
use yu_gfx::surface::session::SurfaceOutcome;
use yu_gfx::surface::session::SurfaceSink;

use crate::wgpu::device::GpuContext;
use crate::wgpu::exact_compose::ExactCarry;
use crate::wgpu::exact_compose::ExactComposer;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::readback::ReadbackCache;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SurfaceSinkStats {
    pub executed: u64,

    pub composites: u64,

    pub flushes: u64,

    pub submits: u64,

    pub readpoint_submits: u64,

    pub readbacks: u64,

    pub readback_failures: u64,

    pub upload_bytes: u64,

    pub readback_bytes: u64,

    pub readback_us: u64,

    pub readback_p50_us: u64,

    pub readback_p95_us: u64,

    pub readback_p99_us: u64,

    pub retired: u64,

    pub resident_bytes: usize,

    pub input_bytes: usize,

    pub text_deferred: u64,

    pub text_materialized: u64,

    pub peak_live_textures: usize,

    pub held_textures: usize,

    pub held_bytes: usize,

    pub checked_out: usize,

    pub checked_out_held: usize,

    pub pooled: usize,

    pub pooled_bytes: usize,

    pub cpu_fallbacks: u64,

    pub cpu_fallbacks_by: [u64; 5],

    pub budget_refusals: u64,

    pub pool_created: u64,

    pub pool_reused: u64,

    pub resample_map_bytes: usize,
}

pub(crate) struct SinkMemory {
    pub surfaces: usize,

    pub textures: usize,

    pub readback: usize,

    pub vertices: usize,

    pub targets: usize,

    pub produced: usize,

    pub inputs: usize,

    pub exact: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuFallback {
    InputShape,

    UnsupportedOp,

    FrameComposite,

    GpuFailure,

    Budget,
}

#[derive(Clone, Copy)]
pub(crate) enum RectPaint {
    Opaque,

    Alpha,

    Color,
}

pub struct WgpuSurfaceSink {
    pub(crate) shared: Rc<RefCell<SinkShared>>,
}

impl CpuFallback {
    pub const ALL: [Self; 5] = [
        Self::InputShape,
        Self::UnsupportedOp,
        Self::FrameComposite,
        Self::GpuFailure,
        Self::Budget,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::InputShape => "input_shape",
            Self::UnsupportedOp => "unsupported_op",
            Self::FrameComposite => "frame_composite",
            Self::GpuFailure => "gpu_failure",
            Self::Budget => "budget",
        }
    }
}

impl RectPaint {
    pub(crate) fn of(op: &CgactFilterOp) -> Option<(Self, i64)> {
        match op {
            CgactFilterOp::RectPaint(set) => Some((Self::Opaque, *set)),
            CgactFilterOp::RectPaint2(set) => Some((Self::Alpha, *set)),
            CgactFilterOp::RectPaint3(set) => Some((Self::Color, *set)),
            _ => None,
        }
    }

    pub(crate) fn alpha_aware(self, set: i64, covers_whole: bool) -> Option<bool> {
        let [_, _, _, a] = (set as u32).to_le_bytes();
        match self {
            Self::Opaque => None,
            Self::Alpha => Some(!((set & 0xff) as u8 == 255 && covers_whole)),
            Self::Color => Some(!(a == 255 && covers_whole)),
        }
    }
}

impl WgpuSurfaceSink {
    pub(crate) fn new(
        ctx: GpuContext,
        text: Rc<RefCell<crate::core::TextComposer>>,
        text_gpu: Rc<RefCell<crate::wgpu::text_gpu::TextGpuRenderer>>,
        carry: Option<ExactCarry>,
    ) -> Result<Self, Diag> {
        let pipelines = PipelineCache::new(&ctx)?;
        let exact = carry.map(|carry| ExactComposer::new(&ctx, carry)).transpose()?;
        let shared = Rc::new_cyclic(|owner| {
            RefCell::new(SinkShared {
                ctx,
                pipelines,
                exact,
                gpu: TextureCache::new(),
                targets: TargetSet::new(),
                surfaces: LayerSurfaces::new(),
                readback: ReadbackCache::new(),
                vertices: None,
                vertex_idle: 0,
                encoder: None,
                uploads: HashMap::new(),
                fill_inputs: HashMap::new(),
                input_bytes: 0,
                input_budget: SINK_INPUT_BUDGET_BYTES,
                input_clock: 0,
                resident: HashMap::new(),
                text_versions: HashMap::new(),
                outbound: Vec::new(),
                produced: Vec::new(),
                pending: None,
                readback_samples: std::collections::VecDeque::new(),
                resample_map_bytes: 0,
                pool_created: 0,
                pool_reused: 0,
                tick: 0,
                owner: owner.clone(),
                text,
                text_gpu,
                stats: SurfaceSinkStats::default(),
            })
        });
        Ok(Self { shared })
    }

    pub fn shared(&self) -> Rc<RefCell<SinkShared>> {
        Rc::clone(&self.shared)
    }

    pub fn stats(&self) -> SurfaceSinkStats {
        SinkShared::stats(&self.shared)
    }
}

impl SurfaceSink for WgpuSurfaceSink {
    fn supports(&self, op: &SurfaceOp) -> bool {
        match op {
            SurfaceOp::Repaint { .. }
            | SurfaceOp::Copy { .. }
            | SurfaceOp::Merge(_)
            | SurfaceOp::Resize { .. }
            | SurfaceOp::Transform(_)
            | SurfaceOp::Transition { .. } => true,
            SurfaceOp::Size4 { size, .. } => size.width > 0 && size.height > 0,
            SurfaceOp::Rotation { degrees, .. } => degrees % 360 >= 0,
            SurfaceOp::Scale { .. } | SurfaceOp::ScaleHundredths { .. } => true,
            SurfaceOp::Filter { region: None, op } => transform_passes(op).is_some(),
            SurfaceOp::Text(_) | SurfaceOp::Meido(_) => true,
            SurfaceOp::Filter {
                region: Some(_),
                op: CgactFilterOp::RectPaint(_) | CgactFilterOp::RectPaint2(_) | CgactFilterOp::RectPaint3(_),
            } => true,
            _ => false,
        }
    }

    fn execute(&mut self, command: &SurfaceCommand, input: &[SurfaceInput]) -> SurfaceOutcome {
        let (budget_refusals_before, readback_failures_before) = {
            let shared = self.shared.borrow();
            (shared.stats.budget_refusals, shared.stats.readback_failures)
        };
        let outcome = match (&command.op, input) {
            (SurfaceOp::Copy { region, display }, [SurfaceInput::Frame(frame, target), rest @ ..]) => {
                self.compose_frame(frame, target, rest, *region, *display)
            }

            _ => self.execute_on_gpu(command, input),
        };
        if matches!(outcome, SurfaceOutcome::Cpu) {
            let frame_input = matches!(input.first(), Some(SurfaceInput::Frame(..)));
            let reason = if frame_input {
                CpuFallback::FrameComposite
            } else if !matches!(input.first(), Some(SurfaceInput::Surface(_))) {
                CpuFallback::InputShape
            } else if !self.supports(&command.op) {
                CpuFallback::UnsupportedOp
            } else {
                let shared = self.shared.borrow();
                if shared.stats.budget_refusals != budget_refusals_before
                    || shared.stats.readback_failures != readback_failures_before
                {
                    CpuFallback::Budget
                } else {
                    CpuFallback::GpuFailure
                }
            };
            let mut shared = self.shared.borrow_mut();
            shared.stats.cpu_fallbacks = shared.stats.cpu_fallbacks.saturating_add(1);
            shared.stats.cpu_fallbacks_by[reason as usize] =
                shared.stats.cpu_fallbacks_by[reason as usize].saturating_add(1);
        }
        outcome
    }

    fn published(&mut self, _command: &SurfaceCommand) {
        let mut shared = self.shared.borrow_mut();
        if let Some(output) = shared.pending.take() {
            shared.resident.insert(
                output.identity,
                ResidentTexture {
                    source: output.source.clone(),
                    texture: output.texture.weak(),
                },
            );
            shared.produced.push(output);
        }
    }

    fn flush(&mut self) -> bool {
        self.shared.borrow_mut().flush()
    }
}
