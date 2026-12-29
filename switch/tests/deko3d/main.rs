#![cfg(all(feature = "gpu", not(feature = "gpu-probe")))]

mod copy;
mod ffi;
