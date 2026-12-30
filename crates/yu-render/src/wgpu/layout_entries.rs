use wgpu::BindGroupLayout;
use wgpu::BindGroupLayoutDescriptor;
use wgpu::BindGroupLayoutEntry;
pub use yu_shader::layouts::anchor_transition_entries;
pub use yu_shader::layouts::composite_entries;
pub use yu_shader::layouts::exact_composite_entries;
pub use yu_shader::layouts::glyph_tint_entries;
pub use yu_shader::layouts::layer_merge_entries;
pub use yu_shader::layouts::lerp_entries;
pub use yu_shader::layouts::paint_entries;
pub use yu_shader::layouts::quad_entries;
pub use yu_shader::layouts::resample_entries;
pub use yu_shader::layouts::scale_entries;
pub use yu_shader::layouts::texture_entry;
pub use yu_shader::layouts::texture_entry_unfilterable;
pub use yu_shader::layouts::transform_entries;

pub(crate) fn create_layout(device: &wgpu::Device, label: &str, entries: &[BindGroupLayoutEntry]) -> BindGroupLayout {
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some(label),
        entries,
    })
}
