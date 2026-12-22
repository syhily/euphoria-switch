use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;

use crate::review::AUX;
use crate::review::Options;
use crate::review::git;
use crate::review::progress;
use crate::review::proposals;
use crate::review::storage::Store;

type FileSnapshots = BTreeMap<String, BTreeMap<String, Vec<u8>>>;
type PathSnapshots = (bool, Vec<String>, Vec<String>, FileSnapshots);

pub(crate) fn collect_paths_and_snapshots(
    base: &str,
    head: &str,
    opt: &Options,
    proposal: Option<&str>,
    root: &Path,
    store: &Store,
) -> Result<PathSnapshots> {
    let skipped = vec![];
    let mut paths = git::paths(opt, base)?;
    paths.extend(store.paths());
    paths.extend(opt.extra_paths.iter().cloned());
    let aux = opt
        .paths
        .iter()
        .chain(&opt.extra_paths)
        .chain(&paths)
        .any(|s| AUX.contains(&s.as_str()));
    if aux {
        paths.extend(AUX.map(str::to_owned));
    }
    if opt.pr.is_some() {
        paths.retain(|p| proposals::manuscript(p));
    }
    paths.sort();
    paths.dedup();
    let dirs: BTreeSet<_> = paths
        .iter()
        .filter_map(|p| Path::new(p).parent()?.to_str())
        .map(|p| if p.is_empty() { "." } else { p })
        .collect();
    let dirs: Vec<_> = dirs.into_iter().collect();
    let mut snapshots = BTreeMap::new();
    if !dirs.is_empty() {
        for rev in [head, base].into_iter().chain(proposal) {
            if !snapshots.contains_key(rev) {
                progress::stage(format!(
                    "reading Git snapshot · {} · {} files",
                    if rev == head {
                        "HEAD"
                    } else if rev == base {
                        "base"
                    } else {
                        "PR"
                    },
                    paths.len()
                ));
                snapshots.insert(rev.to_owned(), git::snapshot(root, rev, &dirs)?);
            }
        }
    }
    Ok((aux, paths, skipped, snapshots))
}
