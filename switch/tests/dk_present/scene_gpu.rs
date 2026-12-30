use euphoria_switch::scene::verify_compositor;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;

#[test]
fn scene_check_matches_reference_through_wgpu() {
    let ctx = match GpuContext::new(&DeviceOptions::default()) {
        Ok(ctx) => ctx,
        Err(error) if std::env::var_os("YU_REQUIRE_GPU").is_some_and(|v| v == "1") => panic!("{error}"),
        Err(_) => return,
    };
    let mut steps = Vec::new();
    verify_compositor(&ctx, |s| steps.push(s.to_owned())).expect("scene verification");
    assert_eq!(steps.last().map(String::as_str), Some("PASS wgpu scene vectors"));
    assert_eq!(steps.len(), 13);
    assert!(
        steps.iter().any(|s| s.starts_with("mask-carry: max channel delta 0")),
        "masked carry keeps the emulated path byte-exact: {steps:?}"
    );
    assert!(
        steps.iter().any(|s| s.starts_with("lookup: max channel delta 0")),
        "non-Normal blend modes stay byte-exact: {steps:?}"
    );
}
