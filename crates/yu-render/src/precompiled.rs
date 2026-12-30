use std::path::Path;

use yu_shader::plan;
use yu_shader::plan::Program;
use yu_shader::plan::StageVariant;

#[derive(Clone, Copy)]
pub(crate) enum Format {
    Dxil,
    Metallib,
    Spirv,
}

impl Format {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Dxil => "DXIL",
            Self::Metallib => "Metal",
            Self::Spirv => "SPIR-V",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Dxil => "dxil",
            Self::Metallib => "metallib",
            Self::Spirv => "spv",
        }
    }
}

pub(crate) struct LoadedStage {
    pub entry_name: String,
    pub variant: &'static StageVariant,
    pub module: wgpu::ShaderModule,
}

#[derive(Default)]
pub(crate) struct LoadReport {
    pub loaded: Vec<LoadedStage>,
    pub missing: Vec<&'static StageVariant>,
    pub plan_hash: Option<String>,
}

struct EntryRow {
    name: String,
    workgroup: (u32, u32, u32),
}

fn parse_entries(text: &str) -> (Option<String>, Vec<EntryRow>) {
    let mut plan_hash = None;
    let mut rows = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some(hash) = line.strip_prefix("# plan=") {
            plan_hash = Some(hash.trim().to_string());
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        let Some(name) = parts.first().copied() else { continue };
        let workgroup = if parts.len() >= 4 {
            (
                parts[1].parse().unwrap_or(1),
                parts[2].parse().unwrap_or(1),
                parts[3].parse().unwrap_or(1),
            )
        } else {
            (1, 1, 1)
        };
        rows.push(EntryRow {
            name: name.to_string(),
            workgroup,
        });
    }
    (plan_hash, rows)
}

pub(crate) fn load_program(device: &wgpu::Device, dir: &Path, format: Format, program: Program) -> LoadReport {
    let mut report = LoadReport::default();
    let label = plan::program_spec(program).name;
    let mut stems: Vec<(String, Vec<&'static StageVariant>)> = Vec::new();
    for variant in plan::stages_of(program) {
        let stem = plan::desktop_stem(variant);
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
        let (hash, rows) = parse_entries(&list);
        if hash.is_some() {
            report.plan_hash = hash;
        }
        let mut covered = vec![false; group.len()];
        for row in rows {
            let Some((index, _)) = group.iter().enumerate().find(|(_, variant)| variant.entry == row.name) else {
                continue;
            };
            if let Some(module) = load_entry_module(device, dir, format, label, &stem, &row.name, row.workgroup) {
                report.loaded.push(LoadedStage {
                    entry_name: row.name,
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
    format: Format,
    label: &str,
    stem: &str,
    entry_point: &str,
    workgroup_size: (u32, u32, u32),
) -> Option<wgpu::ShaderModule> {
    if !device.features().contains(wgpu::Features::PASSTHROUGH_SHADERS) {
        return None;
    }
    let bytes = std::fs::read(dir.join(format!("{stem}.{entry_point}.{}", format.extension()))).ok()?;
    let entry_points = [wgpu::PassthroughShaderEntryPoint {
        name: std::borrow::Cow::Borrowed(entry_point),
        workgroup_size,
    }];
    let mut descriptor = wgpu::ShaderModuleDescriptorPassthrough {
        label: Some(label),
        entry_points: std::borrow::Cow::Borrowed(&entry_points),
        ..Default::default()
    };
    match format {
        Format::Dxil => descriptor.dxil = Some(bytes.into()),
        Format::Metallib => descriptor.metallib = Some(bytes.into()),
        Format::Spirv => {
            if bytes.len() % 4 != 0 || bytes.len() < 20 {
                return None;
            }
            let words: Vec<u32> = bytes
                .chunks_exact(4)
                .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            descriptor.spirv = Some(words.into());
        }
    }
    unsafe {
        // SAFETY: each module was compiled offline from the matching WGSL entry point with dxc, Apple's
        // metal/metallib tools, or naga spv-out using wgpu binding remapping, and all referencing pipelines
        // use an explicit wgpu pipeline layout.
        Some(device.create_shader_module_passthrough(descriptor))
    }
}
