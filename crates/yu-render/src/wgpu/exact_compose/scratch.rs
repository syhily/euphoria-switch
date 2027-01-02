use crate::core::exact::ExactGpuParams;
use crate::wgpu::device::GpuContext;
use crate::wgpu::exact_compose::ExactComposer;

pub(crate) const SEQUENCE_SCRATCH_BIT: u64 = 1 << 63;

pub(crate) struct ScratchTex {
    pub(crate) tex: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) id: u64,
}

impl ExactComposer {
    pub(crate) fn ensure_sequence_scratch(
        &self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
    ) -> (wgpu::Texture, wgpu::TextureView, u64) {
        let (tex, view, id) = self.ensure_scratch(ctx, width, height);
        (tex, view, id | SEQUENCE_SCRATCH_BIT)
    }

    pub(crate) fn prefix_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("yu-backend-wgpu exact tile prefixes"),
            size,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        })
    }

    pub(crate) fn ensure_scratch(
        &self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
    ) -> (wgpu::Texture, wgpu::TextureView, u64) {
        let bytes = ExactGpuParams::prefix_bytes(width, height);
        if bytes > self.prefixes.borrow().size() {
            self.prefixes.replace(Self::prefix_buffer(&ctx.device, bytes));
            self.bind_groups.borrow_mut().clear();
        }
        {
            let guard = self.scratch.borrow();
            if let Some(s) = guard.as_ref()
                && s.width >= width
                && s.height >= height
            {
                return (s.tex.clone(), s.view.clone(), s.id);
            }
        }
        if let Some(old) = self.scratch.borrow_mut().take() {
            self.forget_textures(&[old.id]);
        }
        let tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
            texture_binding_view_dimension: None,
            label: Some("yu-backend-wgpu exact compose scratch"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let id = self.next_scratch_id.get().wrapping_add(1);
        self.next_scratch_id.set(id);
        *self.scratch.borrow_mut() = Some(ScratchTex {
            tex: tex.clone(),
            view: view.clone(),
            width,
            height,
            id,
        });
        (tex, view, id)
    }
}
