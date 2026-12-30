use std::error::Error;
use std::fs;
use std::process::Command;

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
) -> Result<String, Box<dyn Error>> {
    let stem = yu_shader::plan::desktop_stem(variant);
    let (module, info) = specialize(variant, module, info)?;
    let source = backend::msl::write(
        &module,
        &info,
        variant.stage,
        variant.entry,
        &(spec.groups)(),
        spec.vertex_buffers,
    )?;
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
