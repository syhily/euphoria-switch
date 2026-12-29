use wgpu::BindGroupLayoutEntry;
use wgpu::BindingType;
use wgpu::BufferBindingType;
use wgpu::ShaderStages;

fn entry(binding: u32, visibility: ShaderStages, ty: BindingType) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    }
}

fn uniform_entry(binding: u32) -> BindGroupLayoutEntry {
    entry(
        binding,
        ShaderStages::FRAGMENT,
        BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
    )
}

fn storage_buffer_entry(binding: u32) -> BindGroupLayoutEntry {
    entry(
        binding,
        ShaderStages::FRAGMENT,
        BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
    )
}

pub fn texture_entry(binding: u32) -> BindGroupLayoutEntry {
    entry(
        binding,
        ShaderStages::FRAGMENT,
        BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
    )
}

pub fn texture_entry_unfilterable(binding: u32) -> BindGroupLayoutEntry {
    entry(
        binding,
        ShaderStages::FRAGMENT,
        BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
    )
}

pub fn sampler_entry(binding: u32) -> BindGroupLayoutEntry {
    entry(
        binding,
        ShaderStages::FRAGMENT,
        BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
    )
}

pub fn anchor_transition_entries() -> Vec<BindGroupLayoutEntry> {
    vec![
        texture_entry_unfilterable(0),
        texture_entry_unfilterable(1),
        texture_entry_unfilterable(2),
        texture_entry_unfilterable(3),
        uniform_entry(4),
    ]
}

pub fn composite_entries() -> Vec<BindGroupLayoutEntry> {
    vec![
        texture_entry_unfilterable(0),
        texture_entry_unfilterable(1),
        uniform_entry(2),
    ]
}

pub fn layer_merge_entries() -> Vec<BindGroupLayoutEntry> {
    composite_entries()
}

pub fn lerp_entries() -> Vec<BindGroupLayoutEntry> {
    composite_entries()
}

pub fn paint_entries() -> Vec<BindGroupLayoutEntry> {
    vec![uniform_entry(0)]
}

pub fn quad_entries() -> Vec<BindGroupLayoutEntry> {
    vec![texture_entry(0), sampler_entry(1)]
}

pub fn resample_entries() -> Vec<BindGroupLayoutEntry> {
    vec![texture_entry_unfilterable(0), uniform_entry(1), storage_buffer_entry(2)]
}

pub fn scale_entries() -> Vec<BindGroupLayoutEntry> {
    vec![texture_entry(0), sampler_entry(1), uniform_entry(2)]
}

pub fn text_glyph_entries() -> Vec<BindGroupLayoutEntry> {
    let c = ShaderStages::COMPUTE;
    vec![
        entry(
            0,
            c,
            BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::ReadWrite,
                format: wgpu::TextureFormat::Rgba8Unorm,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
        ),
        entry(
            1,
            c,
            BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Uint,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
        ),
        entry(
            2,
            c,
            BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
        ),
        entry(
            3,
            c,
            BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
        ),
    ]
}

pub fn transform_entries() -> Vec<BindGroupLayoutEntry> {
    vec![texture_entry_unfilterable(0), uniform_entry(1)]
}

pub fn exact_composite_entries() -> Vec<BindGroupLayoutEntry> {
    let tex = |binding: u32, sample_type: wgpu::TextureSampleType| {
        entry(
            binding,
            ShaderStages::COMPUTE,
            BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
        )
    };
    vec![
        entry(
            0,
            ShaderStages::COMPUTE,
            BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: wgpu::TextureFormat::Rgba8Unorm,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
        ),
        tex(1, wgpu::TextureSampleType::Float { filterable: false }),
        tex(2, wgpu::TextureSampleType::Float { filterable: false }),
        entry(
            3,
            ShaderStages::COMPUTE,
            BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: wgpu::BufferSize::new(96),
            },
        ),
        tex(4, wgpu::TextureSampleType::Uint),
        tex(5, wgpu::TextureSampleType::Uint),
        tex(6, wgpu::TextureSampleType::Uint),
        tex(7, wgpu::TextureSampleType::Uint),
        tex(8, wgpu::TextureSampleType::Float { filterable: false }),
        entry(
            9,
            ShaderStages::COMPUTE,
            BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only: false },
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(16),
            },
        ),
    ]
}

pub(crate) fn create_layout(
    device: &wgpu::Device,
    label: &str,
    entries: &[BindGroupLayoutEntry],
) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries,
    })
}
