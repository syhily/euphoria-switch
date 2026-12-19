#![allow(clippy::result_large_err)]
mod diag;
pub use diag::Boundary;
pub use diag::Diag;
pub use diag::DiagFields;
pub use diag::Loc;
pub use diag::Severity;

pub mod code;
pub mod json;
