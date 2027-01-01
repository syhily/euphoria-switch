use wgpu_types::BindGroupLayoutEntry;

use crate::backend::Layout;
use crate::layouts;
use crate::shaders;

pub const CONSTANT_SRC_MODE: u32 = 13;

pub const GLYPH_SRC_MODE: u32 = 14;

pub(super) const QUAD_SRC_MODE_COUNT: usize = 14;

pub const QUAD_SRC_MODES: [u32; QUAD_SRC_MODE_COUNT] =
    [0, 1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, CONSTANT_SRC_MODE, GLYPH_SRC_MODE];

pub const EXACT_COMPOSE_ENTRIES: [&str; 6] = [
    "exact_compose_main",
    "exact_mask_main",
    "exact_tiles",
    "exact_rows",
    "exact_seeds",
    "exact_resolve",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(usize)]
pub enum Program {
    Quad,
    Paint,
    Merge,
    Composite,
    Lerp,
    Transition,
    Transform,
    Resample,
    Present,
    GlyphMask,
    ExactCompose,
    Size4,
    Rotate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Budget {
    General,
    ExactCompose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BudgetLimits {
    pub code_bytes: u32,
    pub gprs: u32,
    pub scratch: u32,
}

pub struct ProgramSpec {
    pub program: Program,
    pub name: &'static str,
    pub wgsl: &'static str,
    pub groups: fn() -> Vec<Vec<BindGroupLayoutEntry>>,
    pub vertex_buffers: bool,
}

fn quad_groups() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layouts::quad_entries()]
}

fn paint_groups() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layouts::paint_entries()]
}

fn merge_groups() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layouts::layer_merge_entries()]
}

fn composite_groups() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layouts::composite_entries()]
}

fn lerp_groups() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layouts::lerp_entries()]
}

fn transition_groups() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layouts::anchor_transition_entries()]
}

fn transform_groups() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layouts::transform_entries()]
}

fn resample_groups() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layouts::resample_entries()]
}

fn glyph_mask_groups() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layouts::quad_entries(), layouts::glyph_tint_entries()]
}

fn exact_groups() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layouts::exact_composite_entries()]
}

pub(crate) static PROGRAMS: [ProgramSpec; 13] = [
    ProgramSpec {
        program: Program::Quad,
        name: "quad",
        wgsl: shaders::QUAD,
        groups: quad_groups,
        vertex_buffers: true,
    },
    ProgramSpec {
        program: Program::Paint,
        name: "paint",
        wgsl: shaders::PAINT,
        groups: paint_groups,
        vertex_buffers: true,
    },
    ProgramSpec {
        program: Program::Merge,
        name: "layer merge",
        wgsl: shaders::MERGE,
        groups: merge_groups,
        vertex_buffers: false,
    },
    ProgramSpec {
        program: Program::Composite,
        name: "composite",
        wgsl: shaders::COMPOSITE,
        groups: composite_groups,
        vertex_buffers: false,
    },
    ProgramSpec {
        program: Program::Lerp,
        name: "lerp",
        wgsl: shaders::LERP,
        groups: lerp_groups,
        vertex_buffers: false,
    },
    ProgramSpec {
        program: Program::Transition,
        name: "transition anchored",
        wgsl: shaders::TRANSITION,
        groups: transition_groups,
        vertex_buffers: false,
    },
    ProgramSpec {
        program: Program::Transform,
        name: "transform",
        wgsl: shaders::TRANSFORM,
        groups: transform_groups,
        vertex_buffers: false,
    },
    ProgramSpec {
        program: Program::Resample,
        name: "resample",
        wgsl: shaders::RESAMPLE,
        groups: resample_groups,
        vertex_buffers: false,
    },
    ProgramSpec {
        program: Program::Present,
        name: "present",
        wgsl: shaders::PRESENT,
        groups: quad_groups,
        vertex_buffers: false,
    },
    ProgramSpec {
        program: Program::GlyphMask,
        name: "glyph mask",
        wgsl: shaders::GLYPH_MASK,
        groups: glyph_mask_groups,
        vertex_buffers: true,
    },
    ProgramSpec {
        program: Program::ExactCompose,
        name: "exact compose",
        wgsl: shaders::EXACT_COMPOSE,
        groups: exact_groups,
        vertex_buffers: false,
    },
    ProgramSpec {
        program: Program::Size4,
        name: "size4",
        wgsl: shaders::SIZE4,
        groups: transform_groups,
        vertex_buffers: false,
    },
    ProgramSpec {
        program: Program::Rotate,
        name: "rotate",
        wgsl: shaders::ROTATE,
        groups: transform_groups,
        vertex_buffers: false,
    },
];

const fn quad_constants(modes: &[u32; QUAD_SRC_MODE_COUNT]) -> [[(&'static str, f64); 1]; QUAD_SRC_MODE_COUNT] {
    let mut out = [[("SRC_MODE", 0.0)]; QUAD_SRC_MODE_COUNT];
    let mut index = 0;
    while index < QUAD_SRC_MODE_COUNT {
        out[index] = [("SRC_MODE", modes[index] as f64)];
        index += 1;
    }
    out
}

pub(crate) static QUAD_CONSTANTS: [[(&str, f64); 1]; QUAD_SRC_MODE_COUNT] = quad_constants(&QUAD_SRC_MODES);

pub fn programs() -> &'static [ProgramSpec] {
    &PROGRAMS
}

pub fn program_spec(program: Program) -> &'static ProgramSpec {
    let spec = &PROGRAMS[program as usize];
    debug_assert_eq!(spec.program, program, "PROGRAMS is indexed by Program");
    spec
}

impl Budget {
    pub const fn limits(self) -> BudgetLimits {
        match self {
            Self::General => BudgetLimits {
                code_bytes: u32::MAX,
                gprs: 255,
                scratch: 65_536,
            },
            Self::ExactCompose => BudgetLimits {
                code_bytes: 32 * 1024,
                gprs: 64,
                scratch: 4096,
            },
        }
    }
}

impl ProgramSpec {
    pub fn layout(&self) -> Layout {
        Layout {
            groups: (self.groups)(),
            vertex_buffers: self.vertex_buffers,
        }
    }
}
