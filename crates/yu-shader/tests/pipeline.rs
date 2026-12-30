#![allow(clippy::unwrap_used)]

use naga::ShaderStage;
use naga::back::PipelineConstants;
use yu_shader::backend::glsl::Options;
use yu_shader::backend::glsl::Sampling;
use yu_shader::backend::glsl::group_slots;
use yu_shader::backend::glsl::layout_binding_map;
use yu_shader::backend::glsl::write;

fn entries_for_sources(sources: &[(u32, u32, u32, wgpu_types::BindingType)]) -> Vec<wgpu_types::BindGroupLayoutEntry> {
    sources
        .iter()
        .map(|(binding, _kind, _count, ty)| wgpu_types::BindGroupLayoutEntry {
            binding: *binding,
            visibility: wgpu_types::ShaderStages::FRAGMENT,
            ty: *ty,
            count: None,
        })
        .collect()
}

#[test]
fn layout_binding_map_is_sorted_by_group_and_binding_like_layout_slots() {
    let tex_ty = wgpu_types::BindingType::Texture {
        sample_type: wgpu_types::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu_types::TextureViewDimension::D2,
        multisampled: false,
    };
    let sampler_ty = wgpu_types::BindingType::Sampler(wgpu_types::SamplerBindingType::Filtering);
    let group = entries_for_sources(&[
        (2, 0, 1, tex_ty),
        (0, 0, 1, tex_ty),
        (1, 0, 1, sampler_ty),
        (3, 0, 1, sampler_ty),
    ]);
    let slots = group_slots(Some(&group));
    let map = layout_binding_map([(0, group.as_slice())]);
    assert_eq!(slots[0], map[&naga::ResourceBinding { group: 0, binding: 0 }]);
    assert_eq!(slots[1], map[&naga::ResourceBinding { group: 0, binding: 1 }]);
    assert_eq!(slots[2], map[&naga::ResourceBinding { group: 0, binding: 2 }]);
    assert_eq!(slots[3], map[&naga::ResourceBinding { group: 0, binding: 3 }]);
    assert_eq!(slots[0], 0);
    assert_eq!(slots[2], 1);
    assert_eq!(slots[1], 0);
    assert_eq!(slots[3], 1);
}

const SHARED_TEX_WGSL: &str = r#"
@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp_a: sampler;
@group(0) @binding(2) var samp_b: sampler;

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let a = textureSampleLevel(tex, samp_a, pos.xy, 0.0);
    let b = textureSampleLevel(tex, samp_b, pos.xy, 0.0);
    return mix(a, b, 0.5);
}
"#;

#[test]
fn glsl_write_splits_shared_textures_deterministically() {
    let parsed = naga::front::wgsl::parse_str(SHARED_TEX_WGSL).expect("valid wgsl");
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&parsed)
        .expect("valid module");

    let group = vec![
        wgpu_types::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu_types::ShaderStages::FRAGMENT,
            ty: wgpu_types::BindingType::Texture {
                sample_type: wgpu_types::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu_types::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        },
        wgpu_types::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu_types::ShaderStages::FRAGMENT,
            ty: wgpu_types::BindingType::Sampler(wgpu_types::SamplerBindingType::Filtering),
            count: None,
        },
        wgpu_types::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu_types::ShaderStages::FRAGMENT,
            ty: wgpu_types::BindingType::Sampler(wgpu_types::SamplerBindingType::Filtering),
            count: None,
        },
    ];
    let slots = vec![group_slots(Some(&group))];
    let map = layout_binding_map([(0, group.as_slice())]);

    let mut sampling_a = Sampling::default();
    let a = write(
        &parsed,
        &info,
        ShaderStage::Fragment,
        Options {
            entry_point: "fs_main",
            constants: &PipelineConstants::new(),
            slots: &slots,
            base_binding_map: &map,
            zero_initialize_workgroup_memory: true,
            last_unit: 31,
            sampling: &mut sampling_a,
        },
    )
    .expect("build stage succeeds");

    let mut sampling_b = Sampling::default();
    let b = write(
        &parsed,
        &info,
        ShaderStage::Fragment,
        Options {
            entry_point: "fs_main",
            constants: &Default::default(),
            slots: &slots,
            base_binding_map: &map,
            zero_initialize_workgroup_memory: true,
            last_unit: 31,
            sampling: &mut sampling_b,
        },
    )
    .expect("build stage succeeds");

    assert_eq!(a.key, b.key);
    assert_eq!(a.text, b.text);
    assert!(
        a.text.contains("_group_65535_binding_0_fs"),
        "GLSL must contain the split texture binding"
    );
    assert_eq!(sampling_a.textures.len(), 2);
    let units: Vec<u8> = sampling_a.textures.iter().map(|(u, _, _)| *u).collect();
    assert_ne!(units[0], units[1]);
    assert!(!sampling_a.textures.is_empty());
    assert_eq!(sampling_a, sampling_b);
}
