#![allow(clippy::unwrap_used)]

use std::hint::black_box;
use std::time::Instant;

use yu_gfx::surface::Texture;
use yu_gfx::surface::cgact_filter::CgactBlurKind;
use yu_gfx::surface::cgact_filter::CgactFilterOp;
use yu_gfx::surface::cgact_filter::apply_cgact_filter_rgba;
use yu_gfx::surface::merge::apply_merge_at_layers;

const ROUNDS: usize = 3;

fn filled(width: u32, height: u32, rgba: [u8; 4]) -> Texture {
    Texture {
        width,
        height,
        rgba: rgba.repeat(width as usize * height as usize),
    }
}

fn bench(label: &str, mut run: impl FnMut()) {
    for round in 1..=ROUNDS {
        let started = Instant::now();
        run();
        println!("{label} round {round}/{ROUNDS}: {:?}", started.elapsed());
    }
}

#[test]
#[ignore = "threshold calibration microbenchmark; run with --ignored --nocapture"]
fn catch_up_kernel_microbenchmark() {
    for (width, height) in [(1280u32, 720u32), (1920, 1080)] {
        println!(
            "{width}x{height} ({} pixels, {} MiB RGBA)",
            width * height,
            width * height * 4 / 1024 / 1024
        );
        let base = filled(width, height, [40, 90, 200, 255]);
        let upper = filled(width, height, [255, 0, 0, 128]);
        bench(&format!("  merge {width}x{height}"), || {
            let mut lower = base.clone();
            apply_merge_at_layers(&mut lower, &upper, false, 0, 0, 256, 256);
            black_box(&lower);
        });
        bench(&format!("  meido {width}x{height}"), || {
            let out = apply_cgact_filter_rgba(
                &base.rgba,
                i64::from(width),
                i64::from(height),
                None,
                CgactFilterOp::Meido(0x0080_6040),
            );
            black_box(&out);
        });
        bench(&format!("  blur  {width}x{height}"), || {
            let out = apply_cgact_filter_rgba(
                &base.rgba,
                i64::from(width),
                i64::from(height),
                None,
                CgactFilterOp::Blur {
                    kind: CgactBlurKind::Box,
                    set: 4,
                    alpha_aware: false,
                },
            );
            black_box(&out);
        });
    }
}
