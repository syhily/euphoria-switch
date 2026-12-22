use std::cell::RefCell;

use rustc_hash::FxHashMap;

use crate::value::var_ref::VarSpace;
use crate::value::var_slot::VarSlot;

#[derive(Debug)]
pub struct VariableStore {
    pub(super) dense: [Vec<Option<VarSlot>>; 2],
    pub(super) overflow: rustc_hash::FxHashMap<(VarSpace, u16), VarSlot>,
    pub(super) generation: u64,
    pub(super) write_clock: u64,
    pub(super) str_search_cache: RefCell<Box<[crate::value::search::StrSearchBucket]>>,
}

impl Default for VariableStore {
    fn default() -> Self {
        Self {
            dense: [Vec::new(), Vec::new()],
            overflow: FxHashMap::default(),
            generation: 0,
            write_clock: 0,
            str_search_cache: RefCell::new(
                vec![crate::value::search::StrSearchBucket::default(); crate::value::search::STR_SEARCH_CACHE_CAP]
                    .into_boxed_slice(),
            ),
        }
    }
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

impl VariableStore {}

impl Clone for VariableStore {
    fn clone(&self) -> Self {
        Self {
            dense: self.dense.clone(),
            overflow: self.overflow.clone(),
            generation: self.generation,
            write_clock: self.write_clock,
            str_search_cache: RefCell::new(
                vec![crate::value::search::StrSearchBucket::default(); crate::value::search::STR_SEARCH_CACHE_CAP]
                    .into_boxed_slice(),
            ),
        }
    }
}
