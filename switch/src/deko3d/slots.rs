use std::collections::BTreeSet;

#[derive(Debug, Clone)]
pub struct SlotPool {
    capacity: u32,
    reserve_zero: bool,
    free: Vec<u32>,
    in_use: BTreeSet<u32>,
}

impl SlotPool {
    pub fn new(capacity: u32, reserve_zero: bool) -> Self {
        let start = u32::from(reserve_zero && capacity > 0);
        Self {
            capacity,
            reserve_zero,
            free: (start..capacity).rev().collect(),
            in_use: BTreeSet::new(),
        }
    }

    pub fn allocate(&mut self) -> Option<u32> {
        let slot = self.free.pop()?;
        self.in_use.insert(slot);
        Some(slot)
    }

    pub fn release(&mut self, slot: u32) -> bool {
        if slot >= self.capacity || (self.reserve_zero && slot == 0) || !self.in_use.remove(&slot) {
            return false;
        }
        self.free.push(slot);
        true
    }

    pub fn capacity(&self) -> u32 {
        self.capacity
    }

    pub fn available(&self) -> usize {
        self.free.len()
    }

    pub fn in_use_count(&self) -> usize {
        self.in_use.len()
    }
}
