use std::path::Path;

use crate::wgpu::pipelines::QUAD_SRC_MODES;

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

pub(crate) fn load_entries(
    device: &wgpu::Device,
    dir: &Path,
    format: Format,
    label: &str,
    wgsl: &str,
    key_suffix: Option<u32>,
) -> Vec<(String, Option<u32>, wgpu::ShaderModule)> {
    let hash = crate::wgpu::device::fnv1a_hex(wgsl);
    let stem = match key_suffix {
        Some(src_mode) => format!("{hash}_src{src_mode}"),
        None => hash.clone(),
    };
    let mut stems = vec![(stem, key_suffix)];
    if key_suffix.is_none() && label.contains("quad") {
        for mode in QUAD_SRC_MODES {
            stems.push((format!("{hash}_src{mode}"), Some(mode)));
        }
    }
    let mut loaded = Vec::new();
    for (stem, ks) in stems {
        let Ok(list) = std::fs::read_to_string(dir.join(format!("{stem}.entries"))) else {
            continue;
        };
        let mut count = 0usize;
        for line in list.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let parts: Vec<&str> = line.split_whitespace().collect();
            let Some(name) = parts.first().copied() else { continue };
            let wg = if parts.len() >= 4 {
                (
                    parts[1].parse::<u32>().unwrap_or(1),
                    parts[2].parse::<u32>().unwrap_or(1),
                    parts[3].parse::<u32>().unwrap_or(1),
                )
            } else {
                (1, 1, 1)
            };
            if let Some(module) = load_entry_module(device, dir, format, label, &stem, name, wg) {
                loaded.push((name.to_string(), ks, module));
                count += 1;
            }
        }
        if count > 0 {
            log::debug!(target: "yu-render", "loaded precompiled {} shader {stem} ({count})", format.name());
        }
    }
    loaded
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
