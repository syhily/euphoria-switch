#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use naga::ShaderStage;
use yu_render::core::exact::ExactKernel;
use yu_shader::backend::Target;
use yu_shader::backend::glsl::Sampling;
use yu_shader::plan;
use yu_shader::plan::Program;
use yu_shader::plan::StageVariant;

fn key_of(variant: &StageVariant, sampling: &mut Sampling) -> String {
    plan::deko3d_glsl(variant, sampling)
        .unwrap_or_else(|error| panic!("{}: {error}", variant.entry))
        .key
}

#[test]
fn stages_are_deterministic_and_unique() {
    let first = plan::stages().to_vec();
    let second = plan::stages().to_vec();
    assert_eq!(first, second);
    let mut seen = BTreeSet::new();
    for variant in &first {
        let key = (
            variant.program,
            variant.stage,
            variant.entry,
            format!("{:?}", variant.constants),
        );
        assert!(seen.insert(key.clone()), "duplicate stage {key:?}");
    }
    assert_eq!(plan::plan_hash(), plan::plan_hash());
    assert_eq!(plan::plan_hash().len(), 64);
    for spec in plan::programs() {
        assert_eq!(plan::program_spec(spec.program).name, spec.name);
        assert!(
            plan::stages_of(spec.program).count() >= 1,
            "{} has no stages",
            spec.name
        );
    }
}

#[test]
fn exact_compose_entries_follow_the_kernel_table() {
    let entries: Vec<&str> = ExactKernel::ALL.iter().map(|kernel| kernel.entry()).collect();
    assert_eq!(entries, plan::EXACT_COMPOSE_ENTRIES);
    let exact = plan::stages_of(Program::ExactCompose).collect::<Vec<_>>();
    assert_eq!(exact.len(), entries.len());
    for (variant, entry) in exact.iter().zip(entries) {
        assert_eq!(variant.entry, entry);
        assert_eq!(variant.stage, ShaderStage::Compute);
    }
}

#[test]
fn quad_variants_follow_src_modes_and_legacy_stems() {
    let fragment: Vec<f64> = plan::stages_of(Program::Quad)
        .filter(|variant| variant.stage == ShaderStage::Fragment)
        .map(|variant| variant.constants[0].1)
        .collect();
    let expected: Vec<f64> = plan::QUAD_SRC_MODES.iter().map(|mode| f64::from(*mode)).collect();
    assert_eq!(fragment, expected);
    assert!(
        !fragment.contains(&2.0),
        "src mode 2 is never requested and must not be compiled"
    );
    let stems: BTreeSet<String> = plan::stages_of(Program::Quad).map(StageVariant::desktop_stem).collect();
    assert_eq!(stems.len(), plan::QUAD_SRC_MODES.len());
    for mode in plan::QUAD_SRC_MODES {
        assert!(
            stems.iter().any(|stem| stem.ends_with(&format!("_src{mode}"))),
            "missing _src{mode}"
        );
    }
    for variant in plan::stages().iter().filter(|variant| variant.program != Program::Quad) {
        assert_eq!(
            variant.desktop_stem(),
            plan::fnv1a_hex(plan::program_spec(variant.program).wgsl)
        );
    }
    assert_eq!(plan::fnv1a_hex(""), "cbf29ce484222325");
    assert_eq!(plan::fnv1a_hex("a"), "af63dc4c8601ec8c");
}

#[test]
fn every_stage_validates_on_all_backends() {
    for target in Target::ALL {
        assert!(
            target.enabled(),
            "{target:?} code generation is not compiled into the test build"
        );
    }
    let mut failures = Vec::new();
    for variant in plan::stages() {
        if let Err(errors) = plan::validate(variant, &Target::ALL) {
            failures.extend(errors.into_iter().map(|error| {
                format!(
                    "{} / {}: {error}",
                    plan::program_spec(variant.program).name,
                    variant.entry
                )
            }));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn validate_reports_unknown_constants_and_entries() {
    let base = plan::stage(Program::Lerp, ShaderStage::Fragment, "fs_main", &[]).unwrap();
    let unknown_constant = StageVariant {
        constants: &[("NOT_AN_OVERRIDE", 1.0)],
        ..*base
    };
    let errors = plan::validate(&unknown_constant, &[Target::Glsl]).unwrap_err();
    assert!(
        errors.iter().any(|error| error.contains("NOT_AN_OVERRIDE")),
        "{errors:?}"
    );
    let unknown_entry = StageVariant {
        entry: "fs_missing",
        ..*base
    };
    let errors = plan::validate(&unknown_entry, &[Target::Glsl]).unwrap_err();
    assert!(errors.iter().any(|error| error.contains("fs_missing")), "{errors:?}");
    assert!(plan::stage(Program::Lerp, ShaderStage::Fragment, "fs_main", &[("SRC_MODE", 1.0)]).is_none());
}

#[test]
fn quad_hal_order_keys_match_the_plan() {
    for mode in plan::QUAD_SRC_MODES {
        let constants = [("SRC_MODE", f64::from(mode))];
        let vertex = plan::stage(Program::Quad, ShaderStage::Vertex, "vs_main", &constants).unwrap();
        let fragment = plan::stage(Program::Quad, ShaderStage::Fragment, "fs_main", &constants).unwrap();
        let mut shared = Sampling::default();
        let vertex_hal = key_of(vertex, &mut shared);
        let fragment_hal = key_of(fragment, &mut shared);
        let mut fresh = Sampling::default();
        assert_eq!(vertex_hal, key_of(vertex, &mut fresh));
        let mut fresh = Sampling::default();
        assert_eq!(fragment_hal, key_of(fragment, &mut fresh));
    }
}

#[test]
fn deko3d_keys_are_content_addresses() {
    let mut keys = BTreeSet::new();
    for variant in plan::stages() {
        let mut sampling = Sampling::default();
        let stage = plan::deko3d_glsl(variant, &mut sampling).unwrap_or_else(|error| panic!("{error}"));
        assert!(!stage.text.is_empty());
        assert_eq!(stage.key, plan::sha256_hex(stage.text.as_bytes()));
        assert_eq!(stage.stage, variant.stage);
        keys.insert(stage.key);
    }
    assert!(keys.len() >= 35, "{} distinct GLSL keys", keys.len());
}

#[test]
fn glyph_mask_uses_two_bind_groups() {
    let spec = plan::program_spec(Program::GlyphMask);
    let groups = (spec.groups)();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0], yu_shader::layouts::quad_entries());
    assert_eq!(groups[1], yu_shader::layouts::glyph_tint_entries());
    assert!(spec.vertex_buffers);
}

#[test]
fn vertex_layout_matches_the_gpu_vertex() {
    use yu_render::wgpu::textures::Vertex;

    assert_eq!(yu_shader::layouts::VERTEX_STRIDE, Vertex::SIZE);
    assert_eq!(yu_shader::layouts::VERTEX_ATTRIBUTES.len(), 3);
    let offsets = [
        std::mem::offset_of!(Vertex, position),
        std::mem::offset_of!(Vertex, uv),
        std::mem::offset_of!(Vertex, alpha),
    ];
    for (attribute, offset) in yu_shader::layouts::VERTEX_ATTRIBUTES.iter().zip(offsets) {
        assert_eq!(attribute.offset, offset as u64);
    }
}
