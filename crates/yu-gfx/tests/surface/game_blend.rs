use yu_gfx::surface::kernels::KernelBuild;
use yu_gfx::surface::kernels::KernelPath;
use yu_gfx::surface::kernels::blend;
use yu_test_support::evidence;
use yu_test_support::repo_str;

use super::kernels::check_capture;
use super::kernels::check_rows;
use super::kernels::mode;

#[test]
fn game_build_blend_modes_match_the_kernels_and_the_sdk_run() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;

    let game = evidence!("p1_math3d_and_blends_vectors_game.flat.tsv");
    let sdk = evidence!("p1_math3d_and_blends_vectors.flat.tsv");
    let diff = evidence!("p1_math3d_and_blends_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "euphoria_hd_math3d.identical"), "true");
    assert_eq!(get(&diff, "cpu_compositor_blends.identical"), "false");
    assert_eq!(get(&diff, "differing_leaves"), "1");
    assert_eq!(
        get(&diff, "leaves.0.path"),
        "\"cpu_compositor_blends.mode5_screen.cases.0.rgba\""
    );
    let px = |v: Vec<i64>, alpha: u8| [v[0] as u8, v[1] as u8, v[2] as u8, alpha];
    let mut checked = 0;
    for (path, _) in &sdk {
        let Some(case) = path
            .strip_prefix("cpu_compositor_blends.")
            .and_then(|r| r.strip_suffix(".rgba"))
        else {
            continue;
        };
        let (label, idx) = case.rsplit_once(".cases.").unwrap();
        let base = format!("cpu_compositor_blends.{label}");
        let cbase = format!("{base}.cases.{idx}");
        let m = int(get(&sdk, &format!("{base}.mode"))) as i32;
        let dst = ints(get(&sdk, &format!("{base}.dst")));
        let src = ints(get(&sdk, &format!("{base}.src_rgb")));
        let (f7e, a, sa) = (
            int(get(&sdk, &format!("{cbase}.flag7e"))),
            int(get(&sdk, &format!("{cbase}.A"))),
            int(get(&sdk, &format!("{cbase}.sa"))),
        );
        let rgba = |e: &[(String, String)]| -> [u8; 4] {
            let v = ints(get(e, path));
            [v[0] as u8, v[1] as u8, v[2] as u8, v[3] as u8]
        };
        assert_eq!(
            blend(yu_gfx::surface::kernels::BlendParams {
                dst: px(dst.clone(), 255),
                src: px(src.clone(), sa as u8),
                mode: mode(m),
                layer_a: a as i32,
                pixel_alpha: f7e == 1,
                path: KernelPath::Mmx,
                carry: &mut [0; 4],
                build: KernelBuild::Game,
            },),
            rgba(&game),
            "{path}"
        );
        assert_eq!(
            blend(yu_gfx::surface::kernels::BlendParams {
                dst: px(dst, 255),
                src: px(src, sa as u8),
                mode: mode(m),
                layer_a: a as i32,
                pixel_alpha: f7e == 1,
                path: KernelPath::Mmx,
                carry: &mut [0; 4],
                build: KernelBuild::Sdk,
            },),
            rgba(&sdk),
            "{path}"
        );
        checked += 1;
    }
    assert_eq!(checked, 40);
}

#[test]
fn row_kernel_matches_0474_compositor_rows() {
    check_rows(
        repo_str!("/reverse/evidence/cpu_blend_rows.tsv"),
        KernelBuild::Sdk,
        None,
    );
    check_capture(repo_str!("/reverse/evidence/cpu_blend_capture.tsv"), KernelBuild::Sdk);
}
