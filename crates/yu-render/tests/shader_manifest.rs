#![allow(clippy::unwrap_used)]
#![cfg(feature = "backend-wgpu")]

use yu_render::wgpu::shader_specs::collect_program_stages;
use yu_render::wgpu::shader_specs::pipeline_programs;

#[test]
fn shader_program_collection_is_deterministic() {
    let programs = pipeline_programs();
    let a = collect_program_stages(&programs).expect("first pass");
    let b = collect_program_stages(&programs).expect("second pass");
    let keys_a: Vec<_> = a.iter().map(|s| &s.key).collect();
    let keys_b: Vec<_> = b.iter().map(|s| &s.key).collect();
    assert_eq!(keys_a, keys_b);
    let exact = programs.iter().find(|p| p.name == "exact compose").unwrap();
    let entries = naga::front::wgsl::parse_str(exact.wgsl).unwrap().entry_points;
    let declared: std::collections::BTreeSet<_> = entries.iter().map(|ep| ep.name.as_str()).collect();
    let packaged: std::collections::BTreeSet<_> = exact.stages.iter().map(|s| s.entry_point).collect();
    assert_eq!(declared, packaged);
    assert_eq!(
        collect_program_stages(std::slice::from_ref(exact)).unwrap().len(),
        declared.len()
    );
    assert_eq!(keys_a.len(), 28 + declared.len());
}
