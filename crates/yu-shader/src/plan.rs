mod deko3d;
mod validate;

use std::sync::OnceLock;

pub use deko3d::Deko3dStage;
pub use deko3d::deko3d_glsl;
pub use deko3d::deko3d_pack;
use naga::ShaderStage;
use naga::back::PipelineConstants;
use naga::valid::Capabilities;
use naga::valid::ModuleInfo;
use naga::valid::ValidationFlags;
use sha2::Digest;
use sha2::Sha256;
pub use validate::check_structure;
pub use validate::validate;
use wgpu_types::BindGroupLayoutEntry;
use wgpu_types::ShaderStages;

use crate::backend::Layout;
use crate::backend::glsl::needs_override_processing;
use crate::layouts;
use crate::shaders;

pub const CONSTANT_SRC_MODE: u32 = 13;
pub const GLYPH_SRC_MODE: u32 = 14;
pub const QUAD_SRC_MODE_COUNT: usize = 14;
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
    ScalePsB,
    ScalePsA,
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

impl ProgramSpec {
    pub fn layout(&self) -> Layout {
        Layout {
            groups: (self.groups)(),
            vertex_buffers: self.vertex_buffers,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageVariant {
    pub program: Program,
    pub stage: ShaderStage,
    pub entry: &'static str,
    pub constants: &'static [(&'static str, f64)],
    pub budget: Budget,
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

fn scale_groups() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layouts::scale_entries()]
}

fn glyph_mask_groups() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layouts::quad_entries(), layouts::glyph_tint_entries()]
}

fn exact_groups() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layouts::exact_composite_entries()]
}

static PROGRAMS: [ProgramSpec; 15] = [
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
        program: Program::ScalePsB,
        name: "scale psb",
        wgsl: shaders::SCALE_PSB,
        groups: scale_groups,
        vertex_buffers: false,
    },
    ProgramSpec {
        program: Program::ScalePsA,
        name: "scale psa",
        wgsl: shaders::SCALE_PSA,
        groups: scale_groups,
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

static QUAD_CONSTANTS: [[(&str, f64); 1]; QUAD_SRC_MODE_COUNT] = quad_constants(&QUAD_SRC_MODES);

pub fn programs() -> &'static [ProgramSpec] {
    &PROGRAMS
}

pub fn program_spec(program: Program) -> &'static ProgramSpec {
    let spec = &PROGRAMS[program as usize];
    debug_assert_eq!(spec.program, program, "PROGRAMS is indexed by Program");
    spec
}

pub fn stages() -> &'static [StageVariant] {
    static STAGES: OnceLock<Vec<StageVariant>> = OnceLock::new();
    STAGES.get_or_init(|| {
        let mut out = Vec::with_capacity(56);
        for constants in &QUAD_CONSTANTS {
            for (stage, entry) in [(ShaderStage::Vertex, "vs_main"), (ShaderStage::Fragment, "fs_main")] {
                out.push(StageVariant {
                    program: Program::Quad,
                    stage,
                    entry,
                    constants,
                    budget: Budget::General,
                });
            }
        }
        for spec in PROGRAMS
            .iter()
            .filter(|spec| spec.program != Program::Quad && spec.program != Program::ExactCompose)
        {
            for (stage, entry) in [(ShaderStage::Vertex, "vs_main"), (ShaderStage::Fragment, "fs_main")] {
                out.push(StageVariant {
                    program: spec.program,
                    stage,
                    entry,
                    constants: &[],
                    budget: Budget::General,
                });
            }
        }
        for entry in EXACT_COMPOSE_ENTRIES {
            out.push(StageVariant {
                program: Program::ExactCompose,
                stage: ShaderStage::Compute,
                entry,
                constants: &[],
                budget: Budget::ExactCompose,
            });
        }
        out
    })
}

pub fn stages_of(program: Program) -> impl Iterator<Item = &'static StageVariant> {
    stages().iter().filter(move |variant| variant.program == program)
}

pub fn stage(
    program: Program,
    stage: ShaderStage,
    entry: &str,
    constants: &[(&str, f64)],
) -> Option<&'static StageVariant> {
    stages().iter().find(|variant| {
        variant.program == program
            && variant.stage == stage
            && variant.entry == entry
            && same_constants(variant.constants, constants)
    })
}

pub fn render_stage(program: Program, stage: ShaderStage, src_mode: Option<u32>) -> Option<&'static StageVariant> {
    stages().iter().find(|variant| {
        variant.program == program
            && variant.stage == stage
            && match (src_mode, variant.constants) {
                (None, []) => true,
                (Some(mode), [(_, value)]) => *value == f64::from(mode),
                _ => false,
            }
    })
}

fn same_constants(left: &[(&str, f64)], right: &[(&str, f64)]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|((name, value), (other_name, other_value))| name == other_name && value == other_value)
}

pub fn fnv1a_hex(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    format!("{hash:016x}")
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

impl StageVariant {
    pub fn desktop_stem(&self) -> String {
        let base = fnv1a_hex(program_spec(self.program).wgsl);
        match self.constants {
            [(_, value)] => format!("{base}_src{}", *value as u32),
            _ => base,
        }
    }
}

pub fn plan_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| {
        let mut text = String::new();
        for spec in programs() {
            text.push_str(spec.name);
            text.push('\n');
            text.push_str(&sha256_hex(spec.wgsl.as_bytes()));
            text.push('\n');
            for group in (spec.groups)() {
                for entry in group {
                    text.push_str(&format!("{entry:?}\n"));
                }
            }
            text.push('\n');
        }
        for variant in stages() {
            text.push_str(&format!(
                "{}\t{:?}\t{}\t{:?}\t{:?}\n",
                program_spec(variant.program).name,
                variant.stage,
                variant.entry,
                variant.budget,
                variant.constants,
            ));
        }
        sha256_hex(text.as_bytes())
    })
}

pub fn parse(program: Program) -> Result<(naga::Module, ModuleInfo), String> {
    let spec = program_spec(program);
    let module = naga::front::wgsl::parse_str(spec.wgsl)
        .map_err(|error| format!("{}: WGSL parse failed: {error}", spec.name))?;
    let info = naga::valid::Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .map_err(|error| format!("{}: WGSL validation failed: {error:?}", spec.name))?;
    Ok((module, info))
}

pub fn specialize<'a>(
    module: &'a naga::Module,
    info: &'a ModuleInfo,
    stage: ShaderStage,
    entry: &str,
    constants: &PipelineConstants,
) -> Result<(std::borrow::Cow<'a, naga::Module>, std::borrow::Cow<'a, ModuleInfo>), String> {
    if !needs_override_processing(module, constants) {
        return Ok((std::borrow::Cow::Borrowed(module), std::borrow::Cow::Borrowed(info)));
    }
    let (specialized, specialized_info) =
        naga::back::pipeline_constants::process_overrides(module, info, Some((stage, entry)), constants)
            .map_err(|error| format!("override processing failed for {entry}: {error}"))?;
    Ok((
        std::borrow::Cow::Owned(specialized.into_owned()),
        std::borrow::Cow::Owned(specialized_info.into_owned()),
    ))
}

pub fn stage_name(stage: ShaderStage) -> wgpu_types::ShaderStages {
    match stage {
        ShaderStage::Vertex => ShaderStages::VERTEX,
        ShaderStage::Fragment => ShaderStages::FRAGMENT,
        _ => ShaderStages::COMPUTE,
    }
}
