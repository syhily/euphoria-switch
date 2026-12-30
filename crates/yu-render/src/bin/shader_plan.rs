#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use naga::ShaderStage;
use yu_shader::backend::Target;
use yu_shader::pipeline::StageSampling;
use yu_shader::plan;
use yu_shader::plan::StageVariant;

enum Mode {
    Print,
    Check,
    Verify {
        dir: PathBuf,
        targets: Vec<Target>,
        binaries: bool,
    },
}

fn parse_target(name: &str) -> Result<Target, Box<dyn Error>> {
    match name {
        "dksh" | "glsl" => Ok(Target::Glsl),
        "metallib" | "msl" => Ok(Target::Msl),
        "dxil" | "hlsl" => Ok(Target::Hlsl),
        "spv" | "spirv" => Ok(Target::Spirv),
        other => Err(format!("unknown target {other}").into()),
    }
}

fn parse_args() -> Result<Mode, Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let Some(first) = args.next() else {
        return Err(usage().into());
    };
    match first.to_str() {
        Some("--print") => Ok(Mode::Print),
        Some("--check") => Ok(Mode::Check),
        Some("--verify") => {
            let dir = PathBuf::from(args.next().ok_or("--verify needs a pack directory")?);
            let mut targets = Vec::new();
            let mut binaries = false;
            let mut rest = args;
            while let Some(flag) = rest.next() {
                match flag.to_str() {
                    Some("--target") | Some("-t") => {
                        let value = rest.next().ok_or("--target needs a value")?;
                        let value = value.to_str().ok_or("--target value is not UTF-8")?;
                        if value == "all" {
                            targets.extend(Target::ALL);
                        } else {
                            targets.push(parse_target(value)?);
                        }
                    }
                    Some("--expect-binaries") => binaries = true,
                    Some(other) => return Err(format!("unknown flag {other}").into()),
                    None => return Err("arguments must be UTF-8".into()),
                }
            }
            if targets.is_empty() {
                return Err("--verify needs --target <dksh|metallib|dxil|spv|all>".into());
            }
            Ok(Mode::Verify { dir, targets, binaries })
        }
        _ => Err(usage().into()),
    }
}

fn usage() -> &'static str {
    "usage: shader-plan --print | --check | --verify <dir> --target <dksh|metallib|dxil|spv|all> [--expect-binaries]"
}

fn stage_label(stage: ShaderStage) -> &'static str {
    match stage {
        ShaderStage::Vertex => "vert",
        ShaderStage::Fragment => "frag",
        _ => "comp",
    }
}

fn dksh_key(variant: &StageVariant) -> Result<String, String> {
    let mut sampling = StageSampling::default();
    plan::deko3d_glsl(variant, &mut sampling).map(|stage| stage.key)
}

fn run_print() -> Result<(), Box<dyn Error>> {
    println!("plan {}", plan::plan_hash());
    let mut keys = BTreeSet::new();
    for variant in plan::stages() {
        let key = dksh_key(variant)?;
        let fresh = keys.insert(key.clone());
        println!(
            "{}\t{}\t{}\t{:?}\t{}\t{}\t{}",
            plan::program_spec(variant.program).name,
            variant.entry,
            stage_label(variant.stage),
            variant.constants,
            plan::desktop_stem(variant),
            key,
            if fresh { "" } else { "duplicate" }
        );
    }
    println!("{} stages, {} distinct GLSL keys", plan::stages().len(), keys.len());
    Ok(())
}

fn run_check() -> Result<(), Box<dyn Error>> {
    let mut failures = 0usize;
    for variant in plan::stages() {
        if let Err(errors) = plan::validate(variant, &Target::ALL) {
            failures += 1;
            for error in errors {
                eprintln!(
                    "{} / {}: {error}",
                    plan::program_spec(variant.program).name,
                    variant.entry
                );
            }
        }
    }
    if failures == 0 {
        println!(
            "plan {}: {} stages validated on {:?}",
            plan::plan_hash(),
            plan::stages().len(),
            Target::ALL
        );
        Ok(())
    } else {
        Err(format!("{failures} stage(s) failed validation").into())
    }
}

fn verify_dir(dir: &Path, targets: &[Target], binaries: bool) -> Result<(), Box<dyn Error>> {
    let mut missing = Vec::new();
    let mut checked = 0usize;
    let mut seen = BTreeSet::new();
    for variant in plan::stages() {
        let label = format!("{} / {}", plan::program_spec(variant.program).name, variant.entry);
        for target in targets {
            match target {
                Target::Glsl => {
                    let key = dksh_key(variant)?;
                    if !seen.insert(key.clone()) {
                        continue;
                    }
                    let path = dir.join(format!("{key}.dksh"));
                    if fs::metadata(&path).is_ok_and(|meta| meta.len() >= 88) {
                        checked += 1;
                    } else {
                        missing.push(format!("{label}: {}", path.display()));
                    }
                }
                Target::Msl | Target::Hlsl | Target::Spirv => {
                    let stem = plan::desktop_stem(variant);
                    let entries = dir.join(format!("{stem}.entries"));
                    let Ok(list) = fs::read_to_string(&entries) else {
                        missing.push(format!("{label}: {}", entries.display()));
                        continue;
                    };
                    let listed = list
                        .lines()
                        .any(|line| line.split_whitespace().next() == Some(variant.entry));
                    if !listed {
                        missing.push(format!(
                            "{label}: {} is not listed in {}",
                            variant.entry,
                            entries.display()
                        ));
                        continue;
                    }
                    if binaries {
                        let path = dir.join(format!("{stem}.{}.{}", variant.entry, target.extension()));
                        if fs::metadata(&path).is_ok_and(|meta| meta.len() > 16) {
                            checked += 1;
                        } else {
                            missing.push(format!("{label}: {}", path.display()));
                        }
                    } else {
                        checked += 1;
                    }
                }
            }
        }
    }
    if missing.is_empty() {
        println!("verified {checked} module(s) for {targets:?} in {}", dir.display());
        Ok(())
    } else {
        for line in &missing {
            eprintln!("missing {line}");
        }
        Err(format!("{} module(s) missing from {}", missing.len(), dir.display()).into())
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    match parse_args()? {
        Mode::Print => run_print(),
        Mode::Check => run_check(),
        Mode::Verify { dir, targets, binaries } => verify_dir(&dir, &targets, binaries),
    }
}
