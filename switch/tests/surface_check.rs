use euphoria_switch::scene::verify_surface_model;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;

#[test]
#[ignore = "device-grade measurement run; pass --ignored --release for a Metal sanity check"]
fn surface_model_self_check_runs_through_wgpu() {
    let ctx = match GpuContext::new(&DeviceOptions::default()) {
        Ok(ctx) => ctx,
        Err(error) if std::env::var_os("YU_REQUIRE_GPU").is_some_and(|v| v == "1") => panic!("{error}"),
        Err(_) => return,
    };
    let mut lines = Vec::new();
    verify_surface_model(&ctx, |line| {
        println!("{line}");
        lines.push(line.trim().to_owned());
    })
    .expect("surface model verification");
    assert_eq!(lines.last().map(String::as_str), Some("PASS surface model"));
    for label in [
        "RECTPAINT3+TRIM",
        "MERGE+REVERSE",
        "SIZE",
        "RESIZE",
        "COPY2 region",
        "TRANSITION",
        "COPY2 :/W0/",
        "CGACT[TEXT]",
    ] {
        assert!(
            lines
                .iter()
                .any(|line| line.contains(label) && line.ends_with("max channel delta 0")),
            "{label}: {lines:?}"
        );
    }
    assert!(
        lines
            .iter()
            .any(|line| line.contains("CGACT[TEXT]: sink executed 1 for the command")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("CGINFO ONMOUSE cpu=Int(") && line.contains("gpu=Int(")),
        "{lines:?}"
    );
    for size in ["1x1", "64x64", "1280x720", "1920x1080"] {
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with(&format!("save read point {size}"))),
            "{size}: {lines:?}"
        );
    }
    for reads in [0, 1, 2, 4, 8] {
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with(&format!("read points={reads}:"))),
            "{lines:?}"
        );
    }
    for scene in ["dialogue", "menu", "transition", "cg-switch"] {
        for size in ["1280x720", "1920x1080"] {
            assert!(
                lines.iter().any(|line| line.starts_with(&format!("{scene} {size}:"))),
                "{scene} {size}: {lines:?}"
            );
        }
    }
    assert!(
        lines.iter().any(|line| line.contains("cpu_fallback_centre_green=true")),
        "{lines:?}"
    );
}
