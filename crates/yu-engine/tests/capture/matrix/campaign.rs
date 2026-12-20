use std::fs;
use std::ops::Range;
use std::path::Path;

use super::runner::Runner;
use super::seeds::check_seed;

const FIXED_END: u64 = 10_000;

pub(super) fn reserve(root: &Path, count: u64) -> std::io::Result<Range<u64>> {
    use std::io::Error;
    use std::io::ErrorKind;
    use std::io::Write;

    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("reserve.lock"))?;
    lock.lock()?;
    let cursor = root.join("next-seed");
    let invalid = || Error::new(ErrorKind::InvalidData, "invalid matrix seed ledger");
    let start = match fs::read_to_string(&cursor) {
        Ok(text) => text.trim().parse::<u64>().map_err(|_| invalid())?,
        Err(err) if err.kind() == ErrorKind::NotFound => FIXED_END,
        Err(err) => return Err(err),
    };
    if start < FIXED_END || count == 0 {
        return Err(invalid());
    }
    let end = start.checked_add(count).ok_or_else(invalid)?;
    let temp = root.join("next-seed.tmp");
    let mut writer = fs::File::create(&temp)?;
    writeln!(writer, "{end}")?;
    writer.sync_all()?;
    drop(writer);
    fs::rename(temp, cursor)?;
    Ok(start..end)
}

pub(super) type OpName = &'static str;

pub(super) use super::stats::Stats;

pub(super) fn run(tier: &str) {
    use std::io::Write;

    use sha2::Digest;
    use sha2::Sha256;

    let root = std::env::var_os("YU_MATRIX_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/render-campaigns"),
        std::path::PathBuf::from,
    );
    fs::create_dir_all(&root).unwrap();
    let seeds = match tier {
        "quick" => 0..1_000,
        "fixed" => 0..FIXED_END,
        "incremental" => reserve(&root, 50_000).unwrap(),
        "deep" => reserve(&root, 1_000_000).unwrap(),
        "release" => reserve(&root, 10_000_000).unwrap(),
        _ => panic!("unknown matrix tier: {tier}"),
    };
    let gpu = tier != "fixed" && std::env::var("YU_MATRIX_GPU").as_deref() == Ok("1");
    let backend = if gpu { "gpu" } else { "soft" };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = root.join(format!("{tier}-{}-{}-{stamp}.tsv", seeds.start, seeds.end));
    let mut log = fs::File::create_new(&path).unwrap();
    let version = Sha256::new()
        .chain_update(include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/capture/matrix.rs"
        )))
        .chain_update(include_bytes!("affine.rs"))
        .chain_update(include_bytes!("blend.rs"))
        .chain_update(include_bytes!("transition.rs"))
        .chain_update(include_bytes!("text.rs"))
        .chain_update(include_bytes!("region.rs"))
        .chain_update(include_bytes!("merge.rs"))
        .chain_update(include_bytes!("campaign.rs"))
        .finalize();
    let commit = git(&["rev-parse", "HEAD"]);
    let modified = !git(&["status", "--porcelain", "--", "src/capture.rs", "src/capture/tests"]).is_empty();
    writeln!(
        log,
        "generator_sha256\t{version:x}\ncommit\t{commit}\nmodified\t{modified}"
    )
    .unwrap();
    writeln!(log, "tier\t{tier}\nbackend\t{backend}").unwrap();
    writeln!(log, "start\t{}\nend_exclusive\t{}", seeds.start, seeds.end).unwrap();
    eprintln!("matrix: {tier} {seeds:?} {backend} {}", path.display());
    let mut runner = Runner::new(gpu);
    let mut stats = Stats::default();
    let mut failure = None;
    for seed in seeds {
        if let Err(detail) = check_seed(&mut runner, seed, &mut stats) {
            failure = Some(detail);
            break;
        }
        if stats.sequences % 10_000 == 0 {
            writeln!(log, "checkpoint\t{seed}\t{}\t{}", stats.sequences, stats.commands).unwrap();
        }
    }
    let summary = format!(
        "sequences\t{}\ncommands\t{}\nframes\t{}\nunique_states\t{}\nunique_pairs\t{}\nunique_triples\t{}",
        stats.sequences,
        stats.commands,
        stats.frames,
        stats.states.len(),
        stats.pairs.len(),
        stats.triples.len()
    );
    let mut log = std::io::BufWriter::new(log);
    writeln!(log, "{summary}").unwrap();
    let failure = failure.or_else(|| stats.missing_consumers());
    for ((source, op), n) in stats.consumers {
        writeln!(log, "consumer\t{source}\t{op}\t{n}").unwrap();
    }
    for ((op, live, visible, rendered), n) in stats.states {
        writeln!(log, "state\t{op}\t{live:04b}\t{visible:04b}\t{rendered}\t{n}").unwrap();
    }
    for ([a, b], n) in stats.pairs {
        writeln!(log, "pair\t{a}\t{b}\t{n}").unwrap();
    }
    for ([a, b, c], n) in stats.triples {
        writeln!(log, "triple\t{a}\t{b}\t{c}\t{n}").unwrap();
    }
    if let Some(detail) = failure {
        writeln!(log, "failure\t{detail:?}\nstatus\tfailed").unwrap();
        log.flush().unwrap();
        panic!("{detail}");
    }
    writeln!(log, "status\tpassed").unwrap();
    log.flush().unwrap();
    eprintln!(
        "matrix: {tier} passed, {} unsupported=0 skipped=0 replay=0",
        summary.replace(['\t', '\n'], " ")
    );
}

pub(super) fn git(args: &[&str]) -> String {
    std::process::Command::new("git")
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map_or_else(
            || "unknown".into(),
            |out| String::from_utf8_lossy(&out.stdout).trim().to_owned(),
        )
}
