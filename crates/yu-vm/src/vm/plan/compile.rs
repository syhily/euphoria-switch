mod cg;
mod variable;

use yu_model::value::VarRef;

use crate::vm::plan::ExprRef;
use crate::vm::plan::LoopFillValue;

#[derive(Clone, Copy)]
pub struct CgActPlan {
    pub(super) id_starts: [u32; 4],
    pub(super) id_lens: [u16; 4],
    pub(super) id_slots: [u8; 4],
    pub(super) idno_starts: [u32; 4],
    pub(super) idno_lens: [u16; 4],
    pub(super) idno_slots: [u8; 4],
    pub(super) args_start: u32,
    pub(super) args_len: u8,
}

#[derive(Clone, Copy)]
pub struct LoopFillPlan {
    pub(super) limit: ExprRef,
    pub(super) var: VarRef,
    pub(super) row: Option<ExprRef>,
    pub(super) lc_offset: i32,
    pub(super) value: LoopFillValue,
    pub(super) let_opcode: u8,
    pub(super) loopend_opcode: u8,
}
