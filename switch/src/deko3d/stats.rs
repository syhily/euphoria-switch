use core::sync::atomic::AtomicU64;
use core::sync::atomic::Ordering::Relaxed;

pub(crate) static BLOCKS: AtomicU64 = AtomicU64::new(0);
pub(crate) static RING_WAITS: AtomicU64 = AtomicU64::new(0);
pub(crate) static SUBMITS: AtomicU64 = AtomicU64::new(0);
pub(crate) static SUBMIT_TICKS: AtomicU64 = AtomicU64::new(0);
pub(crate) static ACQUIRE_TICKS: AtomicU64 = AtomicU64::new(0);
pub(crate) static FRAME_WAIT_TICKS: AtomicU64 = AtomicU64::new(0);
static PIPELINES: AtomicU64 = AtomicU64::new(0);
static PIPELINE_TICKS: AtomicU64 = AtomicU64::new(0);
static PRESENTS: AtomicU64 = AtomicU64::new(0);
static STARTED: AtomicU64 = AtomicU64::new(0);
pub(crate) const FRAMES: u64 = 300;

#[cfg(target_arch = "aarch64")]
pub(crate) fn ticks() -> u64 {
    let t: u64;
    unsafe { core::arch::asm!("mrs {}, cntpct_el0", out(reg) t) };
    t
}

#[cfg(not(target_arch = "aarch64"))]
pub(crate) fn ticks() -> u64 {
    0
}

pub(crate) fn ms(ticks: u64) -> f64 {
    ticks as f64 / 19_200.0
}

pub(crate) fn pipeline(started: u64) {
    PIPELINES.fetch_add(1, Relaxed);
    PIPELINE_TICKS.fetch_add(ticks() - started, Relaxed);
}

pub(crate) fn present() {
    let now = ticks();
    let n = PRESENTS.fetch_add(1, Relaxed) + 1;
    if n == 1 {
        STARTED.store(now, Relaxed);
        log::info!(
            "deko3d: first present: {} pipelines made in {:.0} ms, {} blocks made",
            PIPELINES.swap(0, Relaxed),
            ms(PIPELINE_TICKS.swap(0, Relaxed)),
            BLOCKS.swap(0, Relaxed),
        );
        return;
    }
    if n % FRAMES != 1 {
        return;
    }
    let span = now - STARTED.swap(now, Relaxed);
    let frames = FRAMES as f64;
    log::info!(
        "deko3d: {:.1} fps ({:.1} ms a frame): {:.1} ms acquiring, {:.1} ms waiting for the frame before, {:.1} ms submitting ({:.1} submits) a frame; {} blocks made, {} ring waits, {} pipelines made in {:.0} ms",
        frames * 1000.0 / ms(span),
        ms(span) / frames,
        ms(ACQUIRE_TICKS.swap(0, Relaxed)) / frames,
        ms(FRAME_WAIT_TICKS.swap(0, Relaxed)) / frames,
        ms(SUBMIT_TICKS.swap(0, Relaxed)) / frames,
        SUBMITS.swap(0, Relaxed) as f64 / frames,
        BLOCKS.swap(0, Relaxed),
        RING_WAITS.swap(0, Relaxed),
        PIPELINES.swap(0, Relaxed),
        ms(PIPELINE_TICKS.swap(0, Relaxed)),
    );
}
