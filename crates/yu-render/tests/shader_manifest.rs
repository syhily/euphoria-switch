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
    assert!(
        keys_a.len() >= 15,
        "expected all render pipeline stages, got {}",
        keys_a.len()
    );
}
