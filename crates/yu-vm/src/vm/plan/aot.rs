use super::*;

mod block_values;
pub use block_values::BlockValues;
use block_values::{clear_rows, descending_rows, row_run};
#[cfg(yu_aot)]
use block_values::{move_rows, reset_rows, scan_counted_prefix, scan_prefix};
#[cfg(yu_aot)]
pub use block_values::{next_loop, scan_false_iterations};

mod chain;
#[cfg(yu_aot)]
use chain::{at, branch, call, cg, cgact, hit, ret, str_parts, varinfo};
#[cfg(yu_aot)]
pub(crate) use chain::{install, load};
#[cfg(yu_aot)]
pub use chain::{install_entries, start_loop, Chain, Dispatch, Entry, Flow};

mod control_flow;
use control_flow::is_loop;
pub use control_flow::{
    block, guarded_scan, if_control_ends, local_return_sites, loop_frames, loop_segments,
    native_block, Statement,
};

mod emit;
pub use emit::emit;

mod emit_links;
pub use emit_links::emit_links;

mod fragmented;
use fragmented::emit_fragmented_loop;
pub use fragmented::{emit_fragmented_statement, is_fragmented_loop};

mod lower;
pub use lower::lower;

mod vm;

#[cfg(yu_aot)]
include!(env!("YU_AOT_PATH"));
#[cfg(not(target_os = "horizon"))]
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reg {
    Imm(i64),
    Load(u16),
    Index(u16, usize),
    Cell(u16, usize, usize),
    Counter,
    Param(bool, usize),
    Binary(u8, usize, usize),
    Negate(usize),
    StrArgEq(u8, usize, u16, bool),
    StrArrEq(u16, usize, u16, bool),
    StrArrLit(u16, usize, u16, bool),
    Input(usize),
    KeyCode(u16),
    SysInt(u16),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sink {
    Declare(u16),
    Assign(u16, u8),
    Array(u16, u8, Vec<usize>),
    Shift(u16, bool, bool),
    StrParts {
        var: u16,
        start: u32,
        len: u8,
        declare: bool,
    },
    Cg {
        id_start: u32,
        id_len: u16,
        idno_start: u32,
        idno_len: u16,
        args_start: u32,
        args_len: u8,
        file_slot: u8,
    },
    CgAct(u32),
    VarInfo(u32),
    Branch(u32, u32, u8),
    Else(u32),
    EndIf,
    Blend,
    Loop(u32),
    MoveRows {
        base: u16,
        indices: [u16; 3],
        arrays: Vec<u16>,
        start: usize,
        count: i32,
        hits: [u8; 3],
        end: u32,
    },
    ClearRows {
        ids: [u16; 4],
        cols: i32,
        hits: [u8; 3],
    },
    Scan {
        end: u32,
        counter: Option<(u16, u8)>,
        array: u16,
        op: u8,
        constant: Option<i64>,
        hits: [u8; 3],
    },
    EndLoop,
    Barrier,
    Call(u32),
    Return(u32, u8),
}

#[cfg(not(target_os = "horizon"))]
impl BlockValues {}

#[cfg(yu_aot)]
pub type Native = fn(&mut Vm, &mut ExecState) -> Option<()>;
#[cfg(yu_aot)]
type Runtime =
    fn(&mut Vm, &mut ExecState, &mut crate::task::TaskNode, &Cmd) -> Result<StepOutcome, VmError>;

#[cfg(yu_aot)]
pub type Link = fn(&mut Vm, &mut ExecState, &mut Chain) -> Flow;

#[cfg(yu_aot)]
impl Chain<'_> {}
