use yu_gfx::SizeU32;
use yu_gfx::surface::Texture;
use yu_gfx::surface::scale::ScaleProfile;
use yu_gfx::surface::scale::size4;

#[test]
fn size4_uses_ratio_and_pavgb() {
    let src = Texture {
        width: 2,
        height: 2,
        rgba: vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3],
    };
    let size = SizeU32 { width: 1, height: 1 };
    assert_eq!(
        size4(&src, size, [0, 0, 1, 1], ScaleProfile::Modern),
        Some(vec![0, 0, 0, 1])
    );
    assert_eq!(
        size4(&src, size, [0, 0, 1, 1], ScaleProfile::Legacy),
        Some(vec![0, 0, 0, 0])
    );

    let src = Texture {
        width: 4,
        height: 4,
        rgba: (0..16).flat_map(|i| [i, 10 + i, 20 + i, 30 + i]).collect(),
    };
    let size = SizeU32 { width: 2, height: 2 };
    assert_eq!(
        size4(&src, size, [0, 0, 3, 3], ScaleProfile::Modern),
        Some(vec![3, 13, 23, 33, 5, 15, 25, 35, 11, 21, 31, 41, 13, 23, 33, 43])
    );
    assert_eq!(
        size4(&src, size, [0, 0, 3, 3], ScaleProfile::Legacy),
        Some(vec![2, 12, 22, 32, 4, 14, 24, 34, 10, 20, 30, 40, 12, 22, 32, 42])
    );
    assert_eq!(
        size4(
            &src,
            SizeU32 { width: 5, height: 4 },
            [0, 0, 3, 3],
            ScaleProfile::Modern,
        ),
        None
    );
}
