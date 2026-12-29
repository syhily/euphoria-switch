#![cfg(all(feature = "gpu", not(feature = "gpu-probe")))]
#![allow(clippy::unwrap_used)]

use euphoria_switch::deko3d::slots::SlotPool;

#[test]
fn pool_with_reserved_zero_allocates_from_one_and_exhausts_cleanly() {
    let mut pool = SlotPool::new(4, true);
    assert_eq!(pool.capacity(), 4);
    assert_eq!(pool.available(), 3);
    assert_eq!(pool.in_use_count(), 0);

    let a = pool.allocate();
    let b = pool.allocate();
    let c = pool.allocate();
    assert_eq!((a, b, c), (Some(1), Some(2), Some(3)));
    assert_eq!(pool.allocate(), None);
    assert_eq!(pool.available(), 0);
    assert_eq!(pool.in_use_count(), 3);

    assert!(pool.release(2));
    assert_eq!(pool.allocate(), Some(2));
}

#[test]
fn pool_without_reservation_allocates_zero_and_frees_in_lifo_order() {
    let mut pool = SlotPool::new(3, false);
    assert_eq!(pool.allocate(), Some(0));
    assert_eq!(pool.allocate(), Some(1));
    assert_eq!(pool.allocate(), Some(2));
    assert_eq!(pool.allocate(), None);

    assert!(pool.release(0));
    assert!(pool.release(1));
    assert_eq!(pool.allocate(), Some(1));
    assert_eq!(pool.allocate(), Some(0));
}

#[test]
fn invalid_double_release_and_out_of_range_release_are_rejected() {
    let mut pool = SlotPool::new(5, true);
    assert!(
        !pool.release(0),
        "reserved slot 0 must never be insertable into free pool"
    );
    assert!(!pool.release(99), "out-of-range slot rejected");
    assert!(!pool.release(3), "never-allocated slot rejected");

    let s = pool.allocate().expect("slot available");
    assert!(pool.release(s));
    assert!(
        !pool.release(s),
        "double release must be rejected so no duplicate free entries appear"
    );
    assert_eq!(pool.available(), 4);
}

#[test]
fn capacity_zero_and_one_edge_cases_are_safe() {
    let mut zero = SlotPool::new(0, true);
    assert_eq!(zero.allocate(), None);
    assert_eq!(zero.capacity(), 0);
    assert_eq!(zero.available(), 0);
    assert!(!zero.release(0));

    let mut one = SlotPool::new(1, true);
    assert_eq!(one.allocate(), None);

    let mut one_unreserved = SlotPool::new(1, false);
    assert_eq!(one_unreserved.allocate(), Some(0));
    assert_eq!(one_unreserved.allocate(), None);
}
