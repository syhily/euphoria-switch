mod vm;

use super::helpers::*;
use super::*;
use crate::vm::LabelTarget;

pub fn apply_if_break(st: &mut ExecState, lv: usize, cont: bool) -> Option<u32> {
    if lv == 0 || st.if_stack.len() < lv {
        return None;
    }
    let keep = st.if_stack.len() - lv;
    let target = st.if_stack[keep];
    let to = if cont { target.entry_pc } else { target.end_pc };
    st.if_stack.truncate(if cont { keep } else { keep + 1 });
    if st.loops.len() > target.loop_depth {
        st.loops.truncate(target.loop_depth);
    }
    st.base_a = st.if_stack.len() as u8;
    Some(to)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitOutcome {
    Continue,
    Frames(u32),
    Deadline(u32),
}

pub fn wait_outcome(frames: Option<i64>, time: Option<i64>) -> WaitOutcome {
    if frames.unwrap_or(0) != 0 {
        WaitOutcome::Frames(frames.unwrap_or(0) as u32)
    } else if time.unwrap_or(0) != 0 {
        WaitOutcome::Deadline(time.unwrap_or(0) as u32)
    } else {
        WaitOutcome::Continue
    }
}
