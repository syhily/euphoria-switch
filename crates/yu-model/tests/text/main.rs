use yu_model::text::*;

mod append_text_flags_and_cells_tests;
mod text_out_fold_and_limits_match_tests;
mod wrap_moves_to_next_line_before_tests;
fn with_window(w: i64, h: i64) -> TextState {
    let mut t = TextState::default();
    t.set_window(Some((w, h)));
    t
}
