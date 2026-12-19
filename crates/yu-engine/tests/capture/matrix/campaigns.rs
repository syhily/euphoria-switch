use std::fs;
use std::path::Path;

use crate::matrix::Change::H;
use crate::matrix::Step::Canvas;
use crate::matrix::Step::Copy;
use crate::matrix::Step::Create;
use crate::matrix::Step::End;
use crate::matrix::Step::Modify;
use crate::matrix::Step::Render;
use crate::matrix::campaign::Stats;
use crate::matrix::campaign::reserve;
use crate::matrix::runner::Runner;
use crate::matrix::seeds::check_seed;

#[test]
fn campaigns_never_reassign_reserved_seeds() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/matrix-reserve-test-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let first = reserve(&root, 50_000).unwrap();
    let mut ranges = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| reserve(&root, 1_000_000).unwrap()))
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    let last = reserve(&root, 10_000_000).unwrap();
    fs::remove_dir_all(root).unwrap();
    assert_eq!(first, 10_000..60_000);
    ranges.sort_by_key(|r| r.start);
    let mut end = first.end;
    for range in ranges {
        assert_eq!(range, end..end + 1_000_000);
        end = range.end;
    }
    assert_eq!(last, 4_060_000..14_060_000);
}

#[test]
fn records_ordered_operations_and_frame_boundaries() {
    let mut stats = Stats::default();
    stats.record(&[Create(0), Copy(0, 1, true, None), Modify(1, H), Render, End(0)]);
    stats.record(&[Canvas(0, (3, 3)), Render]);
    assert_eq!((stats.sequences, stats.commands, stats.frames), (2, 5, 2));
    assert_eq!(stats.pairs.len(), 5);
    assert_eq!(stats.triples.len(), 3);
    assert_eq!(stats.triples[&["CG", "COPY", "HORIZONTAL"]], 1);
    assert_eq!(stats.triples[&["HORIZONTAL", "FRAME", "CGEND"]], 1);
}

#[test]
fn random_sources_reach_real_consumers() {
    let mut stats = Stats::default();
    let mut runner = Runner::new(false);
    for seed in 0..256 {
        check_seed(&mut runner, seed, &mut stats).unwrap();
    }
    assert_eq!(stats.missing_consumers(), None);
    stats.consumers.remove(&("GROUP", "COPY2"));
    assert!(stats.missing_consumers().is_some());
}
