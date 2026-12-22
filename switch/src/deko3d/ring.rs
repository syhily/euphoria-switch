use std::collections::VecDeque;

pub const RING_BUDGET: u32 = 1536;
pub const FLUSH_ENTRIES: u32 = 4;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RingLedger {
    pub in_flight: u32,
    pub unfenced: u32,
    entries_by_fence: VecDeque<u32>,
}

impl RingLedger {
    pub fn add(&mut self, entries: u32) {
        self.in_flight = self.in_flight.saturating_add(entries);
        self.unfenced = self.unfenced.saturating_add(entries);
    }

    pub fn fenced(&mut self) {
        let entries = core::mem::take(&mut self.unfenced);
        self.entries_by_fence.push_back(entries);
    }

    pub fn pop_front(&mut self) -> Option<u32> {
        let entries = self.entries_by_fence.pop_front()?;
        self.in_flight = self.in_flight.saturating_sub(entries);
        Some(entries)
    }

    pub fn front(&self) -> Option<u32> {
        self.entries_by_fence.front().copied()
    }

    pub fn reclaim<F: FnMut() -> bool>(&mut self, mut fence_completed: F) -> u32 {
        let mut reclaimed: u32 = 0;
        while let Some(entries) = self.front() {
            if !fence_completed() {
                break;
            }
            self.pop_front();
            reclaimed += entries;
        }
        reclaimed
    }

    pub fn exceeds_budget(&self, incoming_entries: u32, reserve_flush: u32, budget: u32) -> bool {
        self.in_flight
            .saturating_add(incoming_entries)
            .saturating_add(reserve_flush)
            > budget
    }

    pub fn pending_fences(&self) -> usize {
        self.entries_by_fence.len()
    }

    pub fn clear(&mut self) {
        self.in_flight = 0;
        self.unfenced = 0;
        self.entries_by_fence.clear();
    }
}
