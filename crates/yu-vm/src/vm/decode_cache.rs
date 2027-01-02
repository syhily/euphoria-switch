use std::rc::Rc;

use yu_diag::Diag;

use crate::vm::decode::DecodedWindow;
use crate::vm::decode::window_hash;

pub(crate) const DECODE_CACHE_CAP: usize = 32_768;

pub struct DecodeCache {
    pub(crate) decode_cache: rustc_hash::FxHashMap<u64, Vec<DecodedWindow>>,

    pub(crate) decode_cache_entries: usize,
}

impl DecodeCache {
    pub(crate) fn decoded_window(&mut self, payload: &[u8]) -> Result<Rc<[yu_model::expr::RawInstr]>, Diag> {
        let key = window_hash(payload);
        if let Some(bucket) = self.decode_cache.get(&key)
            && let Some(hit) = bucket.iter().find(|entry| entry.payload.as_ref() == payload)
        {
            return Ok(Rc::clone(&hit.instrs));
        }
        let decoded: Rc<[yu_model::expr::RawInstr]> = yu_model::expr::decode(payload)?.into();
        if self.decode_cache_entries >= DECODE_CACHE_CAP {
            let target_buckets = (DECODE_CACHE_CAP / 4).max(1);
            let mut seen_buckets = 0usize;
            self.decode_cache.retain(|_, _| {
                seen_buckets += 1;
                seen_buckets <= target_buckets
            });
            self.decode_cache_entries = self.decode_cache.values().map(Vec::len).sum();
        }
        self.decode_cache.entry(key).or_default().push(DecodedWindow {
            payload: Box::from(payload),
            instrs: Rc::clone(&decoded),
        });
        self.decode_cache_entries += 1;
        Ok(decoded)
    }
}
