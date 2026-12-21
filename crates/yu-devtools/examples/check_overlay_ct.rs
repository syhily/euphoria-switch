use yu_engine::project::Project;

fn main() {
    let mut project = Project::discover(std::path::Path::new("game"), None).unwrap();
    project.set_patch_root(Some(std::path::PathBuf::from("game")));
    let mount = project.mount().unwrap();
    let mut entries = Vec::new();
    fn walk(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "png") {
                out.push(p.strip_prefix(root).unwrap().to_path_buf());
            }
        }
    }
    walk(
        std::path::Path::new("localization/assets"),
        std::path::Path::new("localization/assets"),
        &mut entries,
    );
    entries.sort();
    let mut diffs = Vec::new();
    let mut found = 0;
    for rel in &entries {
        let key: Vec<u8> = rel.to_string_lossy().replace('\\', "/").into_bytes();
        let local = std::fs::read(format!("localization/assets/{}", rel.display())).unwrap();
        let lct = local[25];
        match mount.open_path(&key) {
            Ok(orig) if orig.len() > 26 && &orig[..4] == b"\x89PNG" => {
                found += 1;
                let oct = orig[25];
                if lct != oct {
                    diffs.push(format!(
                        "{} orig_ct={} local_ct={} key={}",
                        rel.display(),
                        oct,
                        lct,
                        String::from_utf8_lossy(&key)
                    ));
                }
            }
            Ok(orig) => {
                println!(
                    "non-png orig for {} len={} magic={:02x?}",
                    rel.display(),
                    orig.len(),
                    &orig[..orig.len().min(8)]
                );
            }
            Err(e) => {
                println!("miss orig {} -> {}", rel.display(), e);
            }
        }
    }
    println!(
        "checked {} local pngs, matched {} in mount, ct diffs = {}",
        entries.len(),
        found,
        diffs.len()
    );
    for d in diffs {
        println!("  {d}");
    }
}
