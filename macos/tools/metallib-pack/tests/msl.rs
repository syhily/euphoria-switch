#![allow(clippy::unwrap_used)]

use metallib_pack::entry_point_index;
use metallib_pack::hide_unused_constants;
use naga::back::msl;

fn emit_msl(wgsl: &str, stage: naga::ShaderStage, name: &str, overrides: &[(&str, f64)]) -> String {
    let mut module = naga::front::wgsl::parse_str(wgsl).expect("parse WGSL");
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("validate WGSL");
    let (processed, processed_info) = if overrides.is_empty() {
        (module.clone(), info)
    } else {
        let map: naga::back::PipelineConstants = overrides
            .iter()
            .map(|(key, value)| ((*key).to_string(), *value))
            .collect();
        let (cm, ci) = naga::back::pipeline_constants::process_overrides(&module, &info, Some((stage, name)), &map)
            .expect("process overrides");
        (cm.into_owned(), ci.into_owned())
    };
    module = processed;
    let ep_index = entry_point_index(&module, stage, name);
    hide_unused_constants(&mut module, &processed_info, ep_index);

    let (source, _) = msl::write_string(
        &module,
        &processed_info,
        &msl::Options::default(),
        &msl::PipelineOptions {
            entry_point: Some((stage, name.to_string())),
            ..Default::default()
        },
    )
    .expect("write MSL");
    source
}

#[test]
fn hides_constants_unused_by_selected_entry_point() {
    let wgsl = yu_shader::shaders::TRANSFORM;
    let vs_source = emit_msl(wgsl, naga::ShaderStage::Vertex, "vs_main", &[]);
    assert!(!vs_source.contains("PERM"), "{vs_source}");

    let fs_source = emit_msl(wgsl, naga::ShaderStage::Fragment, "fs_main", &[]);
    assert!(fs_source.contains("PERM"), "{fs_source}");
}

#[test]
fn folds_quad_src_mode_variants_into_distinct_fragment_sources() {
    let wgsl = yu_shader::shaders::QUAD;
    let s2 = emit_msl(wgsl, naga::ShaderStage::Fragment, "fs_main", &[("SRC_MODE", 3.0)]);
    let s3 = emit_msl(wgsl, naga::ShaderStage::Fragment, "fs_main", &[("SRC_MODE", 4.0)]);
    assert_ne!(s2, s3);
    assert!(!s2.contains("SRC_MODE"), "{s2}");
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
    let source = emit_msl(wgsl, naga::ShaderStage::Fragment, "fs_main", &[]);
    assert!(source.contains("constant uint SHARED"), "{source}");
    assert!(source.contains("constant uint CALLEE_ONLY"), "{source}");
    assert!(!source.contains("constant uint UNUSED"), "{source}");
}
