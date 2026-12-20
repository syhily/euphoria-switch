pub fn exact_prep_wgsl(mode: u32) -> &'static str {
    match mode {
        0 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_0.wgsl")),
        1 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_1.wgsl")),
        2 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_2.wgsl")),
        3 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_3.wgsl")),
        4 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_4.wgsl")),
        5 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_5.wgsl")),
        6 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_6.wgsl")),
        7 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_7.wgsl")),
        8 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_8.wgsl")),
        9 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_9.wgsl")),
        10 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_10.wgsl")),
        11 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_11.wgsl")),
        12 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_12.wgsl")),
        13 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_13.wgsl")),
        14 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_14.wgsl")),
        15 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_15.wgsl")),
        16 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_16.wgsl")),
        17 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_17.wgsl")),
        18 => include_str!(concat!(env!("OUT_DIR"), "/exact_prep_18.wgsl")),
        _ => unreachable!("blend mode out of range"),
    }
}

pub fn exact_main_wgsl(mode: u32) -> &'static str {
    match mode {
        0 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_0.wgsl")),
        1 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_1.wgsl")),
        2 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_2.wgsl")),
        3 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_3.wgsl")),
        4 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_4.wgsl")),
        5 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_5.wgsl")),
        6 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_6.wgsl")),
        7 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_7.wgsl")),
        8 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_8.wgsl")),
        9 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_9.wgsl")),
        10 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_10.wgsl")),
        11 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_11.wgsl")),
        12 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_12.wgsl")),
        13 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_13.wgsl")),
        14 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_14.wgsl")),
        15 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_15.wgsl")),
        16 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_16.wgsl")),
        17 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_17.wgsl")),
        18 => include_str!(concat!(env!("OUT_DIR"), "/exact_main_18.wgsl")),
        _ => unreachable!("blend mode out of range"),
    }
}

pub fn exact_sample_wgsl() -> &'static str {
    include_str!(concat!(env!("OUT_DIR"), "/exact_sample.wgsl"))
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
