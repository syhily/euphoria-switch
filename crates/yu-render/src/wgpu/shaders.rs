pub fn exact_compose_wgsl() -> &'static str {
    include_str!(concat!(env!("OUT_DIR"), "/exact_compose.wgsl"))
}

pub(crate) const QUAD: &str = include_str!("shaders/quad.wgsl");

pub(crate) const TRANSITION_PSC: &str = include_str!("shaders/transition_psc.wgsl");

pub(crate) const TRANSITION_MASK_NORMAL: &str = include_str!("shaders/transition_mask_normal.wgsl");

pub(crate) const SCALE_PSB: &str = include_str!("shaders/scale_psb.wgsl");

pub(crate) const SCALE_PSA: &str = include_str!("shaders/scale_psa.wgsl");

pub(crate) const PAINT: &str = include_str!("shaders/paint.wgsl");

pub(crate) const LERP: &str = include_str!("shaders/lerp.wgsl");

pub(crate) const TRANSITION: &str = include_str!("shaders/transition.wgsl");

pub(crate) const MERGE: &str = include_str!("shaders/merge.wgsl");

pub(crate) const COMPOSITE: &str = include_str!("shaders/composite.wgsl");

pub(crate) const TRANSFORM: &str = include_str!("shaders/transform.wgsl");

pub(crate) const RESAMPLE: &str = include_str!("shaders/resample.wgsl");
