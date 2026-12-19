#![cfg_attr(not(target_os = "horizon"), allow(unused))]

#[cfg(target_os = "horizon")]
mod random;
#[cfg(target_os = "horizon")]
mod romfs;
#[cfg(target_os = "horizon")]
mod save;
#[cfg(target_os = "horizon")]
mod sysconf;
#[cfg(target_os = "horizon")]
mod thread;

#[cfg(target_os = "horizon")]
pub use romfs::RomFs;
#[cfg(target_os = "horizon")]
pub use save::SystemSave;
#[cfg(target_os = "horizon")]
pub use save::commit_save_device;

#[cfg(not(target_os = "horizon"))]
pub fn commit_save_device() -> Result<(), i32> {
    Ok(())
}
