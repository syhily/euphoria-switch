mod compile;
mod direct_expr;
mod eval;
mod rpn;
mod stack;
mod window;

pub use direct_expr::DirectExpr;
use yu_model::value::VarRef;

use crate::vm::plan::ExprRef;

#[derive(Clone, Copy)]
pub enum ExprOp {
    ConstI32(i32),
    ConstPool(u32),
    LoadVar(VarRef),
    LoadArr1(VarRef),
    LoadArr2(VarRef),
    LoadArrN { var: VarRef, dims: u8 },
    LoadLc,
    LoadMouseX,
    LoadMouseY,
    LoadKeyCode(u16),
    LoadCountCode(u16),
    LoadPint,
    LoadRint,
    LoadPflg,
    LoadRflg,
    LoadTint,
    LoadInp,
    LoadSys(u16),
    LoadSysArr { id: u16, dims: u8 },
    Bin(u8),
    Neg,
    StrVarEqLit { var: u16, span: u16, ne: bool },
    StrVarEqVar { lhs: u16, rhs: u16, ne: bool },
    StrArr1EqLit { var: u16, span: u16, ne: bool },
    StrArr1EqVar { arr: u16, var: u16, ne: bool },
    StrArr1EqArr1 { lhs: u16, rhs: u16, ne: bool },
    StrArr2EqLit { var: u16, span: u16, ne: bool },
    StrArr2EqVar { arr: u16, var: u16, ne: bool },
    StrSysEqLit { which: u8, span: u16, ne: bool },
    StrSysEqVar { which: u8, var: u16, ne: bool },
}

#[derive(Clone, Copy)]
pub enum StrPart {
    Lit(u16),
    Var(VarRef),
    Arr1(VarRef, ExprRef),
    Arr2(VarRef, ExprRef, ExprRef),
    Pstr(ExprRef),
    Rstr(ExprRef),
    Tstr(ExprRef),
    Int(ExprRef),
}

#[derive(Clone, Copy)]
pub(super) enum SymVal {
    Int,
    Ref(VarRef),
    StrVar(u16),
    StrLit(u16),
    StrArr1(u16),
    StrArr2(u16),
    StrSys(u8),
}
