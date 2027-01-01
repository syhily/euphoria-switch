use std::sync::OnceLock;

use naga::ShaderStage;
use naga::back::PipelineConstants;
use naga::valid::Capabilities;
use naga::valid::ModuleInfo;
use naga::valid::ValidationFlags;
use sha2::Digest;
use sha2::Sha256;
use wgpu_types::ShaderStages;

use crate::backend::glsl::needs_override_processing;
use crate::plan::program::Budget;
use crate::plan::program::EXACT_COMPOSE_ENTRIES;
use crate::plan::program::PROGRAMS;
use crate::plan::program::Program;
use crate::plan::program::QUAD_CONSTANTS;
use crate::plan::program::program_spec;
use crate::plan::program::programs;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageVariant {
    pub program: Program,
    pub stage: ShaderStage,
    pub entry: &'static str,
    pub constants: &'static [(&'static str, f64)],
    pub budget: Budget,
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

pub(crate) fn stage_name(stage: ShaderStage) -> wgpu_types::ShaderStages {
    match stage {
        ShaderStage::Vertex => ShaderStages::VERTEX,
        ShaderStage::Fragment => ShaderStages::FRAGMENT,
        _ => ShaderStages::COMPUTE,
    }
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

fn same_constants(left: &[(&str, f64)], right: &[(&str, f64)]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|((name, value), (other_name, other_value))| name == other_name && value == other_value)
}
