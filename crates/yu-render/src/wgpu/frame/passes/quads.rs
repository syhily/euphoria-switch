use yu_gfx::BlendMode;
use yu_gfx::Clear;
use yu_shader::plan::Program;

use crate::wgpu::frame::passes::Draw;
use crate::wgpu::frame::passes::DrawKind;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
use crate::wgpu::textures::Vertex;

pub(crate) struct QuadRectU32 {
    pub x: f64,
    pub y: f64,
    pub width: u32,
    pub height: u32,
    pub alpha: f32,
}

pub(crate) struct QuadRectF {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub alpha: f32,
}

pub(crate) struct SurfaceWrites<'a> {
    pub(crate) passes: &'a mut Vec<PlannedPass>,
    pub(crate) vertices: &'a mut Vec<Vertex>,
    pub(crate) aux: &'a mut Vec<wgpu::BindGroup>,
    pub(crate) views: &'a mut rustc_hash::FxHashMap<u64, wgpu::TextureView>,
    pub(crate) textures: &'a mut rustc_hash::FxHashMap<u64, wgpu::Texture>,
    pub(crate) keepalive: &'a mut rustc_hash::FxHashMap<u64, std::rc::Rc<TexRef>>,
}

impl SurfaceWrites<'_> {
    pub(crate) fn remember(&mut self, tex: &std::rc::Rc<TexRef>) {
        self.views.insert(tex.id, tex.view.clone());
        self.textures.insert(tex.id, tex.texture.clone());
        self.keepalive.insert(tex.id, tex.clone());
    }

    pub(crate) fn fullscreen(&mut self, target: &std::rc::Rc<TexRef>, bind: wgpu::BindGroup, program: Program) {
        self.remember(target);
        let index = self.aux.len() as u32;
        self.aux.push(bind);
        let mut pass = PlannedPass {
            target: Some(PlannedTarget::Surface(target.id)),
            load: true,
            ..PlannedPass::default()
        };
        pass.draws.push(Draw {
            blend: BlendMode::Normal,
            pixel_alpha: false,
            constant_blend: false,
            alpha: 1.0,
            texture_id: target.id,
            filter: FilterKind::Point,
            kind: DrawKind::Aux {
                bind_index: index,
                program,
            },
            exact: None,
            sig: None,
        });
        self.passes.push(pass);
    }
}

pub(crate) fn push_quad_uv(
    vertices: &mut Vec<Vertex>,
    dst_width: u32,
    dst_height: u32,
    params: QuadRectF,
    uv: [f32; 4],
) {
    let QuadRectF {
        x,
        y,
        width,
        height,
        alpha,
    } = params;
    let (x, width, uv) = if width < 0.0 {
        (x + width, -width, [uv[2], uv[1], uv[0], uv[3]])
    } else {
        (x, width, uv)
    };
    let (y, height, uv) = if height < 0.0 {
        (y + height, -height, [uv[0], uv[3], uv[2], uv[1]])
    } else {
        (y, height, uv)
    };
    if width == 0.0 || height == 0.0 {
        return;
    }
    let target_w = f64::from(dst_width);
    let target_h = f64::from(dst_height);
    let left = 2.0 * x / target_w - 1.0;
    let right = 2.0 * (x + width) / target_w - 1.0;
    let top = 1.0 - 2.0 * y / target_h;
    let bottom = 1.0 - 2.0 * (y + height) / target_h;
    let (left, right) = (left as f32, right as f32);
    let (top, bottom) = (top as f32, bottom as f32);
    let [u0, v0, u1, v1] = uv;

    let tl = Vertex {
        position: [left, top],
        uv: [u0, v0],
        alpha,
    };
    let tr = Vertex {
        position: [right, top],
        uv: [u1, v0],
        alpha,
    };
    let bl = Vertex {
        position: [left, bottom],
        uv: [u0, v1],
        alpha,
    };
    let br = Vertex {
        position: [right, bottom],
        uv: [u1, v1],
        alpha,
    };
    vertices.extend_from_slice(&[tl, tr, bl, tr, br, bl]);
}

pub(crate) fn view_by_id<'a>(gpu: &'a TextureCache, targets: &'a TargetSet, id: u64) -> Option<&'a wgpu::TextureView> {
    if let Some(texture) = gpu.get(id) {
        return Some(&texture.view);
    }
    targets.view_by_id(id)
}

pub(crate) fn push_quad(vertices: &mut Vec<Vertex>, dst_width: u32, dst_height: u32, params: QuadRectU32) {
    let QuadRectU32 {
        x,
        y,
        width,
        height,
        alpha,
    } = params;
    let target_w = f64::from(dst_width);
    let target_h = f64::from(dst_height);
    let left = 2.0 * x / target_w - 1.0;
    let right = 2.0 * (x + f64::from(width)) / target_w - 1.0;
    let top = 1.0 - 2.0 * y / target_h;
    let bottom = 1.0 - 2.0 * (y + f64::from(height)) / target_h;
    let (left, right) = (left as f32, right as f32);
    let (top, bottom) = (top as f32, bottom as f32);

    let tl = Vertex {
        position: [left, top],
        uv: [0.0, 0.0],
        alpha,
    };
    let tr = Vertex {
        position: [right, top],
        uv: [1.0, 0.0],
        alpha,
    };
    let bl = Vertex {
        position: [left, bottom],
        uv: [0.0, 1.0],
        alpha,
    };
    let br = Vertex {
        position: [right, bottom],
        uv: [1.0, 1.0],
        alpha,
    };
    vertices.extend_from_slice(&[tl, tr, bl, tr, br, bl]);
}

pub(crate) fn clear_color(clear: Clear) -> wgpu::Color {
    wgpu::Color {
        r: f64::from(clear.rgba[0]) / 255.0,
        g: f64::from(clear.rgba[1]) / 255.0,
        b: f64::from(clear.rgba[2]) / 255.0,
        a: f64::from(clear.rgba[3]) / 255.0,
    }
}
