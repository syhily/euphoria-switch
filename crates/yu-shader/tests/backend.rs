#![allow(clippy::unwrap_used)]

use naga::ShaderStage;
use naga::back::PipelineConstants;
use yu_shader::backend::msl;
use yu_shader::layouts;

fn emit_msl(
    wgsl: &str,
    stage: ShaderStage,
    name: &str,
    overrides: &[(&str, f64)],
    groups: Vec<Vec<wgpu_types::BindGroupLayoutEntry>>,
) -> String {
    let module = naga::front::wgsl::parse_str(wgsl).expect("parse WGSL");
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("validate WGSL");
    let constants: PipelineConstants = overrides
        .iter()
        .map(|(key, value)| ((*key).to_string(), *value))
        .collect();
    let (module, info) =
        naga::back::pipeline_constants::process_overrides(&module, &info, Some((stage, name)), &constants)
            .expect("process overrides");
    msl::write(
        &module,
        &info,
        stage,
        name,
        &yu_shader::backend::Layout {
            groups,
            vertex_buffers: false,
        },
    )
    .expect("write MSL")
    .text
}

#[test]
fn hides_constants_unused_by_selected_entry_point() {
    let wgsl = yu_shader::shaders::TRANSFORM;
    let groups = vec![layouts::transform_entries()];
    let vs_source = emit_msl(wgsl, ShaderStage::Vertex, "vs_main", &[], groups.clone());
    assert!(!vs_source.contains("PERM"), "{vs_source}");

    let fs_source = emit_msl(wgsl, ShaderStage::Fragment, "fs_main", &[], groups);
    assert!(fs_source.contains("PERM"), "{fs_source}");
}

#[test]
fn folds_quad_src_mode_variants_into_distinct_fragment_sources() {
    let wgsl = yu_shader::shaders::QUAD;
    let groups = vec![layouts::quad_entries()];
    let s3 = emit_msl(
        wgsl,
        ShaderStage::Fragment,
        "fs_main",
        &[("SRC_MODE", 3.0)],
        groups.clone(),
    );
    let s4 = emit_msl(wgsl, ShaderStage::Fragment, "fs_main", &[("SRC_MODE", 4.0)], groups);
    assert_ne!(s3, s4);
    assert!(!s3.contains("SRC_MODE"), "{s3}");
}

#[test]
fn keeps_constants_used_by_callee_function() {
    let wgsl = r#"
const SHARED: u32 = 7u;
const CALLEE_ONLY: u32 = 3u;
const UNUSED: u32 = 9u;

fn helper(x: u32) -> u32 {
    return x + CALLEE_ONLY;
}

fn unused_fn(x: u32) -> u32 {
    return x + UNUSED;
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    let v = helper(SHARED);
    return vec4<f32>(f32(v));
}
"#;
    let source = emit_msl(wgsl, ShaderStage::Fragment, "fs_main", &[], Vec::new());
    assert!(source.contains("constant uint SHARED"), "{source}");
    assert!(source.contains("constant uint CALLEE_ONLY"), "{source}");
    assert!(!source.contains("constant uint UNUSED"), "{source}");
}
