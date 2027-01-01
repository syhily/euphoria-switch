#![allow(clippy::unwrap_used)]

#[cfg(not(target_os = "horizon"))]
mod chain_burst;
#[cfg(not(target_os = "horizon"))]
mod memory;
#[cfg(not(target_os = "horizon"))]
mod scene;
#[cfg(not(target_os = "horizon"))]
mod suite;

#[cfg(target_os = "horizon")]
#[test]
fn horizon_test_harness_links_switch_crt_symbols() {
    assert_eq!(euphoria_switch::exception_kind_label(0x100), "instruction_abort");
}
