use std::error::Error;
use std::fs;
use std::process::Command;

use naga::ShaderStage;
use naga::valid::ModuleInfo;
use yu_shader::backend;
use yu_shader::plan::ProgramSpec;
use yu_shader::plan::StageVariant;

use crate::Dirs;
use crate::row;
use crate::specialize;

pub(crate) fn spv(
    variant: &StageVariant,
    module: &naga::Module,
    info: &ModuleInfo,
    dirs: Dirs<'_>,
) -> Result<String, Box<dyn Error>> {
    let stem = variant.desktop_stem();
    let (module, info) = specialize(variant, module, info)?;
    let source = backend::spirv::write(&module, &info, variant.stage, variant.entry)?;
    let mut bytes = Vec::with_capacity(source.words.len() * 4);
    for word in &source.words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    fs::write(dirs.out.join(format!("{stem}.{}.spv", variant.entry)), bytes)?;
    Ok(row(variant.entry, source.workgroup_size))
}

pub(crate) fn hlsl(
    variant: &StageVariant,
    spec: &ProgramSpec,
    module: &naga::Module,
    info: &ModuleInfo,
    dirs: Dirs<'_>,
    manifest: &mut String,
) -> Result<String, Box<dyn Error>> {
    let stem = variant.desktop_stem();
    let (module, info) = specialize(variant, module, info)?;
    let source = backend::hlsl::write(&module, &info, variant.stage, variant.entry, &spec.layout())?;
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

pub(crate) fn msl(
    variant: &StageVariant,
    spec: &ProgramSpec,
    module: &naga::Module,
    info: &ModuleInfo,
    dirs: Dirs<'_>,
) -> Result<String, Box<dyn Error>> {
    let stem = variant.desktop_stem();
    let (module, info) = specialize(variant, module, info)?;
    let source = backend::msl::write(&module, &info, variant.stage, variant.entry, &spec.layout())?;
    let metal_path = dirs.work.join(format!("{stem}.{}.metal", source.entry_name));
    let air_path = dirs.work.join(format!("{stem}.{}.air", source.entry_name));
    let lib_path = dirs.out.join(format!("{stem}.{}.metallib", source.entry_name));
    fs::write(&metal_path, &source.text)?;
    let compile = Command::new("xcrun")
        .args(["-sdk", "macosx", "metal", "-c"])
        .arg(&metal_path)
        .arg("-o")
        .arg(&air_path)
        .status()?;
    if !compile.success() {
        return Err(format!("metal -c failed for {}", metal_path.display()).into());
    }
    let link = Command::new("xcrun")
        .args(["-sdk", "macosx", "metallib"])
        .arg(&air_path)
        .arg("-o")
        .arg(&lib_path)
        .status()?;
    if !link.success() {
        return Err(format!("metallib failed for {}", lib_path.display()).into());
    }
    Ok(row(&source.entry_name, source.workgroup_size))
}
