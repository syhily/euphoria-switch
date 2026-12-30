use std::error::Error;
use std::fs;

use naga::ShaderStage;
use naga::valid::ModuleInfo;
use yu_shader::backend;
use yu_shader::plan::ProgramSpec;
use yu_shader::plan::StageVariant;

use crate::Dirs;
use crate::row;
use crate::specialize;

pub(crate) fn compile(
    variant: &StageVariant,
    spec: &ProgramSpec,
    module: &naga::Module,
    info: &ModuleInfo,
    dirs: Dirs<'_>,
    manifest: &mut String,
) -> Result<String, Box<dyn Error>> {
    let stem = yu_shader::plan::desktop_stem(variant);
    let (module, info) = specialize(variant, module, info)?;
    let source = backend::hlsl::write(&module, &info, variant.stage, variant.entry, &(spec.groups)())?;
    let file_id = format!("{stem}.{}", variant.entry);
    let hlsl_path = dirs.work.join(format!("{file_id}.hlsl"));
    fs::write(&hlsl_path, &source.text)?;
    let profile = match variant.stage {
        ShaderStage::Vertex => "vs_6_0",
        ShaderStage::Fragment => "ps_6_0",
        ShaderStage::Compute => "cs_6_0",
        _ => return Err(format!("{stem}: unsupported stage {:?}", variant.stage).into()),
    };
    let rel = hlsl_path.strip_prefix(dirs.out)?.to_string_lossy().replace('\\', "/");
    manifest.push_str(&format!("{rel}\t{}\t{profile}\t{file_id}\n", source.entry_name));
    Ok(row(variant.entry, source.workgroup_size))
}
