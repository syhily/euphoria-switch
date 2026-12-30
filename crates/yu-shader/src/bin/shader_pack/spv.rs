use std::error::Error;
use std::fs;

use naga::valid::ModuleInfo;
use yu_shader::backend;
use yu_shader::plan::StageVariant;

use crate::Dirs;
use crate::row;
use crate::specialize;

pub(crate) fn compile(
    variant: &StageVariant,
    module: &naga::Module,
    info: &ModuleInfo,
    dirs: Dirs<'_>,
) -> Result<String, Box<dyn Error>> {
    let stem = yu_shader::plan::desktop_stem(variant);
    let (module, info) = specialize(variant, module, info)?;
    let source = backend::spirv::write(&module, &info, variant.stage, variant.entry)?;
    let mut bytes = Vec::with_capacity(source.words.len() * 4);
    for word in &source.words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    fs::write(dirs.out.join(format!("{stem}.{}.spv", variant.entry)), bytes)?;
    Ok(row(variant.entry, source.workgroup_size))
}
