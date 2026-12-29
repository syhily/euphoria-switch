use yu_test_support::soft::imagefilters::RasterAxis;
use yu_test_support::soft::imagefilters::apply_raster;

use crate::support::grid;
use crate::support::px_at;

#[test]
fn raster_vertical_shifts_column_by_cos() {
    let mut t = grid(1, 5);
    apply_raster(&mut t, 1, 0, RasterAxis::Vertical);
    let base = grid(1, 5);
    assert_eq!(px_at(&t, 0, 0), px_at(&base, 0, 1));
    assert_eq!(px_at(&t, 0, 1), px_at(&base, 0, 2));
    assert_eq!(px_at(&t, 0, 2), px_at(&base, 0, 3));
    assert_eq!(px_at(&t, 0, 3), px_at(&base, 0, 4));
    assert_eq!(px_at(&t, 0, 4), px_at(&base, 0, 4), "clamped to y1");
}

#[test]
fn raster3_combines_both_axes() {
    let mut t = grid(5, 5);
    apply_raster(&mut t, 2, 45, RasterAxis::Both);
    let base = grid(5, 5);
    assert_eq!(px_at(&t, 0, 0), px_at(&base, 1, 1));
    assert_eq!(px_at(&t, 2, 2), px_at(&base, 3, 3));
}
