mod dksh;
mod hlsl;
mod msl;
mod spv;

use std::error::Error;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use naga::valid::ModuleInfo;
use yu_shader::backend::Target;
use yu_shader::backend::constants;
use yu_shader::plan;
use yu_shader::plan::StageVariant;

#[derive(Clone, Copy)]
struct Dirs<'a> {
    work: &'a Path,
    out: &'a Path,
}

fn usage() -> &'static str {
    "usage: shader-pack <dksh|msl|hlsl|spv> <out-dir>"
}

fn parse_target(name: &str) -> Result<Target, Box<dyn Error>> {
    match name {
        "dksh" | "glsl" => Ok(Target::Glsl),
        "msl" | "metallib" => Ok(Target::Msl),
        "hlsl" | "dxil" => Ok(Target::Hlsl),
        "spv" | "spirv" => Ok(Target::Spirv),
        other => Err(format!("unknown target {other}; {}", usage()).into()),
    }
}

fn specialize(
    variant: &StageVariant,
    module: &naga::Module,
    info: &ModuleInfo,
) -> Result<(naga::Module, ModuleInfo), Box<dyn Error>> {
    let constants = constants(variant.constants);
    let (module, info) = plan::specialize(module, info, variant.stage, variant.entry, &constants)?;
    Ok((module.into_owned(), info.into_owned()))
}

fn row(entry: &str, workgroup: [u32; 3]) -> String {
    format!("{entry} {} {} {}", workgroup[0], workgroup[1], workgroup[2])
}

fn clean(target: Target, out_dir: &Path) -> Result<(), Box<dyn Error>> {
    for entry in fs::read_dir(out_dir)? {
        let path = entry?.path();
        let stale = match target {
            Target::Msl => path
                .extension()
                .is_some_and(|ext| ext == "entries" || ext == "metallib"),
            Target::Hlsl => path.extension().is_some_and(|ext| ext == "entries" || ext == "dxil"),
            Target::Spirv => path.is_file(),
            Target::Glsl => false,
        };
        if stale {
            let _ = fs::remove_file(&path);
        }
    }
    Ok(())
}

fn work_dir(target: Target, out_dir: &Path) -> Option<PathBuf> {
    match target {
        Target::Msl => Some(out_dir.join(".build")),
        Target::Hlsl => Some(out_dir.join("hlsl")),
        Target::Spirv | Target::Glsl => None,
    }
}

fn pack(target: Target, out_dir: &Path) -> Result<(), Box<dyn Error>> {
    if target == Target::Glsl {
        return dksh::pack(out_dir);
    }
    fs::create_dir_all(out_dir)?;
    clean(target, out_dir)?;
    let scratch = work_dir(target, out_dir);
    if let Some(scratch) = &scratch {
        let _ = fs::remove_dir_all(scratch);
        fs::create_dir_all(scratch)?;
    }
    let empty = out_dir.to_path_buf();
    let dirs = Dirs {
        work: scratch.as_deref().unwrap_or(&empty),
        out: out_dir,
    };
    let mut manifest = String::new();
    let mut entries_by_stem: Vec<(String, Vec<String>)> = Vec::new();
    let mut built = 0usize;
    for spec in plan::programs() {
        let (module, info) = plan::parse(spec.program)?;
        for variant in plan::stages_of(spec.program) {
            let row = match target {
                Target::Msl => msl::compile(variant, spec, &module, &info, dirs),
                Target::Hlsl => hlsl::compile(variant, spec, &module, &info, dirs, &mut manifest),
                Target::Spirv => spv::compile(variant, &module, &info, dirs),
                Target::Glsl => return Err("DKSH is packed before the desktop targets".into()),
            }?;
            let stem = plan::desktop_stem(variant);
            match entries_by_stem.iter_mut().find(|(existing, _)| *existing == stem) {
                Some((_, rows)) => rows.push(row),
                None => entries_by_stem.push((stem, vec![row])),
            }
            built += 1;
        }
    }
    for (stem, rows) in entries_by_stem {
        let mut text = format!("# plan={}\n", plan::plan_hash());
        text.push_str(&rows.join("\n"));
        text.push('\n');
        fs::write(out_dir.join(format!("{stem}.entries")), text)?;
    }
    if let Some(scratch) = &scratch {
        if target == Target::Hlsl {
            fs::write(out_dir.join("build-list.txt"), &manifest)?;
        } else {
            fs::remove_dir_all(scratch)?;
        }
    }
    let what = match target {
        Target::Msl => "precompiled metallib modules",
        Target::Hlsl => "HLSL entry points",
        Target::Spirv => "precompiled SPIR-V modules",
        Target::Glsl => "DKSH modules",
    };
    println!("shader-pack: wrote {built} {what} into {}", out_dir.display());
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let target = match args.next() {
        Some(name) => parse_target(name.to_str().ok_or("target must be UTF-8")?)?,
        None => return Err(usage().into()),
    };
    let out_dir = match args.next() {
        Some(dir) => PathBuf::from(dir),
        None => return Err(usage().into()),
    };
    pack(target, &out_dir)
}
