use super::*;

mod block_values;
pub use block_values::BlockValues;
use block_values::clear_rows;
use block_values::descending_rows;
#[cfg(yu_aot)]
use block_values::move_rows;
#[cfg(yu_aot)]
pub use block_values::next_loop;
#[cfg(yu_aot)]
use block_values::reset_rows;
use block_values::row_run;
#[cfg(yu_aot)]
use block_values::scan_counted_prefix;
#[cfg(yu_aot)]
pub use block_values::scan_false_iterations;
#[cfg(yu_aot)]
use block_values::scan_prefix;

mod chain;
#[cfg(yu_aot)]
pub use chain::Chain;
#[cfg(yu_aot)]
pub use chain::Dispatch;
#[cfg(yu_aot)]
pub use chain::Entry;
#[cfg(yu_aot)]
pub use chain::Flow;
#[cfg(yu_aot)]
use chain::at;
#[cfg(yu_aot)]
use chain::branch;
#[cfg(yu_aot)]
use chain::call;
#[cfg(yu_aot)]
use chain::cg;
#[cfg(yu_aot)]
use chain::cgact;
#[cfg(yu_aot)]
use chain::hit;
#[cfg(yu_aot)]
pub(crate) use chain::install;
#[cfg(yu_aot)]
pub use chain::install_entries;
#[cfg(yu_aot)]
pub(crate) use chain::load;
#[cfg(yu_aot)]
use chain::ret;
#[cfg(yu_aot)]
pub use chain::start_loop;
#[cfg(yu_aot)]
use chain::str_parts;
#[cfg(yu_aot)]
use chain::varinfo;

mod control_flow;
pub use control_flow::Statement;
pub use control_flow::block;
pub use control_flow::guarded_scan;
pub use control_flow::if_control_ends;
use control_flow::is_loop;
pub use control_flow::local_return_sites;
pub use control_flow::loop_frames;
pub use control_flow::loop_segments;
pub use control_flow::native_block;

mod emit;
pub use emit::emit;

mod emit_links;
pub use emit_links::emit_links;

mod fragmented;
use fragmented::emit_fragmented_loop;
pub use fragmented::emit_fragmented_statement;
pub use fragmented::is_fragmented_loop;

mod lower;
pub use lower::lower;

mod generate;
mod native;

#[cfg(yu_aot)]
include!(env!("YU_AOT_PATH"));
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

#[cfg(yu_aot)]
pub type Native = fn(&mut Vm, &mut ExecState) -> Option<()>;
#[cfg(yu_aot)]
type Runtime = fn(&mut Vm, &mut ExecState, &mut crate::task::TaskNode, &Cmd) -> Result<StepOutcome, VmError>;

#[cfg(yu_aot)]
pub type Link = fn(&mut Vm, &mut ExecState, &mut Chain) -> Flow;
