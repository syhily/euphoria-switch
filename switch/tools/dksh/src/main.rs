
use std::path::PathBuf;

use naga::back::glsl::BindingMap;
use naga::back::pipeline_constants::process_overrides;
use naga::valid::{Capabilities, ValidationFlags, Validator};
use sha2::{Digest, Sha256};

const SHADERS: [(&str, &[&[(&str, f64)]]); 13] = [
    ("quad.wgsl", &[
        &[],
        &[("SRC_MODE", 1.0)],
        &[("SRC_MODE", 2.0)],
        &[("SRC_MODE", 3.0)],
        &[("OPAQUE_TEX", 1.0)],
        &[("SRC_MODE", 1.0), ("OPAQUE_TEX", 1.0)],
        &[("SRC_MODE", 2.0), ("OPAQUE_TEX", 1.0)],
        &[("SRC_MODE", 3.0), ("OPAQUE_TEX", 1.0)],
    ]),
    ("merge.wgsl", &[&[]]),
    ("transition.wgsl", &[&[]]),
    ("transition_psc.wgsl", &[&[]]),
    ("transition_psd.wgsl", &[&[]]),
    ("scale_psa.wgsl", &[&[]]),
    ("scale_psb.wgsl", &[&[]]),
    ("text_glyph.wgsl", &[&[]]),
    ("resample.wgsl", &[&[]]),
    ("paint.wgsl", &[&[]]),
    ("composite.wgsl", &[&[]]),
    ("lerp.wgsl", &[&[]]),
    ("transform.wgsl", &[&[]]),
];

fn kind_of(module: &naga::Module, ty: naga::Handle<naga::Type>) -> u8 {
    match &module.types[ty].inner {
        naga::TypeInner::Image { class, .. } => match class {
            naga::ImageClass::Storage { .. } => 4,
            _ => 2,
        },
        naga::TypeInner::Sampler { .. } => 3,
        naga::TypeInner::Struct { .. } => 1,
        _ => 0,
    }
}

fn binding_map(module: &naga::Module) -> BindingMap {
    let mut counts = [0u8; 5];
    let mut map = BindingMap::default();
    let mut resources: Vec<_> = module
        .global_variables
        .iter()
        .filter_map(|(handle, var)| var.binding.map(|b| (b, kind_of(module, var.ty), handle)))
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
    let src = PathBuf::from(args.get(2).map(String::as_str).unwrap_or(
        "../../engine/crates/yu-render/src/wgpu/shaders",
    ));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut manifest = String::new();
    let mut compiled = 0usize;

    for (file, variants) in SHADERS {
        let wgsl = std::fs::read_to_string(src.join(file)).map_err(|e| e.to_string())?;
        for constants in variants {
            let parsed = naga::front::wgsl::parse_str(&wgsl).map_err(|e| e.to_string())?;
            let info = Validator::new(ValidationFlags::all(), Capabilities::all())
                .validate(&parsed)
                .map_err(|e| e.to_string())?;
            let mut cmap = naga::back::PipelineConstants::new();
            for (name, value) in *constants {
                if parsed.overrides.iter().any(|(_, o)| o.name.as_deref() == Some(*name)) {
                    cmap.insert((*name).to_string(), *value);
                }
            }
            for (stage, entry) in [
                (naga::ShaderStage::Vertex, "vs_main"),
                (naga::ShaderStage::Fragment, "fs_main"),
            ] {
                if !parsed.entry_points.iter().any(|ep| ep.name == entry && ep.stage == stage) {
                    continue;
                }
                let (module, info) = process_overrides(
                    &parsed,
                    &info,
                    Some((stage, entry)),
                    &cmap,
                )
                .map_err(|e| e.to_string())?;
                let map = binding_map(&module);
                let glsl = benilla_uam::write_glsl(&module, &info, stage, entry, map, false)
                    .map_err(|e| e.to_string())?
                    .0;
                let uam_stage = match stage {
                    naga::ShaderStage::Vertex => benilla_uam::Stage::Vertex,
                    naga::ShaderStage::Fragment => benilla_uam::Stage::Fragment,
                    _ => unreachable!(),
                };
                let dksh = benilla_uam::compile(uam_stage, &glsl).map_err(|e| e.to_string())?;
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
    println!("dksh: compiled {compiled} shader stages into {}", out.display());
    Ok(())
}
