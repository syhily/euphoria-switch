use yu_model::input::InputFrame;
use yu_model::input::InputState;
use yu_model::input::InputTimeline;

#[test]
fn repressed_held_button_resets_counter_to_one() {
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(["MOUSE_L"]));
    tl.set(1, InputFrame::new(["MOUSE_L"]));
    tl.set(
        2,
        InputFrame {
            repressed: ["MOUSE_L".to_string()].into_iter().collect(),
            ..InputFrame::new(["MOUSE_L"])
        },
    );

    let mut st = InputState::new();
    st.advance(0, &tl);
    assert_eq!(st.counter("MOUSE_L"), 1);
    st.advance(1, &tl);
    assert_eq!(st.counter("MOUSE_L"), 2);

    st.advance(2, &tl);
    assert_eq!(
        st.counter("MOUSE_L"),
        1,
        "repressed button starts counting from 1 again"
    );
    assert_eq!(st.mouselast(), 1);
    assert_eq!(st.count("MOUSE_L"), 2, "click count increments on the re-press edge");
}

#[test]
fn ordinary_held_frame_keeps_incrementing_counter() {
    let mut tl = InputTimeline::new();
    tl.set(0, InputFrame::new(["MOUSE_L"]));
    tl.set(1, InputFrame::new(["MOUSE_L"]));

    let mut st = InputState::new();
    st.advance(0, &tl);
    st.advance(1, &tl);
    assert_eq!(st.counter("MOUSE_L"), 2);
    assert_eq!(st.count("MOUSE_L"), 1);
}
