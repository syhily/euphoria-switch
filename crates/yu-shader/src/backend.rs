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

pub fn check_codegen(
    target: Target,
    module: &naga::Module,
    info: &ModuleInfo,
    stage: ShaderStage,
    entry: &str,
    groups: &[Vec<BindGroupLayoutEntry>],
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
        Target::Spirv => {
            let options = naga::back::spv::Options::default();
            let words = naga::back::spv::write_vec(module, info, &options, None)
                .map_err(|error| format!("SPIR-V output for {entry} failed: {error}"))?;
            if words.is_empty() {
                return Err(format!("SPIR-V output for {entry} is empty"));
            }
            Ok(())
        }
        #[cfg(feature = "codegen-msl")]
        Target::Msl => {
            let options = naga::back::msl::Options {
                lang_version: (2, 4),
                ..Default::default()
            };
            let pipeline = naga::back::msl::PipelineOptions {
                entry_point: None,
                allow_and_force_point_size: false,
                vertex_pulling_transform: false,
                vertex_buffer_mappings: Vec::new(),
                binding_array_length_map: Default::default(),
            };
            let (source, _) = naga::back::msl::write_string(module, info, &options, &pipeline)
                .map_err(|error| format!("MSL output for {entry} failed: {error}"))?;
            if source.trim().is_empty() {
                return Err(format!("MSL output for {entry} is empty"));
            }
            Ok(())
        }
        #[cfg(feature = "codegen-hlsl")]
        Target::Hlsl => {
            let options = naga::back::hlsl::Options::default();
            let pipeline = naga::back::hlsl::PipelineOptions {
                entry_point: None,
                multisampled: false,
            };
            let mut writer = naga::back::hlsl::Writer::new(String::new(), &options, &pipeline);
            writer
                .write(module, info, None)
                .map_err(|error| format!("HLSL output for {entry} failed: {error}"))?;
            Ok(())
        }
        #[allow(unreachable_patterns)]
        _ => Err(format!("{target:?} code generation is not compiled in")),
    }
}
