use yu_model::text::TextState;

pub(crate) fn with_window(w: i64, h: i64) -> TextState {
    let mut t = TextState::default();
    t.set_window(Some((w, h)));
    t
}
