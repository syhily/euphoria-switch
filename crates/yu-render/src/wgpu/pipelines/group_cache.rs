use std::collections::HashMap;
use std::collections::VecDeque;
use std::hash::Hash;

use rustc_hash::FxBuildHasher;

pub(crate) struct BoundedGroupCache<K> {
    entries: HashMap<K, wgpu::BindGroup, FxBuildHasher>,
    order: VecDeque<K>,
    capacity: usize,
}

impl<K: Copy + Eq + Hash> BoundedGroupCache<K> {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            entries: HashMap::with_capacity_and_hasher(capacity, FxBuildHasher),
            order: VecDeque::with_capacity(capacity),
            capacity: capacity.max(2),
        }
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub(crate) fn contains_key(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    #[inline]
    pub(crate) fn get(&self, key: &K) -> Option<&wgpu::BindGroup> {
        self.entries.get(key)
    }

    pub(crate) fn get_cloned(&self, key: &K) -> Option<wgpu::BindGroup> {
        self.entries.get(key).cloned()
    }

    pub(crate) fn insert(&mut self, key: K, group: wgpu::BindGroup) {
        if !self.entries.contains_key(&key) {
            if self.entries.len() >= self.capacity {
                let evict = (self.capacity / 2).max(1);
                for _ in 0..evict {
                    let Some(old) = self.order.pop_front() else { break };
                    self.entries.remove(&old);
                }
            }
            self.order.push_back(key);
        }
        self.entries.insert(key, group);
    }

    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&K, &wgpu::BindGroup) -> bool) {
        self.entries.retain(|key, group| keep(key, group));
        self.order.retain(|key| self.entries.contains_key(key));
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&K, &wgpu::BindGroup)> {
        self.entries.iter()
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }
}

impl<K> Default for BoundedGroupCache<K> {
    fn default() -> Self {
        Self {
            entries: HashMap::default(),
            order: VecDeque::new(),
            capacity: 1024,
        }
    }
}
