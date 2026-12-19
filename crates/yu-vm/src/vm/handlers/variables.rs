mod array;
mod declare;
mod read;
mod sysvar_write;
pub fn writable_pad_name(name: &str) -> bool {
    name != "_PAD_NUMBER" && (name.starts_with("_PADNUM_") || name.starts_with("_PAD_"))
}

use super::helpers::*;
use super::*;
mod assign;
mod task;
mod varinfo;
