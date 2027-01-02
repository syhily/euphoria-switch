#![allow(clippy::unwrap_used)]
#![cfg(feature = "backend-wgpu")]
mod command_parity;
mod engine_row_wgsl;
mod exact_carry;
mod exact_compose_cache;
mod exact_composite_test;
mod exact_disabled;
mod filter_exactness;
mod frozen_gpu_composite;
mod gpu_pixels;
mod param_cache;
mod pipelines;
mod present_parity;
mod program_parity;
mod raster_simple;
mod readback;
mod screen_prefix;
mod support;
mod surface_alpha;
mod surface_sink;
mod text_gpu;
