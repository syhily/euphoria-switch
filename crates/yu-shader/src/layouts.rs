use wgpu_types::BindGroupLayoutEntry;
use wgpu_types::BindingType;
use wgpu_types::BufferBindingType;
use wgpu_types::BufferSize;
use wgpu_types::ShaderStages;
use wgpu_types::TextureFormat;
use wgpu_types::TextureSampleType;
use wgpu_types::TextureViewDimension;
use wgpu_types::VertexAttribute;
use wgpu_types::VertexFormat;

pub const VERTEX_STRIDE: u64 = 20;

pub const VERTEX_ATTRIBUTES: [VertexAttribute; 3] = [
    VertexAttribute {
        format: VertexFormat::Float32x2,
        offset: 0,
        shader_location: 0,
    },
    VertexAttribute {
        format: VertexFormat::Float32x2,
        offset: 8,
        shader_location: 1,
    },
    VertexAttribute {
        format: VertexFormat::Float32,
        offset: 16,
        shader_location: 2,
    },
];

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
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
    )
}

pub fn texture_entry_unfilterable(binding: u32) -> BindGroupLayoutEntry {
    entry(
        binding,
        ShaderStages::FRAGMENT,
        BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: false },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
    )
}

pub fn sampler_entry(binding: u32) -> BindGroupLayoutEntry {
    entry(
        binding,
        ShaderStages::FRAGMENT,
        BindingType::Sampler(wgpu_types::SamplerBindingType::Filtering),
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

pub fn glyph_tint_entries() -> Vec<BindGroupLayoutEntry> {
    vec![uniform_entry(0)]
}

pub fn transform_entries() -> Vec<BindGroupLayoutEntry> {
    vec![texture_entry_unfilterable(0), uniform_entry(1)]
}

pub fn exact_composite_entries() -> Vec<BindGroupLayoutEntry> {
    let tex = |binding: u32, sample_type: TextureSampleType| {
        entry(
            binding,
            ShaderStages::COMPUTE,
            BindingType::Texture {
                sample_type,
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
        )
    };
    vec![
        entry(
            0,
            ShaderStages::COMPUTE,
            BindingType::StorageTexture {
                access: wgpu_types::StorageTextureAccess::WriteOnly,
                format: TextureFormat::Rgba8Unorm,
                view_dimension: TextureViewDimension::D2,
            },
        ),
        tex(1, TextureSampleType::Float { filterable: false }),
        tex(2, TextureSampleType::Float { filterable: false }),
        entry(
            3,
            ShaderStages::COMPUTE,
            BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: BufferSize::new(96),
            },
        ),
        tex(4, TextureSampleType::Uint),
        tex(5, TextureSampleType::Uint),
        tex(6, TextureSampleType::Uint),
        tex(7, TextureSampleType::Uint),
        tex(8, TextureSampleType::Float { filterable: false }),
        entry(
            9,
            ShaderStages::COMPUTE,
            BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only: false },
                has_dynamic_offset: false,
                min_binding_size: BufferSize::new(16),
            },
        ),
    ]
}
