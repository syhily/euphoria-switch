#![allow(clippy::unwrap_used)]
#![cfg(feature = "backend-wgpu")]

use std::collections::BTreeSet;
use std::path::Path;

use yu_render::wgpu::shader_specs::collect_program_stages;
use yu_render::wgpu::shader_specs::pipeline_programs;

#[test]
fn every_pipeline_stage_key_is_precompiled_in_shipped_manifest() {
    let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../switch/shaders/manifest.tsv");
    let manifest = std::fs::read_to_string(&manifest_path).expect("read switch/shaders/manifest.tsv");
    let mut shipped = BTreeSet::new();
    for line in manifest.lines() {
        let (key, name) = line.split_once('\t').expect("key<TAB>file line");
        assert_eq!(key.len(), 64, "manifest key is a sha256 hex digest");
        assert!(name.ends_with(".dksh"));
        assert!(shipped.insert(key.to_string()), "duplicate key {key} in manifest");
    }

    let stages = collect_program_stages(&pipeline_programs()).expect("collect all pipeline stage programs");
    assert!(
        stages.len() >= 15,
        "expected all render pipeline stages, got {}",
        stages.len()
    );
    let current: BTreeSet<String> = stages.iter().map(|s| s.key.clone()).collect();
    let missing: Vec<_> = current.difference(&shipped).collect();
    let stale: Vec<_> = shipped.difference(&current).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "precompiled shader manifest out of sync: missing={} stale={}; run switch/uam/docker-build.sh",
        missing.len(),
        stale.len()
    );
}

#[test]
fn shader_program_collection_is_deterministic() {
    let programs = pipeline_programs();
    let a = collect_program_stages(&programs).expect("first pass");
    let b = collect_program_stages(&programs).expect("second pass");
    let keys_a: Vec<_> = a.iter().map(|s| &s.key).collect();
    let keys_b: Vec<_> = b.iter().map(|s| &s.key).collect();
    assert_eq!(keys_a, keys_b);
}
