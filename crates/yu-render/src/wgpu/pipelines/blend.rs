use wgpu::BlendComponent;
use wgpu::BlendFactor;
use wgpu::BlendOperation;
use yu_gfx::BlendMode;

pub(crate) fn quad_blend_key(mode: BlendMode, pixel_alpha: bool) -> (BlendMode, bool) {
    match mode {
        BlendMode::Normal
        | BlendMode::Add
        | BlendMode::Subtract
        | BlendMode::Multiply
        | BlendMode::Screen
        | BlendMode::Lighten
        | BlendMode::Darken
        | BlendMode::Exclusion => (mode, pixel_alpha),
        _ => (BlendMode::Normal, false),
    }
}

pub(crate) struct QuadMode {
    pub(crate) src_mode: u32,
    pub(crate) blend: wgpu::BlendState,
}

pub(crate) fn quad_mode(mode: BlendMode, pixel_alpha: bool) -> QuadMode {
    let (mode, pixel_alpha) = quad_blend_key(mode, pixel_alpha);
    let color = |src_factor, dst_factor, operation| BlendComponent {
        src_factor,
        dst_factor,
        operation,
    };
    let both = |src_factor, dst_factor, operation| wgpu::BlendState {
        color: color(src_factor, dst_factor, operation),
        alpha: color(src_factor, dst_factor, operation),
    };
    let keep_dst_alpha = wgpu::BlendState {
        alpha: color(BlendFactor::Zero, BlendFactor::One, BlendOperation::Add),
        ..both(BlendFactor::Zero, BlendFactor::One, BlendOperation::Add)
    };
    let over = || {
        both(
            BlendFactor::SrcAlpha,
            BlendFactor::OneMinusSrcAlpha,
            BlendOperation::Add,
        )
    };
    let add = || wgpu::BlendState {
        color: color(BlendFactor::SrcAlpha, BlendFactor::One, BlendOperation::Add),
        alpha: color(BlendFactor::Zero, BlendFactor::One, BlendOperation::Add),
    };
    let subtract = || wgpu::BlendState {
        color: color(
            BlendFactor::OneMinusDst,
            BlendFactor::OneMinusSrcAlpha,
            BlendOperation::Add,
        ),
        ..keep_dst_alpha
    };
    let multiply = || wgpu::BlendState {
        color: color(BlendFactor::Dst, BlendFactor::Zero, BlendOperation::Add),
        ..keep_dst_alpha
    };
    let screen = || both(BlendFactor::OneMinusDst, BlendFactor::One, BlendOperation::Add);
    let lighten = || wgpu::BlendState {
        color: color(BlendFactor::One, BlendFactor::One, BlendOperation::Max),
        ..keep_dst_alpha
    };
    let darken = || wgpu::BlendState {
        color: color(BlendFactor::One, BlendFactor::One, BlendOperation::Min),
        ..keep_dst_alpha
    };
    let exclusion = || wgpu::BlendState {
        color: color(BlendFactor::OneMinusDst, BlendFactor::OneMinusSrc, BlendOperation::Add),
        ..keep_dst_alpha
    };
    let quad = |src_mode, blend| QuadMode { src_mode, blend };
    match (mode, pixel_alpha) {
        (BlendMode::Normal, false) => quad(0, over()),
        (BlendMode::Normal, true) => quad(1, over()),
        (BlendMode::Add, false) => quad(0, add()),
        (BlendMode::Add, true) => quad(1, add()),
        (BlendMode::Subtract, false) => quad(3, subtract()),
        (BlendMode::Subtract, true) => quad(4, subtract()),
        (BlendMode::Multiply, false) => quad(5, multiply()),
        (BlendMode::Multiply, true) => quad(12, multiply()),
        (BlendMode::Screen, false) => quad(6, screen()),
        (BlendMode::Screen, true) => quad(7, screen()),
        (BlendMode::Lighten, false) => quad(8, lighten()),
        (BlendMode::Lighten, true) => quad(9, lighten()),
        (BlendMode::Darken, false) => quad(10, darken()),
        (BlendMode::Darken, true) => quad(11, darken()),
        (BlendMode::Exclusion, false) => quad(6, exclusion()),
        (BlendMode::Exclusion, true) => quad(7, exclusion()),
        _ => quad(0, over()),
    }
}

pub fn blend_state(mode: BlendMode, pixel_alpha: bool) -> wgpu::BlendState {
    quad_mode(mode, pixel_alpha).blend
}

pub fn src_mode(mode: BlendMode, pixel_alpha: bool) -> u32 {
    quad_mode(mode, pixel_alpha).src_mode
}

pub fn glyph_over_blend_state() -> wgpu::BlendState {
    let color = |src_factor, dst_factor, operation| BlendComponent {
        src_factor,
        dst_factor,
        operation,
    };
    wgpu::BlendState {
        color: color(
            BlendFactor::SrcAlpha,
            BlendFactor::OneMinusSrcAlpha,
            BlendOperation::Add,
        ),
        alpha: color(BlendFactor::One, BlendFactor::OneMinusSrcAlpha, BlendOperation::Add),
    }
}

pub fn constant_blend_state() -> wgpu::BlendState {
    let color = |src_factor, dst_factor, operation| BlendComponent {
        src_factor,
        dst_factor,
        operation,
    };
    wgpu::BlendState {
        color: color(
            BlendFactor::Constant,
            BlendFactor::OneMinusConstant,
            BlendOperation::Add,
        ),
        alpha: color(BlendFactor::One, BlendFactor::OneMinusConstant, BlendOperation::Add),
    }
}
