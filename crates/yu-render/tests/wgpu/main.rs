#![allow(clippy::unwrap_used)]
#![cfg(feature = "backend-wgpu")]
mod engine_row_wgsl;
mod exact_carry;
mod exact_composite_test;
mod exact_disabled;
mod filter_exactness;
mod frozen_gpu_composite;
mod param_cache;
mod pipelines;
mod raster_simple;
mod readback;
mod recycled_copy;
mod screen_prefix;
mod support;
mod surface_alpha;
mod surface_sink;
mod text_gpu;
mod warm_budget;
