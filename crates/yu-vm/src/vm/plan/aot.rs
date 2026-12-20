#[cfg(yu_aot)]
use yu_model::event::Domain;
#[cfg(yu_aot)]
use yu_model::value::Value;
#[cfg(yu_aot)]
use yu_model::value::VarRef;
#[cfg(yu_aot)]
use yu_model::value::VarSpace;

#[cfg(yu_aot)]
use crate::task::StepOutcome;
#[cfg(yu_aot)]
use crate::vm::Cmd;
#[cfg(yu_aot)]
use crate::vm::ExecState;
#[cfg(yu_aot)]
use crate::vm::HandlerKind;
#[cfg(yu_aot)]
use crate::vm::Vm;
#[cfg(yu_aot)]
use crate::vm::VmError;
#[cfg(yu_aot)]
use crate::vm::plan::int_binary;

mod block_values;
mod chain;
mod control_flow;
mod emit;
mod emit_links;
mod fragmented;
mod generate;
mod lower;
#[cfg(yu_aot)]
mod native;
mod rows;
mod runtime;

pub use block_values::BlockValues;
#[cfg(yu_aot)]
use block_values::scan_counted_prefix;
#[cfg(yu_aot)]
use block_values::scan_prefix;
#[cfg(yu_aot)]
pub use chain::Chain;
#[cfg(yu_aot)]
pub use chain::Dispatch;
#[cfg(yu_aot)]
pub use chain::Entry;
#[cfg(yu_aot)]
pub use chain::Flow;
#[cfg(yu_aot)]
pub(crate) use chain::install;
#[cfg(yu_aot)]
pub use chain::install_entries;
#[cfg(yu_aot)]
pub(crate) use chain::load;
pub use control_flow::Statement;
pub use control_flow::block;
pub use control_flow::guarded_scan;
pub use control_flow::if_control_ends;
pub use control_flow::local_return_sites;
pub use control_flow::loop_frames;
pub use control_flow::loop_segments;
pub use control_flow::native_block;
pub use emit::emit;
pub use emit_links::emit_links;
pub use fragmented::emit_fragmented_statement;
pub use fragmented::is_fragmented_loop;
pub use lower::lower;
#[cfg(yu_aot)]
pub use native::NativeChainRun;
#[cfg(yu_aot)]
use rows::MoveRowsChunk;
#[cfg(yu_aot)]
use rows::move_rows;
#[cfg(yu_aot)]
use rows::reset_rows;
#[cfg(yu_aot)]
use runtime::at;
#[cfg(yu_aot)]
use runtime::branch;
#[cfg(yu_aot)]
use runtime::call;
#[cfg(yu_aot)]
use runtime::cg;
#[cfg(yu_aot)]
use runtime::cgact;
#[cfg(yu_aot)]
use runtime::hit;
#[cfg(yu_aot)]
pub use runtime::loop_fill_native;
#[cfg(yu_aot)]
pub use runtime::next_loop;
#[cfg(yu_aot)]
use runtime::ret;
#[cfg(yu_aot)]
pub use runtime::scan_false_iterations;
#[cfg(yu_aot)]
pub use runtime::start_loop;
#[cfg(yu_aot)]
use runtime::str_array;
#[cfg(yu_aot)]
use runtime::str_parts;
#[cfg(yu_aot)]
pub use runtime::transfer_row_native;
#[cfg(yu_aot)]
use runtime::varinfo;

#[cfg(yu_aot)]
use crate::vm::plan::apply::CompiledCgSpans;

#[cfg(yu_aot)]
include!(env!("YU_AOT_PATH"));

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
    StrArr2Lit(u16, usize, usize, u16, bool),
    StrArr2Var(u16, usize, usize, u16, bool),
    StrVarLit(u16, u16, bool),
    StrVarEqVar(u16, u16, bool),
    StrArrArr(u16, usize, u16, usize, bool),
    StrSysVar(u8, usize, u16, bool),
    Input(usize),
    KeyCode(u16),
    CountCode(u16),
    SysInt(u16),
    MouseX,
    MouseY,
    NdIndex(u16, Vec<usize>),
    SysArr(u16, Vec<usize>),
    ConstPool(u32),
    ArgFlag(usize),
    RetFlag(usize),
    TaskInt(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sink {
    Declare(u16),
    Assign(u16, u8),
    Array(u16, u8, Vec<usize>),
    StrArray {
        var: u16,
        parts_start: u32,
        parts_len: u8,
        indices: Vec<usize>,
    },
    Shift(u16, bool, bool),
    DeclareFloat(u16, u32),
    StrLit {
        var: u16,
        span: u16,
        declare: bool,
    },
    StrVar {
        dst: u16,
        src: u16,
        declare: bool,
    },
    Noop,
    ElseAlways,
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
    LoopFill {
        var: u16,
        strings: bool,
        lc_offset: i32,
        value_int: i64,
        value_span: u16,
        row_index: Option<usize>,
        let_opcode: u8,
        loopend_opcode: u8,
    },
    TransferRow {
        src: u16,
        dst: u16,
        src_row: u16,
        dst_row: u16,
        strings: bool,
        count: i32,
        assign: u8,
        end: u8,
    },
    EndLoop,
    Barrier,
    Call(u32),
    Return(u32, u8),
}

impl Sink {
    #[inline]
    pub fn advances_pc_implicitly(&self) -> bool {
        matches!(
            self,
            Self::Declare(..)
                | Self::Assign(..)
                | Self::Array(..)
                | Self::StrArray { .. }
                | Self::Shift(..)
                | Self::DeclareFloat(..)
                | Self::StrLit { .. }
                | Self::StrVar { .. }
                | Self::Noop
                | Self::ElseAlways
                | Self::StrParts { .. }
                | Self::Cg { .. }
                | Self::CgAct(_)
                | Self::VarInfo(_)
                | Self::EndIf
        )
    }
}

#[cfg(yu_aot)]
pub type Native = fn(&mut Vm, &mut ExecState) -> Option<()>;
#[cfg(yu_aot)]
type Runtime = fn(&mut Vm, &mut ExecState, &mut crate::task::TaskNode, &Cmd) -> Result<StepOutcome, VmError>;

#[cfg(yu_aot)]
pub type Link = fn(&mut Vm, &mut ExecState, &mut Chain) -> Flow;
