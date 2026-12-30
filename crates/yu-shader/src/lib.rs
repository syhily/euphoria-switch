pub mod backend;
pub mod layouts;
pub mod pipeline;
pub mod plan;
pub mod shaders;
mod shadows;

#[cfg(feature = "compiler")]
pub mod uam;

pub const FIRST_INSTANCE_SLOT: u32 = 15;
pub const PUSH_CONSTANT_SLOT: u32 = 14;

pub fn adapt_glsl(glsl: &mut String) -> (bool, bool) {
    shadows::drop_shadow_lod(glsl);
    shadows::unshadow_uncompared(glsl);
    shadows::fold_dead_shadows(glsl);
    const FIRST: &str = "naga_vs_first_instance";
    let loose = format!("uniform uint {FIRST};");
    let first = glsl.contains(&loose);
    if first {
        *glsl = glsl.replace(
            &loose,
            &format!("layout(std140, binding = {FIRST_INSTANCE_SLOT}) uniform {FIRST}_block {{ uint {FIRST}; }};"),
        );
    }
    let mut push_constants = false;
    let mut from = 0;
    while let Some(i) = glsl[from..].find("\nuniform ").map(|i| i + from) {
        let fin = i + glsl[i..].find(';').unwrap_or(0);
        let decl = &glsl[i + 9..fin];
        from = fin;
        let Some((kind, name)) = decl.split_once(' ') else {
            continue;
        };
        if !name.starts_with("_push_constant_binding_") {
            continue;
        }
        let mem_block =
            format!("\nlayout(std140, binding = {PUSH_CONSTANT_SLOT}) uniform {name}_block {{ {kind} {name}; }}");
        glsl.replace_range(i..fin, &mem_block);
        from = i + mem_block.len();
        push_constants = true;
    }
    (first, push_constants)
}

pub fn write_glsl(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    stage: naga::ShaderStage,
    entry: &str,
    binding_map: naga::back::glsl::BindingMap,
    zero_workgroup_memory: bool,
) -> Result<(String, naga::back::glsl::ReflectionInfo, bool, bool), String> {
    use naga::back::glsl;

    let options = glsl::Options {
        version: glsl::Version::Desktop(450),
        writer_flags: glsl::WriterFlags::FORCE_POINT_SIZE,
        binding_map,
        zero_initialize_workgroup_memory: zero_workgroup_memory,
    };
    let pipeline = glsl::PipelineOptions {
        shader_stage: stage,
        entry_point: entry.into(),
        multiview: None,
    };
    let policies = naga::proc::BoundsCheckPolicies {
        image_load: naga::proc::BoundsCheckPolicy::ReadZeroSkipWrite,
        ..Default::default()
    };
    let mut output = String::new();
    let reflection = glsl::Writer::new(&mut output, module, info, &options, &pipeline, policies)
        .and_then(|mut w| w.write())
        .map_err(|e| e.to_string())?;
    let (first, push_constants) = adapt_glsl(&mut output);
    Ok((output, reflection, first, push_constants))
}
