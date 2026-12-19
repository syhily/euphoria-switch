use yu_model::text::*;

mod append_tests;
mod out_fold_tests;
mod wrap_tests;
fn with_window(w: i64, h: i64) -> TextState {
    let mut t = TextState::default();
    t.set_window(Some((w, h)));
    t
}
