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
    let transition = lines
        .iter()
        .find(|line| line.starts_with("transition 1280x720:"))
        .expect("the transition scene is measured");
    let token = transition
        .split(' ')
        .find(|part| part.starts_with("transition="))
        .expect("the transition kind is reported");
    let mut fields = token.split('=').nth(1).expect("counts").split('/');
    let calls: u64 = fields.next().and_then(|v| v.parse().ok()).expect("calls parse");
    assert!(calls > 0, "transitions were published: {transition}");
    let gpu: u64 = fields
        .next()
        .and_then(|v| v.strip_suffix("gpu"))
        .and_then(|v| v.parse().ok())
        .expect("gpu calls parse");
    assert_eq!(gpu, calls, "every transition ran on the sink: {transition}");
    let _: Option<&str> = fields.next();
    let kernel_us: u64 = fields
        .next()
        .and_then(|v| v.strip_suffix("kus"))
        .and_then(|v| v.parse().ok())
        .expect("the kernel time parses");
    assert_eq!(kernel_us, 0, "no transition ran the cpu kernel: {transition}");
    assert!(
        lines
            .iter()
            .all(|line| !line.contains("refusals:") || line.contains("refusals: none")),
        "no scene refuses a screen copy: {lines:?}"
    );
    assert!(
        lines.iter().any(|line| line.contains("cpu_fallback_centre_green=true")),
        "{lines:?}"
    );
    let watermark = lines
        .iter()
        .find_map(|line| line.strip_prefix("24 live 720p versions: gpu_total="))
        .expect("the watermark step reports the live gpu total");
    let (total, cap) = watermark
        .split_once(" of cap ")
        .expect("the watermark line names the budget sum");
    let total: usize = total
        .split(' ')
        .next()
        .and_then(|total| total.parse().ok())
        .expect("the gpu total parses");
    let cap: usize = cap
        .split(' ')
        .next()
        .unwrap_or_default()
        .parse()
        .expect("the budget sum parses");
    assert!(total <= cap, "gpu memory {total} exceeds the budget sum {cap}");
    assert!(
        total > 24 * 1280 * 720 * 4,
        "the 24 live versions are part of the total: {watermark}"
    );
}
