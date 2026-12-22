#![allow(clippy::unwrap_used)]

fn main() {
    yu_devtools::perf::run_perf(std::env::args().skip(1));
}
