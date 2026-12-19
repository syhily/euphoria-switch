mod handlers;
mod plan;
use yu_vm::vm::*;

#[test]
fn exec_state_starts_with_one_frame() {
    let st = ExecState::new(3, 7);
    assert_eq!(st.frames.len(), 1);
    assert_eq!(st.pc, 7);
    assert_eq!(st.script_id, 3);
}

#[test]
fn skip_is_consumed_once() {
    let mut skip = true;
    assert!(take_skip_flag(&mut skip));
    assert!(!take_skip_flag(&mut skip));
    assert!(!skip);
}

#[test]
fn host_clock_advances_with_wall_time() {
    let anchor = std::time::Instant::now() - std::time::Duration::from_millis(50);
    let clock = HostClock::new(anchor, 1_000);
    let now = clock.now_ms();
    assert!(
        (1_050..1_500).contains(&now),
        "the anchor should add 50ms of wall clock to base_ms; got {now}"
    );
}
mod adjacent_row_reads_keep_column_tests;
mod direct_filters_check_both_tests;
mod guarded_array_scan_requires_a_tests;
mod push_i64_decimal_matches_std_tests;
mod scalar_forwarding_stops_after_a_tests;
mod shift_block_reuses_position_and_tests;

#[cfg(yu_aot)]
use yu_vm::value::VarRef;
#[cfg(yu_aot)]
use yu_vm::value::VarSpace;
#[cfg(yu_aot)]
use yu_vm::vm::plan::ExprRef;
#[cfg(yu_aot)]
use yu_vm::vm::plan::Op;
#[cfg(yu_aot)]
use yu_vm::vm::plan::apply::Plan;

#[cfg(yu_aot)]
fn scalar(expr: ExprRef) -> Op {
    Op {
        opcode: 7,
        plan: Plan::LetScalar {
            var: VarRef::new(VarSpace::At, 1400),
            op: 0,
            value: expr,
        },
    }
}
