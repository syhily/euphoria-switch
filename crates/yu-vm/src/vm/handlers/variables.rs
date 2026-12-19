pub mod assign;

mod declare;

mod read;

mod sysvar_write;

mod task;

pub(crate) mod varinfo;

pub fn writable_pad_name(name: &str) -> bool {
    name != "_PAD_NUMBER" && (name.starts_with("_PADNUM_") || name.starts_with("_PAD_"))
}
