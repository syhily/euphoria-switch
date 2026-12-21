use yu_diag::Diag;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;

const MAX_PARAM_GROUPS: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ParamKind {
    Transform = 0,
    Composite = 1,
    LayerMerge = 2,
    AnchorTransition = 3,
    Lerp = 4,
}

type ParamKey = (ParamKind, u64, [u64; 4], [u32; 12]);

pub(crate) struct ParamGroupCache {
    groups: crate::wgpu::pipelines::BoundedGroupCache<ParamKey>,
}

impl Default for ParamGroupCache {
    fn default() -> Self {
        Self {
            groups: crate::wgpu::pipelines::BoundedGroupCache::new(MAX_PARAM_GROUPS),
        }
    }
}

impl ParamGroupCache {
    pub(crate) fn get(&self, kind: ParamKind, tag: u64, ids: [u64; 4], words: [u32; 12]) -> Option<wgpu::BindGroup> {
        self.groups.get_cloned(&(kind, tag, ids, words))
    }

    pub(crate) fn insert(
        &mut self,
        kind: ParamKind,
        tag: u64,
        ids: [u64; 4],
        words: [u32; 12],
        group: wgpu::BindGroup,
    ) {
        self.groups.insert((kind, tag, ids, words), group);
    }

    pub(crate) fn forget_texture(&mut self, texture_id: u64) {
        self.groups.retain(|(_, _, ids, _), _| !ids.contains(&texture_id));
    }

    pub(crate) fn retain_textures(&mut self, live: &std::collections::BTreeSet<u64>) {
        self.groups
            .retain(|(_, _, ids, _), _| ids.iter().all(|id| *id == 0 || live.contains(id)));
    }

    pub(crate) fn clear(&mut self) {
        self.groups.clear();
    }
}

pub(crate) fn uniform_binding_layout_entries<'a>(
    views: &[&'a wgpu::TextureView],
    buffer: &'a wgpu::Buffer,
) -> Vec<wgpu::BindGroupEntry<'a>> {
    let mut entries: Vec<wgpu::BindGroupEntry<'a>> = Vec::with_capacity(views.len() + 1);
    for (i, view) in views.iter().enumerate() {
        entries.push(wgpu::BindGroupEntry {
            binding: i as u32,
            resource: wgpu::BindingResource::TextureView(view),
        });
    }
    entries.push(wgpu::BindGroupEntry {
        binding: views.len() as u32,
        resource: buffer.as_entire_binding(),
    });
    entries
}

pub(crate) fn create_uniform_buffer(ctx: &GpuContext, label: &'static str, words: &[u32]) -> wgpu::Buffer {
    wgpu::util::DeviceExt::create_buffer_init(
        &ctx.device,
        &wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(words),
            usage: wgpu::BufferUsages::UNIFORM,
        },
    )
}

pub(crate) fn create_group(
    ctx: &GpuContext,
    layout: &wgpu::BindGroupLayout,
    views: &[&wgpu::TextureView],
    buffer: &wgpu::Buffer,
) -> Result<wgpu::BindGroup, Diag> {
    let entries = uniform_binding_layout_entries(views, buffer);
    ctx.checked(code::TARGET, "param bind group", || {
        ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("yu-backend-wgpu cached param bind group"),
            layout,
            entries: &entries,
        })
    })
}
