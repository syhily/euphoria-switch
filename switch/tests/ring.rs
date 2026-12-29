#![cfg(all(feature = "gpu", not(feature = "gpu-probe")))]
#![allow(clippy::unwrap_used)]

use euphoria_switch::deko3d::ring::FLUSH_ENTRIES;
use euphoria_switch::deko3d::ring::RING_BUDGET;
use euphoria_switch::deko3d::ring::RingLedger;

#[test]
fn ring_ledger_tracks_fenced_batches_and_reclaims_in_order() {
    let mut l = RingLedger::default();
    l.add(100);
    l.add(50);
    assert_eq!((l.in_flight, l.unfenced), (150, 150));
    l.fenced();
    assert_eq!(l.unfenced, 0);

    l.add(200);
    l.fenced();
    assert_eq!(l.in_flight, 350);
    assert_eq!(l.pending_fences(), 2);

    let mut completed = 0usize;
    let reclaimed = l.reclaim(|| {
        completed += 1;
        completed == 1
    });
    assert_eq!(reclaimed, 150);
    assert_eq!(l.in_flight, 200);
    assert_eq!(l.pending_fences(), 1);

    let reclaimed_all = l.reclaim(|| true);
    assert_eq!(reclaimed_all, 200);
    assert_eq!(l.in_flight, 0);
    assert_eq!(l.pending_fences(), 0);
}

#[test]
fn ring_budget_accounts_for_flush_reserve_and_saturates_safely() {
    let mut l = RingLedger::default();
    assert_eq!(RING_BUDGET, 1536);
    assert_eq!(FLUSH_ENTRIES, 4);
    l.add(1000);
    assert!(l.exceeds_budget(533, FLUSH_ENTRIES, RING_BUDGET));
    assert!(!l.exceeds_budget(532, FLUSH_ENTRIES, RING_BUDGET));

    l.clear();
    assert_eq!(l, RingLedger::default());

    l.add(u32::MAX - 5);
    assert!(
        l.exceeds_budget(100, FLUSH_ENTRIES, RING_BUDGET),
        "no u32 wraparound into small number"
    );
    l.add(100);
    assert_eq!(l.in_flight, u32::MAX);
}
