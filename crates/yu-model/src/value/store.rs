use crate::value::var_ref::VarSpace;
use crate::value::var_slot::VarSlot;

#[derive(Clone, Debug, Default)]
pub struct VariableStore {
    pub(super) dense: [Vec<Option<VarSlot>>; 2],

    pub(super) overflow: rustc_hash::FxHashMap<(VarSpace, u16), VarSlot>,

    pub(super) generation: u64,

    pub partial_index: bool,
}

pub(super) const DENSE_CAP: usize = u16::MAX as usize + 1;

#[inline]
pub fn int_compound_op(op: u8, cur: i64, rhs: i64) -> Option<i64> {
    Some(match op {
        0 => rhs,
        1 => cur.wrapping_add(rhs),
        2 => cur.wrapping_sub(rhs),
        3 => cur.wrapping_mul(rhs),
        4 => {
            if rhs == 0 {
                cur
            } else {
                cur.wrapping_div(rhs)
            }
        }
        5 => {
            if rhs == 0 {
                cur
            } else {
                cur.wrapping_rem(rhs)
            }
        }
        6 => cur & rhs,
        7 => cur | rhs,
        8 => cur ^ rhs,
        _ => return None,
    })
}

#[inline]
pub(super) fn dense_index(space: VarSpace) -> usize {
    match space {
        VarSpace::Dollar | VarSpace::LegacyStr => 1,
        _ => 0,
    }
}

impl VariableStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl VariableStore {
    pub fn store_text(&self) -> String {
        let mut out = String::new();
        for (var, slot) in self.iter() {
            self.push_store_row(var, slot, &mut out);
            out.push('\n');
        }
        out
    }

    pub fn store_fingerprint(&self) -> String {
        let mut fingerprint = [0u8; 32];
        for (var, slot) in self.iter() {
            let mut row = String::new();
            self.push_store_row(var, slot, &mut row);
            let digest = crate::sysvar_abi::sha256_hex(row.as_bytes());
            for index in 0..32 {
                fingerprint[index] ^=
                    u8::from_str_radix(&digest[index * 2..index * 2 + 2], 16).expect("sha256 hex digit");
            }
        }
        fingerprint.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}
