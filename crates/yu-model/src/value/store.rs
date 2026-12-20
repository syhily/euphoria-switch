use rustc_hash::FxHashMap;
use rustc_hash::FxHashSet;

use crate::value::var_ref::VarSpace;
use crate::value::var_slot::VarSlot;

#[derive(Debug, Default)]
pub struct VariableStore {
    pub(super) dense: [Vec<Option<VarSlot>>; 2],

    pub(super) overflow: rustc_hash::FxHashMap<(VarSpace, u16), VarSlot>,

    pub(super) generation: u64,

    pub(super) fp_cache: Option<Box<FingerprintCache>>,
}

#[derive(Debug, Clone)]
pub(crate) struct FingerprintCache {
    pub(super) rows: FxHashMap<(VarSpace, u16), [u8; 32]>,
    pub(super) dirty: FxHashSet<(VarSpace, u16)>,
    pub(super) fp: [u8; 32],
    pub(super) len: usize,
    pub(super) initialized: bool,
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
        self.compute_fingerprint_uncached()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    pub fn store_fingerprint_cached(&mut self) -> String {
        self.store_fingerprint_cached_excluding(&[])
    }

    pub fn store_fingerprint_cached_excluding(&mut self, excluded: &[u16]) -> String {
        if self.fp_cache.is_none() {
            self.enable_fingerprint_cache();
        }
        self.sync_fingerprint_cache();
        let mut fp = self.fp_cache.as_ref().map_or([0u8; 32], |c| c.fp);
        for &id in excluded {
            for space in [VarSpace::At, VarSpace::Dollar] {
                if let Some(digest) = self.fp_cache.as_ref().and_then(|c| c.rows.get(&(space, id))) {
                    for (acc, byte) in fp.iter_mut().zip(digest.iter()) {
                        *acc ^= *byte;
                    }
                }
            }
        }
        fp.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn sync_fingerprint_cache(&mut self) {
        if self.fp_cache.as_ref().is_none_or(|c| !c.initialized) {
            self.rebuild_fingerprint_cache();
            return;
        }
        let dirty: Vec<(VarSpace, u16)> = self
            .fp_cache
            .as_mut()
            .map_or_else(Vec::new, |c| c.dirty.drain().collect());
        let mut updates = Vec::with_capacity(dirty.len());
        for (space, id) in dirty {
            let r = crate::value::VarRef::new(space, id);
            let digest = self
                .cell(r)
                .map(|slot| crate::sysvar_abi::sha256_digest(&self.row_bytes_for(r, slot)));
            updates.push((space, id, digest));
        }
        if let Some(cache) = self.fp_cache.as_mut() {
            for (space, id, digest) in updates {
                let key = (space, id);
                match (cache.rows.get(&key).copied(), digest) {
                    (Some(old), Some(new)) if old != new => {
                        for k in 0..32 {
                            cache.fp[k] ^= old[k] ^ new[k];
                        }
                        cache.rows.insert(key, new);
                    }
                    (None, Some(new)) => {
                        for k in 0..32 {
                            cache.fp[k] ^= new[k];
                        }
                        cache.rows.insert(key, new);
                        cache.len += 1;
                    }
                    (Some(old), None) => {
                        for k in 0..32 {
                            cache.fp[k] ^= old[k];
                        }
                        cache.rows.remove(&key);
                        cache.len -= 1;
                    }
                    _ => {}
                }
            }
        }
        if self.fp_cache.as_ref().is_some_and(|c| c.len != self.len()) {
            self.rebuild_fingerprint_cache();
        }
    }

    fn compute_fingerprint_uncached(&self) -> [u8; 32] {
        let mut fingerprint = [0u8; 32];
        for (var, slot) in self.iter() {
            let digest = crate::sysvar_abi::sha256_digest(&self.row_bytes_for(var, slot));
            for (acc, byte) in fingerprint.iter_mut().zip(digest) {
                *acc ^= byte;
            }
        }
        fingerprint
    }

    fn rebuild_fingerprint_cache(&mut self) {
        let mut rows = FxHashMap::default();
        let mut fp = [0u8; 32];
        let mut len = 0usize;
        for (var, slot) in self.iter() {
            let digest = crate::sysvar_abi::sha256_digest(&self.row_bytes_for(var, slot));
            for (acc, byte) in fp.iter_mut().zip(digest.iter()) {
                *acc ^= *byte;
            }
            rows.insert((var.space, var.id), digest);
            len += 1;
        }
        self.fp_cache = Some(Box::new(crate::value::store::FingerprintCache {
            rows,
            dirty: FxHashSet::default(),
            fp,
            len,
            initialized: true,
        }));
    }

    fn row_bytes_for(&self, r: crate::value::VarRef, slot: &VarSlot) -> Vec<u8> {
        let mut row = String::new();
        self.push_store_row(r, slot, &mut row);
        row.into_bytes()
    }
}

impl Clone for VariableStore {
    fn clone(&self) -> Self {
        Self {
            dense: self.dense.clone(),
            overflow: self.overflow.clone(),
            generation: self.generation,
            fp_cache: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::ElemType;
    use crate::value::Value;
    use crate::value::VarRef;

    #[test]
    fn incremental_fingerprint_matches_uncached_across_mutations() {
        let mut store = VariableStore::new();
        let vars = [
            VarRef::new(VarSpace::At, 1000),
            VarRef::new(VarSpace::Dollar, 1000),
            VarRef::new(VarSpace::At, 1421),
            VarRef::new(VarSpace::Dollar, 1421),
        ];
        store.enable_fingerprint_cache();
        for step in 0..32u32 {
            for (i, &r) in vars.iter().enumerate() {
                if step % 3 == 0 {
                    store.declare(r, ElemType::Int, &[], &Value::Int(i64::from(step) + i as i64));
                } else if step % 3 == 1 {
                    let _ = store.write(r, &[], &Value::Int(i64::from(step) * 7));
                } else if i % 2 == 1 {
                    let _ = store.write(r, &[], &Value::Str(format!("s{step}").into_bytes()));
                }
            }
            assert_eq!(
                store.store_fingerprint_cached(),
                store.store_fingerprint(),
                "step {step}"
            );
        }
        let plain_fp = store.store_fingerprint();
        assert_eq!(store.store_fingerprint_cached_excluding(&[9999]), plain_fp);
        store.remove(vars[0]);
        store.remove(vars[1]);
        assert_eq!(store.store_fingerprint_cached(), store.store_fingerprint());

        let mut arr_store = VariableStore::new();
        let a0 = VarRef::new(VarSpace::At, 2000);
        let a1 = VarRef::new(VarSpace::At, 2001);
        let a2 = VarRef::new(VarSpace::At, 2002);
        arr_store.declare(a0, ElemType::Int, &[4, 4], &Value::Int(3));
        arr_store.declare(a1, ElemType::Int, &[4, 4], &Value::Int(5));
        arr_store.declare(a2, ElemType::Int, &[16], &Value::Int(7));
        arr_store.enable_fingerprint_cache();
        assert_eq!(arr_store.store_fingerprint_cached(), arr_store.store_fingerprint());
        for step in 0..16u32 {
            arr_store.transfer_row(a0, step as usize % 3, a1, (step as usize + 1) % 3, 3);
            arr_store.fill_1d_int(a2, 1, 4, i64::from(step));
            arr_store.copy_int_rows(&[a1], step as usize % 3, (step as usize + 1) % 3, a2, 1, 2);
            assert_eq!(
                arr_store.store_fingerprint_cached(),
                arr_store.store_fingerprint(),
                "array step {step}"
            );
        }
    }
}
