pub const QUAD: &str = include_str!("../shaders/quad.wgsl");
pub const GLYPH_MASK: &str = include_str!("../shaders/glyph_mask.wgsl");
pub const SCALE_PSB: &str = include_str!("../shaders/scale_psb.wgsl");
pub const SCALE_PSA: &str = include_str!("../shaders/scale_psa.wgsl");
pub const PAINT: &str = include_str!("../shaders/paint.wgsl");
pub const LERP: &str = include_str!("../shaders/lerp.wgsl");
pub const TRANSITION: &str = include_str!("../shaders/transition.wgsl");
pub const MERGE: &str = include_str!("../shaders/merge.wgsl");
pub const COMPOSITE: &str = include_str!("../shaders/composite.wgsl");
pub const TRANSFORM: &str = include_str!("../shaders/transform.wgsl");
pub const RESAMPLE: &str = include_str!("../shaders/resample.wgsl");
pub const PRESENT: &str = include_str!("../shaders/present.wgsl");
pub const SIZE4: &str = include_str!("../shaders/size4.wgsl");
pub const ROTATE: &str = include_str!("../shaders/rotate.wgsl");

pub const EXACT_COMPOSE: &str = concat!(
    include_str!("../shaders/exact_compose_head.wgsl"),
    "\n",
    include_str!("../shaders/exact_qword_kernels.wgsl"),
    "\n",
    include_str!("../shaders/exact_compose_tail.wgsl"),
    "\n",
);
