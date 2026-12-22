#![allow(clippy::unwrap_used)]

fn main() {
    if let Err(error) = yu_translate::pack_cli(std::env::args().skip(1), Default::default()) {
        eprintln!("pack-translation: {error}");
        std::process::exit(2);
    }
}
