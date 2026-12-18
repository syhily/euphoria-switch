use yu_font::raster::{RasterParams, Rasterizer};
use yu_font::source::FontSource;
use yu_test_support::repo_bytes;

use yu_font::source::FaceOrigin;

#[test]
fn zero_size_draws_nothing_without_touching_font() {
    assert_eq!(RasterParams::new(0, 12).sx, 0);
}

#[test]
fn renders_cjk_outline_and_synthetic_bold() {
    let source = FontSource::from_bytes(
        repo_bytes!("/switch/assets/fonts/MiSans.ttf").to_vec(),
        FaceOrigin::Embedded,
    )
    .unwrap();
    let face = source.face_by_no(0).unwrap();
    let mut rasterizer = Rasterizer::new();
    let regular = rasterizer
        .rasterize(&source, face, '就', RasterParams::new(20, 20))
        .unwrap();
    let mut bold_params = RasterParams::new(20, 20);
    bold_params.bold = true;
    let bold = rasterizer
        .rasterize(&source, face, '就', bold_params)
        .unwrap();

    assert_eq!(
        regular.coverage.len(),
        (regular.width * regular.height) as usize
    );
    assert!(regular.coverage.iter().any(|&value| value > 0));
    assert!(regular
        .coverage
        .iter()
        .any(|&value| value > 0 && value < 255));
    assert!(bold.mass() > regular.mass());
    assert_eq!(bold.advance, regular.advance + 256);

    let space = rasterizer
        .rasterize(&source, face, ' ', RasterParams::new(20, 20))
        .unwrap();
    assert!(space.is_empty());
    assert!(space.advance > 0);
    let nul = rasterizer
        .rasterize(&source, face, '\0', RasterParams::new(20, 20))
        .unwrap();
    assert!(nul.is_empty());
}

#[test]
fn variable_fonts_render_default_and_bold_instances() {
    for (bytes, family) in [
        (
            repo_bytes!("/switch/assets/fonts/MiSans.ttf").as_slice(),
            "MiSans VF",
        ),
        (
            repo_bytes!("/switch/assets/fonts/OPPOSerif.ttf").as_slice(),
            "OPPO Serif SC",
        ),
    ] {
        let source = FontSource::from_bytes(bytes.to_vec(), FaceOrigin::Embedded).unwrap();
        assert_eq!(source.catalog()[0].name, family);
        let face = source.face_by_no(0).unwrap();
        let mut rasterizer = Rasterizer::new();

        let regular = rasterizer
            .rasterize(&source, face, '就', RasterParams::new(20, 20))
            .unwrap();
        assert!(!regular.is_empty(), "{family}: empty glyph");
        assert!(regular.mass() > 0, "{family}: no ink");
        assert_eq!(
            regular.coverage.len(),
            (regular.width * regular.height) as usize
        );

        let mut bold_params = RasterParams::new(20, 20);
        bold_params.bold = true;
        let bold = rasterizer
            .rasterize(&source, face, '就', bold_params)
            .unwrap();
        assert!(bold.mass() > regular.mass(), "{family}: bold not heavier");
    }
}
