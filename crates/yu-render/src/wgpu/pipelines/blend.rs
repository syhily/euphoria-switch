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

pub fn blend_state(mode: BlendMode, pixel_alpha: bool) -> wgpu::BlendState {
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
    let (mode, _) = quad_blend_key(mode, pixel_alpha);
    match mode {
        BlendMode::Add => wgpu::BlendState {
            color: color(BlendFactor::SrcAlpha, BlendFactor::One, BlendOperation::Add),
            alpha: color(BlendFactor::Zero, BlendFactor::One, BlendOperation::Add),
        },
        BlendMode::Subtract => wgpu::BlendState {
            color: color(
                BlendFactor::OneMinusDst,
                BlendFactor::OneMinusSrcAlpha,
                BlendOperation::Add,
            ),
            ..keep_dst_alpha
        },
        BlendMode::Multiply => wgpu::BlendState {
            color: color(BlendFactor::Dst, BlendFactor::Zero, BlendOperation::Add),
            ..keep_dst_alpha
        },
        BlendMode::Screen => both(BlendFactor::OneMinusDst, BlendFactor::One, BlendOperation::Add),
        BlendMode::Lighten => wgpu::BlendState {
            color: color(BlendFactor::One, BlendFactor::One, BlendOperation::Max),
            ..keep_dst_alpha
        },
        BlendMode::Darken => wgpu::BlendState {
            color: color(BlendFactor::One, BlendFactor::One, BlendOperation::Min),
            ..keep_dst_alpha
        },
        BlendMode::Exclusion => wgpu::BlendState {
            color: color(BlendFactor::OneMinusDst, BlendFactor::OneMinusSrc, BlendOperation::Add),
            ..keep_dst_alpha
        },
        _ => both(
            BlendFactor::SrcAlpha,
            BlendFactor::OneMinusSrcAlpha,
            BlendOperation::Add,
        ),
    }
}

pub fn src_mode(mode: BlendMode, pixel_alpha: bool) -> u32 {
    let (mode, pixel_alpha) = quad_blend_key(mode, pixel_alpha);
    match (mode, pixel_alpha) {
        (BlendMode::Normal | BlendMode::Add, false) => 0,
        (BlendMode::Normal, true) | (BlendMode::Add, true) => 1,
        (BlendMode::Subtract, false) => 3,
        (BlendMode::Subtract, true) => 4,
        (BlendMode::Multiply, false) => 5,
        (BlendMode::Screen, false) => 6,
        (BlendMode::Screen, true) => 7,
        (BlendMode::Lighten, false) => 8,
        (BlendMode::Lighten, true) => 9,
        (BlendMode::Darken, false) => 10,
        (BlendMode::Darken, true) => 11,
        (BlendMode::Multiply, true) => 12,
        (BlendMode::Exclusion, false) => 6,
        (BlendMode::Exclusion, true) => 7,
        _ => 0,
    }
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
