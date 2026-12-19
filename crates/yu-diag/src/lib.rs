#![deny(clippy::unwrap_used, clippy::expect_used)]

mod diag;
pub use diag::Boundary;
pub use diag::Diag;
pub use diag::DiagFields;
pub use diag::Loc;
pub use diag::Severity;

pub mod code;
