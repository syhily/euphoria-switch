mod exec_state;
mod gosub_frame;

use std::rc::Rc;

pub use exec_state::ExecState;
pub use gosub_frame::GosubFrame;
use rustc_hash::FxHashMap;
use yu_model::tables::WindowRec;
use yu_model::value::Value;

use crate::vm::NativeSite;
use crate::vm::plan::IntExpr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IfFrame {
    pub entry_pc: u32,
    pub end_pc: u32,
    pub base_a: u8,

    pub loop_depth: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoopFrame {
    pub body_pc: u32,
    pub end_pc: u32,

    pub limit: i64,

    pub counter: i64,
    pub if_depth: usize,
    pub base_a: u8,
}

#[inline]
pub fn loop_continues(limit: i64, counter: i64) -> bool {
    limit == -1 || counter <= limit
}

#[inline]
pub(crate) fn canonical_loop_limit(limit: i64) -> i64 {
    if limit < -1 { 1 } else { limit }
}

#[derive(Default)]
pub struct Cmd {
    pub opcode: u8,
    pub name: String,
    pub pc: u32,
    pub windows: Vec<CmdWindow>,

    pub param_names: Rc<[String]>,

    pub varact_plan: Option<VaractPlan>,

    pub call_translated: bool,
}

#[derive(Clone, Debug, Default)]
pub struct VaractPlan {
    pub type_slot: Option<u8>,
    pub init_slot: Option<u8>,
    pub dimsize_slot: Option<u8>,

    pub dimsize_code: u8,
    pub push_slot: Option<u8>,
    pub pop_slot: Option<u8>,
    pub copy_slot: Option<u8>,
    pub cut_slot: Option<u8>,

    pub pos_slot: Option<u8>,
    pub length_slot: Option<u8>,
    pub upper_slot: Option<u8>,
    pub upper2_slot: Option<u8>,
    pub lower_slot: Option<u8>,
    pub lower2_slot: Option<u8>,
    pub hantozen_slot: Option<u8>,
    pub zentohan_slot: Option<u8>,

    pub g_slots: Vec<(u8, Option<(u8, u8)>)>,
}

pub struct CmdWindow {
    pub rec: WindowRec,
    pub payload: Vec<u8>,

    pub instrs: Option<Rc<[yu_model::expr::RawInstr]>>,

    pub const_value: Option<Value>,

    pub lvalue_plan: Option<yu_model::expr::LValuePlan>,

    pub simple: Option<yu_model::expr::SimpleExpr>,

    pub eval_fails: bool,

    pub label_const: bool,

    pub label: Option<LabelTarget>,

    pub int_expr: Option<IntExpr>,
}

impl CmdWindow {
    pub fn is_empty(&self) -> bool {
        self.payload.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LabelTarget {
    pub script_id: u32,
    pub pc: u32,
    pub base_a: u8,
    pub base_b: u8,
}

pub use yu_model::clock::HostClock;

#[derive(Debug, Default)]
pub struct NativeProfile {
    pub blocks: FxHashMap<NativeSite, u64>,
    pub edges: FxHashMap<(NativeSite, NativeSite), u64>,
    pub lengths: FxHashMap<usize, u64>,
    pub exits: FxHashMap<(NativeSite, &'static str), u64>,
    pub guards: FxHashMap<NativeSite, u64>,
    pub partial: FxHashMap<(NativeSite, NativeSite), u64>,
    pub capped_bursts: u64,
    pub slow_bursts: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AotStats {
    pub loaded_scripts: u64,
    pub lowered_scripts: u64,
    pub native: u64,
    pub native_blocks: u64,
    pub native_chains: u64,
    pub native_indirect: u64,
    pub native_direct: u64,
    pub native_guards: u64,
    pub archived: u64,
    pub runtime: u64,
    pub generic: u64,
    pub unbound: u64,
}

impl AotStats {
    pub fn logical_commands(&self) -> u64 {
        self.native + self.archived + self.runtime + self.generic + self.unbound
    }
}

#[derive(Default)]
pub struct CommandHits {
    pub by_opcode: Vec<u64>,
    pub total: u64,
}

impl CommandHits {
    pub fn new(count: usize) -> Self {
        Self {
            by_opcode: vec![0; count],
            total: 0,
        }
    }

    #[inline(always)]
    pub(super) fn add(&mut self, opcode: u8, count: u64) {
        if let Some(n) = self.by_opcode.get_mut(usize::from(opcode)) {
            *n = n.saturating_add(count);
            self.total = self.total.saturating_add(count);
        }
    }
}
