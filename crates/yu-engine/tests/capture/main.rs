#![allow(clippy::unwrap_used)]

mod blend_pixels;
mod catch_up_save;
mod cgact_filters;
mod cgact_rotation;
mod cgact_transition;
mod cgact_transition_composite;
mod cgact_transition_variant;
mod compositor_oracle;
mod deferred_ops;
mod frozen_groups;
mod glyph_copy;
mod glyph_helpers;
mod image_glyph_freeze;
mod masked_transition;
mod page_clear;
mod pending_ea;
mod plain_text_freeze;
mod png_alpha_flag;
mod prefetch_retry;
mod repaint;
mod resident_copy;
mod same_frame_copy;
mod screen_copy_source;
mod screen_crop;
mod screen_group_ops;
mod screen_scale;
mod solid_canvas;
mod support;
mod swap_bindings;

pub(crate) use support::FakeSource;
pub(crate) use support::ScreenSource;
pub(crate) use support::arg;
pub(crate) use support::call;
pub(crate) use support::gpu_adapter_available;
pub(crate) use support::screen_copy_table;
pub(crate) use support::test_gpu_context;
