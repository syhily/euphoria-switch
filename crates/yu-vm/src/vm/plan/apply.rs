mod compiled;

pub(crate) use compiled::CompiledCgSpans;
use yu_model::value::VarRef;

use crate::vm::LabelTarget;
use crate::vm::plan::ExprRef;

#[derive(Clone, Copy)]
pub enum Plan {
    #[cfg(yu_aot)]
    Native(u32),
    Generic,
    Noop,
    IfEnd,
    IfBlend,
    LoopEnd,
    ElseAlways,
    If {
        cond: ExprRef,
        else_pc: u32,
        end_pc: u32,
        fused_end_opcode: u8,
    },
    ElseCond {
        cond: ExprRef,
        next_pc: u32,
    },
    LoopInf {
        end_pc: u32,
    },
    Loop {
        limit: ExprRef,
        end_pc: u32,
    },
    LoopFill(u32),
    NumberedLayers(u32),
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
    RowCopy(u32),
    LetScalar {
        var: VarRef,
        op: u8,
        value: ExprRef,
    },
    LetArray {
        var: VarRef,
        dims: u8,
        op: u8,
        code_len: u16,
        code_start: u32,
    },
    LetStrLit {
        var: VarRef,
        span: u16,
    },
    LetStrVar {
        dst: VarRef,
        src: VarRef,
    },
    LetStrParts {
        var: VarRef,
        start: u32,
        len: u8,
    },
    LetStrArray {
        var: VarRef,
        dims: u8,
        code_start: u32,
        code_len: u16,
        parts_start: u32,
        parts_len: u8,
    },
    DeclareInt {
        var: VarRef,
        init: ExprRef,
    },
    DeclareFloat {
        var: VarRef,
        pool_idx: u32,
    },
    DeclareStrLit {
        var: VarRef,
        span: u16,
    },
    DeclareStrVar {
        dst: VarRef,
        src: VarRef,
    },
    DeclareStrParts {
        var: VarRef,
        start: u32,
        len: u8,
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
    Go(LabelTarget),
    Gosub(u32),
    Return {
        rets_start: u32,
        rets_len: u8,
    },
    VarInfo(u32),
    Shift {
        var: VarRef,
        pos: u16,
        push: bool,
    },
}
