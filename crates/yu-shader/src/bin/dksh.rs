use yu_shader::compile as uam;

use std::path::PathBuf;

use naga::back::glsl::BindingMap;
use naga::back::pipeline_constants::process_overrides;
use naga::valid::{Capabilities, ValidationFlags, Validator};
use sha2::{Digest, Sha256};

const OVERRIDE_VALUES: &[(&str, &[f64])] = &[
    ("SRC_MODE", &[0.0, 1.0, 2.0, 3.0]),
    ("OPAQUE_TEX", &[0.0, 1.0]),
];

fn variants(module: &naga::Module) -> Result<Vec<naga::back::PipelineConstants>, String> {
    let names: Vec<&str> = module
        .overrides
        .iter()
        .filter_map(|(_, o)| o.name.as_deref())
        .collect();
    let mut result = vec![naga::back::PipelineConstants::new()];
    for name in names {
        let values = OVERRIDE_VALUES
            .iter()
            .find(|(candidate, _)| *candidate == name)
            .map(|(_, values)| *values)
            .ok_or_else(|| {
                format!("unknown shader override `{name}`; add its value domain to OVERRIDE_VALUES")
            })?;
        let mut next = Vec::new();
        for base in &result {
            for value in values {
                let mut map = base.clone();
                map.insert(name.to_string(), *value);
                next.push(map);
            }
        }
        result = next;
    }
    Ok(result)
}

fn kind_of(module: &naga::Module, var: &naga::GlobalVariable) -> Option<u8> {
    match var.space {
        naga::AddressSpace::Uniform => Some(0),
        naga::AddressSpace::Storage { .. } => Some(1),
        naga::AddressSpace::Handle => match &module.types[var.ty].inner {
            naga::TypeInner::Image { class, .. } => Some(match class {
                naga::ImageClass::Storage { .. } => 4,
                _ => 2,
            }),
            naga::TypeInner::Sampler { .. } => Some(3),
            _ => None,
        },
        _ => None,
    }
}

fn binding_map(module: &naga::Module) -> BindingMap {
    let mut counts = [0u8; 5];
    let mut map = BindingMap::default();
    let mut resources: Vec<_> = module
        .global_variables
        .iter()
        .filter_map(|(handle, var)| Some((var.binding?, kind_of(module, var)?, handle)))
        .collect();
    resources.sort_by_key(|(b, _, _)| (b.group, b.binding));
    for (binding, kind, _) in resources {
        map.insert(binding, counts[kind as usize]);
        counts[kind as usize] += 1;
    }
    map
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let out = PathBuf::from(args.get(1).map(String::as_str).unwrap_or("target/dksh"));
    let src = PathBuf::from(
        args.get(2)
            .map(String::as_str)
            .unwrap_or("../yu-render/src/wgpu/shaders"),
    );
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut manifest = String::new();
    let mut compiled = 0usize;

    let mut files: Vec<_> = std::fs::read_dir(&src)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("wgsl"))
        .collect();
    files.sort();
    for file in files {
        let wgsl = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let parsed =
            naga::front::wgsl::parse_str(&wgsl).map_err(|e| format!("{}: {e}", file.display()))?;
        let info = Validator::new(ValidationFlags::all(), Capabilities::all())
            .validate(&parsed)
            .map_err(|e| format!("{}: {e}", file.display()))?;
        let map = binding_map(&parsed);
        for cmap in variants(&parsed)? {
            for ep in &parsed.entry_points {
                let uam_stage = match ep.stage {
                    naga::ShaderStage::Vertex => uam::Stage::Vertex,
                    naga::ShaderStage::Fragment => uam::Stage::Fragment,
                    naga::ShaderStage::Compute => uam::Stage::Compute,
                    _ => continue,
                };
                let (module, info) =
                    process_overrides(&parsed, &info, Some((ep.stage, ep.name.as_str())), &cmap)
                        .map_err(|e| format!("{}: {e}", file.display()))?;
                let glsl =
                    yu_shader::write_glsl(&module, &info, ep.stage, &ep.name, map.clone(), true)
                        .map_err(|e| format!("{}: {e}", file.display()))?
                        .0;
                let dksh = uam::compile(uam_stage, &glsl)
                    .map_err(|e| format!("{}: {e}", file.display()))?;
                let mut hash = Sha256::new();
                hash.update(glsl.as_bytes());
                let key = format!("{:x}", hash.finalize());
                let name = format!("{key}.dksh");
                std::fs::write(out.join(&name), &dksh).map_err(|e| e.to_string())?;
                manifest.push_str(&format!("{key}\t{name}\n"));
                compiled += 1;
            }
        }
    }
    std::fs::write(out.join("manifest.tsv"), &manifest).map_err(|e| e.to_string())?;
    println!(
        "dksh: compiled {compiled} shader stages into {}",
        out.display()
    );
    Ok(())
}
