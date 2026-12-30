#[cfg(feature = "codegen-hlsl")]
pub mod hlsl;
#[cfg(feature = "codegen-msl")]
pub mod msl;
#[cfg(feature = "codegen-spirv")]
pub mod spirv;

use naga::ShaderStage;
use naga::back::PipelineConstants;
use naga::valid::ModuleInfo;
use wgpu_types::BindGroupLayoutEntry;

use crate::pipeline::layout_binding_map;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Glsl,
    Spirv,
    Msl,
    Hlsl,
}

impl Target {
    pub const ALL: [Self; 4] = [Self::Glsl, Self::Spirv, Self::Msl, Self::Hlsl];

    pub const fn enabled(self) -> bool {
        match self {
            Self::Glsl => true,
            Self::Spirv => cfg!(feature = "codegen-spirv"),
            Self::Msl => cfg!(feature = "codegen-msl"),
            Self::Hlsl => cfg!(feature = "codegen-hlsl"),
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Glsl => "glsl",
            Self::Spirv => "spv",
            Self::Msl => "metallib",
            Self::Hlsl => "dxil",
        }
    }
}

pub fn constants(values: &[(&str, f64)]) -> PipelineConstants {
    values
        .iter()
        .map(|(name, value)| ((*name).to_string(), *value))
        .collect()
}

#[cfg_attr(not(feature = "codegen-msl"), allow(unused_variables))]
pub fn check_codegen(
    target: Target,
    module: &naga::Module,
    info: &ModuleInfo,
    stage: ShaderStage,
    entry: &str,
    groups: &[Vec<BindGroupLayoutEntry>],
    vertex_buffers: bool,
) -> Result<(), String> {
    match target {
        Target::Glsl => {
            let map = layout_binding_map(
                groups
                    .iter()
                    .enumerate()
                    .map(|(index, group)| (index as u32, group.as_slice())),
            );
            let (source, _, _, _) = crate::write_glsl(module, info, stage, entry, map, true)?;
            if source.trim().is_empty() {
                return Err(format!("GLSL output for {entry} is empty"));
            }
            Ok(())
        }
        #[cfg(feature = "codegen-spirv")]
        Target::Spirv => spirv::write(module, info, stage, entry).map(|_| ()),
        #[cfg(feature = "codegen-msl")]
        Target::Msl => msl::write(module, info, stage, entry, groups, vertex_buffers).map(|_| ()),
        #[cfg(feature = "codegen-hlsl")]
        Target::Hlsl => hlsl::write(module, info, stage, entry, groups).map(|_| ()),
        #[allow(unreachable_patterns)]
        _ => Err(format!("{target:?} code generation is not compiled in")),
    }
}
