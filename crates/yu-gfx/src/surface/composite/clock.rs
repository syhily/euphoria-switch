use std::cell::Cell;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Duration;
use std::time::Instant;

// Enforcement runs at FrameEnd and the presenter reads a snapshot after it in the same
// tick, so the next FrameEnd must still see that read as warm.
pub(crate) const DEFAULT_PIXEL_WARM_TICKS: u64 = 2;

pub const RELOAD_GAP_EDGES_SECS: [f64; 6] = [1.0, 2.0, 5.0, 10.0, 30.0, 60.0];

pub const RELOAD_GAP_BUCKETS: usize = RELOAD_GAP_EDGES_SECS.len() + 1;

pub type ReloadGaps = [u64; RELOAD_GAP_BUCKETS];

thread_local! {
    static PIXEL_CLOCK: Cell<u64> = const { Cell::new(0) };
    static PIXEL_WARM_TICKS: Cell<u64> = const { Cell::new(DEFAULT_PIXEL_WARM_TICKS) };
    static PIXEL_RELOAD_GAPS: RefCell<ReloadGaps> = const { RefCell::new([0; RELOAD_GAP_BUCKETS]) };
    static COMPOSITE_EXECUTE_NS: Cell<u64> = const { Cell::new(0) };
    static PIXEL_READ_LEAVES: RefCell<BTreeMap<usize, usize>> = const { RefCell::new(BTreeMap::new()) };
}

pub fn reload_gap_bucket(gap: Duration) -> usize {
    let secs = gap.as_secs_f64();
    RELOAD_GAP_EDGES_SECS
        .iter()
        .position(|&edge| secs < edge)
        .unwrap_or(RELOAD_GAP_EDGES_SECS.len())
}

pub(crate) fn set_pixel_clock(tick: u64) {
    PIXEL_CLOCK.with(|clock| clock.set(tick));
}

pub(crate) fn pixel_clock() -> u64 {
    PIXEL_CLOCK.with(Cell::get)
}

pub(crate) fn set_pixel_warm_ticks(ticks: u64) {
    PIXEL_WARM_TICKS.with(|warm| warm.set(ticks));
}

pub(crate) fn pixel_leaf_is_hot(read_at: u64) -> bool {
    pixel_clock().saturating_sub(read_at) < PIXEL_WARM_TICKS.with(Cell::get)
}

pub(crate) fn note_pixel_read(address: usize, bytes: usize) {
    PIXEL_READ_LEAVES.with(|leaves| {
        leaves.borrow_mut().insert(address, bytes);
    });
}

pub(crate) fn take_pixel_read_bytes() -> usize {
    PIXEL_READ_LEAVES.with(|leaves| {
        let leaves = std::mem::take(&mut *leaves.borrow_mut());
        leaves.into_values().sum()
    })
}

pub fn pixel_reload_gaps() -> ReloadGaps {
    PIXEL_RELOAD_GAPS.with(|gaps| *gaps.borrow())
}

pub(crate) fn note_pixel_reload(evicted_at: Instant) {
    let bucket = reload_gap_bucket(evicted_at.elapsed());
    PIXEL_RELOAD_GAPS.with(|gaps| gaps.borrow_mut()[bucket] += 1);
}

pub fn composite_execute_ns() -> u64 {
    COMPOSITE_EXECUTE_NS.with(Cell::get)
}

pub(crate) fn note_composite_execute(elapsed: Duration) {
    let ns = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
    COMPOSITE_EXECUTE_NS.with(|total| total.set(total.get().saturating_add(ns)));
}
