use std::path::Path;

use yu_shader::backend::Target;
use yu_shader::pack;
use yu_shader::plan;
use yu_shader::plan::Program;
use yu_shader::plan::StageVariant;

pub(crate) struct LoadedStage {
    pub variant: &'static StageVariant,
    pub module: wgpu::ShaderModule,
}

#[derive(Default)]
pub(crate) struct LoadReport {
    pub loaded: Vec<LoadedStage>,
    pub missing: Vec<&'static StageVariant>,
    pub plan_hash: Option<String>,
}

pub(crate) fn load_program(device: &wgpu::Device, dir: &Path, target: Target, program: Program) -> LoadReport {
    let mut report = LoadReport::default();
    let label = plan::program_spec(program).name;
    let mut stems: Vec<(String, Vec<&'static StageVariant>)> = Vec::new();
    for variant in plan::stages_of(program) {
        let stem = variant.desktop_stem();
        match stems.iter_mut().find(|(existing, _)| *existing == stem) {
            Some((_, group)) => group.push(variant),
            None => stems.push((stem, vec![variant])),
        }
    }
    for (stem, group) in stems {
        let Ok(list) = std::fs::read_to_string(dir.join(format!("{stem}.entries"))) else {
            report.missing.extend(group);
            continue;
        };
        let entries = pack::parse_entries(&list);
        if entries.plan_hash.is_some() {
            report.plan_hash = entries.plan_hash;
        }
        let mut covered = vec![false; group.len()];
        for row in entries.rows {
            let Some((index, _)) = group.iter().enumerate().find(|(_, variant)| variant.entry == row.name) else {
                continue;
            };
            if let Some(module) = load_entry_module(device, dir, target, label, &stem, &row.name, row.workgroup) {
                report.loaded.push(LoadedStage {
                    variant: group[index],
                    module,
                });
                covered[index] = true;
            }
        }
        report.missing.extend(
            group
                .into_iter()
                .zip(covered)
                .filter(|(_, hit)| !hit)
                .map(|(variant, _)| variant),
        );
    }
    report
}

fn load_entry_module(
    device: &wgpu::Device,
    dir: &Path,
    target: Target,
    label: &str,
    stem: &str,
    entry_point: &str,
    workgroup_size: (u32, u32, u32),
) -> Option<wgpu::ShaderModule> {
    if !device.features().contains(wgpu::Features::PASSTHROUGH_SHADERS) {
        return None;
    }
    let bytes = std::fs::read(dir.join(format!("{stem}.{entry_point}.{}", target.extension()))).ok()?;
    let entry_points = [wgpu::PassthroughShaderEntryPoint {
        name: std::borrow::Cow::Borrowed(entry_point),
        workgroup_size,
    }];
    let mut descriptor = wgpu::ShaderModuleDescriptorPassthrough {
        label: Some(label),
        entry_points: std::borrow::Cow::Borrowed(&entry_points),
        ..Default::default()
    };
    match target {
        Target::Hlsl => descriptor.dxil = Some(bytes.into()),
        Target::Msl => descriptor.metallib = Some(bytes.into()),
        Target::Spirv => {
            if bytes.len() % 4 != 0 || bytes.len() < 20 {
                return None;
            }
            let words: Vec<u32> = bytes
                .chunks_exact(4)
                .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            descriptor.spirv = Some(words.into());
        }
        Target::Glsl => return None,
    }
    unsafe {
        // SAFETY: each module was compiled offline from the matching WGSL entry point with dxc, Apple's
        // metal/metallib tools, or naga spv-out using wgpu binding remapping, and all referencing pipelines
        // use an explicit wgpu pipeline layout.
        Some(device.create_shader_module_passthrough(descriptor))
    }
}
