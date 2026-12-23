#![allow(clippy::unwrap_used)]
#![cfg(feature = "backend-soft")]
mod blend_normal;
mod blend_pixel;
mod blur;
mod compositor_exact;
mod diag_report;
mod imageop;
mod mask_transition;
mod merge_alpha;
mod odd_surfaces;
mod prefix_cache;
mod raster;
mod support;
mod tone;
