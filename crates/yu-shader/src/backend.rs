pub mod glsl;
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

    pub const fn name(self) -> &'static str {
        match self {
            Self::Glsl => "DKSH",
            Self::Spirv => "SPIR-V",
            Self::Msl => "Metal",
            Self::Hlsl => "DXIL",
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
pub struct Layout {
    pub groups: Vec<Vec<BindGroupLayoutEntry>>,
    pub vertex_buffers: bool,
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
    layout: &Layout,
) -> Result<(), String> {
    match target {
        Target::Glsl => {
            let slots: Vec<Box<[u8]>> = layout
                .groups
                .iter()
                .map(|group| glsl::group_slots(Some(group)))
                .collect();
            let map = glsl::layout_binding_map(
                layout
                    .groups
                    .iter()
                    .enumerate()
                    .map(|(index, group)| (index as u32, group.as_slice())),
            );
            glsl::write(
                module,
                info,
                stage,
                glsl::Options {
                    entry_point: entry,
                    constants: &PipelineConstants::new(),
                    slots: &slots,
                    base_binding_map: &map,
                    zero_initialize_workgroup_memory: true,
                    last_unit: glsl::LAST_TEXTURE_UNIT,
                    sampling: &mut glsl::Sampling::default(),
                },
            )
            .map(|_| ())
        }
        #[cfg(feature = "codegen-spirv")]
        Target::Spirv => spirv::write(module, info, stage, entry).map(|_| ()),
        #[cfg(feature = "codegen-msl")]
        Target::Msl => msl::write(module, info, stage, entry, layout).map(|_| ()),
        #[cfg(feature = "codegen-hlsl")]
        Target::Hlsl => hlsl::write(module, info, stage, entry, layout).map(|_| ()),
        #[allow(unreachable_patterns)]
        _ => Err(format!("{target:?} code generation is not compiled in")),
    }
}
