mod script;
mod variable;
mod window;

use std::rc::Rc;

use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;

pub(super) struct DecodedWindow {
    pub(super) payload: Vec<u8>,
    pub(super) instrs: Rc<[yu_model::expr::RawInstr]>,
}

#[derive(Clone, Debug)]
pub(crate) struct GlobalRestore {
    pub(super) var: VarRef,
    pub(super) ty: ElemType,
    pub(super) dims: Vec<usize>,
    pub(super) init: Value,

    pub(super) group: u8,

    pub(super) family: usize,
}

pub(super) fn window_hash(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    h ^= bytes.len() as u64;
    h = h.wrapping_mul(0x0000_0100_0000_01b3);
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub(super) fn param_index_bytes(name: &[u8]) -> usize {
    let mut end = name.len();
    while end > 0 && name[end - 1].is_ascii_digit() {
        end -= 1;
    }
    if end == name.len() {
        return 1;
    }
    let mut n: u128 = 0;
    for &b in &name[end..] {
        n = n * 10 + u128::from(b - b'0');
        if n > usize::MAX as u128 {
            return 1;
        }
    }
    n as usize
}

pub(super) fn build_param_plans(yscm: &yu_model::tables::YscmTable) -> Vec<Vec<(usize, yu_model::expr::ParamTy)>> {
    (0..yscm.len())
        .map(|index| {
            let Ok(opcode) = u8::try_from(index) else {
                return Vec::new();
            };
            let Some(decl) = yscm.command(opcode) else {
                return Vec::new();
            };
            decl.params
                .iter()
                .map(|param| {
                    let name = param.name.as_str();
                    let n = param_index_bytes(name.as_bytes());
                    let ty = if name.starts_with("PFLT") || name.starts_with("RFLT") {
                        yu_model::expr::ParamTy::Float
                    } else if name.starts_with("PSTR") || name.starts_with("RSTR") {
                        yu_model::expr::ParamTy::Str
                    } else if name.starts_with("PINT") || name.starts_with("RINT") {
                        yu_model::expr::ParamTy::Int
                    } else {
                        yu_model::expr::ParamTy::Raw
                    };
                    (n, ty)
                })
                .collect()
        })
        .collect()
}

pub fn take_skip_flag(skip: &mut bool) -> bool {
    std::mem::take(skip)
}
