use super::*;

const VARIANTS: [(&str, &str); 3] = [
    ("", "translation"),
    (".jp", "japanese"),
    (".human", "human"),
];
fn sources(p: &Project) -> Result<BTreeMap<PathBuf, Rows>> {
    let mut expected = BTreeMap::new();
    let mut result: BTreeMap<PathBuf, Rows> = BTreeMap::new();
    for (suffix, column) in VARIANTS {
        let path = p.input.join(format!("text{suffix}.jsonl"));
        let mut keys = BTreeMap::new();
        for row in read(&path)? {
            let k = key(&row);
            let sid = u32::try_from(
                row["script_id"]
                    .as_u64()
                    .with_context(|| format!("{k}: script_id 缺失"))?,
            )?;
            keys.insert(k.to_owned(), sid);
            ensure!(row[column].is_string(), "{k}: 缺少 {column}");
            let item = if suffix.is_empty() {
                row
            } else {
                json!({"key":k,(column):row[column]})
            };
            result.entry(p.scene(sid, suffix)).or_default().push(item);
        }
        if suffix.is_empty() {
            expected = keys;
        } else {
            ensure!(
                keys == expected,
                "{}: key 或 script_id 与 text.jsonl 不一致",
                path.display()
            );
        }
    }
    ensure!(!expected.is_empty(), "合并文件为空");
    Ok(result)
}
fn existing(p: &Project) -> Result<BTreeSet<PathBuf>> {
    let mut files = BTreeSet::new();
    let dir = p.input.join("scenes");
    if dir.exists() {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if let Some(name) = path
                .file_name()
                .and_then(|v| v.to_str())
                .and_then(|v| v.strip_prefix('s'))
            {
                if VARIANTS.iter().any(|(s, _)| {
                    name.strip_suffix(&format!("{s}.jsonl"))
                        .is_some_and(|v| v.parse::<u32>().is_ok())
                }) {
                    files.insert(path);
                }
            }
        }
    }
    Ok(files)
}
pub(super) fn check(p: &Project) -> Result<(usize, usize)> {
    let files = existing(p)?;
    let ids = p.ids()?;
    ensure!(
        !ids.is_empty() && files.len() == 3 * ids.len(),
        "缺少场景文件或存在孤立参考文件"
    );
    let mut seen = HashSet::new();
    let mut total = 0;
    for sid in ids {
        let mut original = BTreeSet::new();
        for (suffix, column) in VARIANTS {
            let mut keys = BTreeSet::new();
            for row in read(&p.scene(sid, suffix))? {
                let k = key(&row);
                ensure!(row[column].is_string(), "{k}: 缺少 {column}");
                if suffix.is_empty() {
                    ensure!(seen.insert(k.to_owned()), "跨场景重复 key {k}");
                    ensure!(
                        row.get("script_id").is_none_or(|id| id == sid),
                        "{k}: script_id 与场景不一致"
                    );
                }
                keys.insert(k.to_owned());
                total += 1;
            }
            if suffix.is_empty() {
                original = keys;
            } else {
                ensure!(keys == original, "s{sid}{suffix}: key 与主稿不一致");
            }
        }
    }
    Ok((files.len(), total))
}
pub(super) fn run(p: &Project, mut args: Vec<String>) -> Result<i32> {
    let apply = flag(&mut args, "--apply");
    let check_only = flag(&mut args, "--check");
    ensure!(
        args.is_empty() && !(apply && check_only),
        "split [--check | --apply]"
    );
    if !VARIANTS
        .iter()
        .any(|(s, _)| p.input.join(format!("text{s}.jsonl")).exists())
    {
        ensure!(!apply, "缺少合并源文件");
        let (n, count) = check(p)?;
        println!("校验通过: {n} 个文件, {count} 条条目, 三版本 key 一一对应");
        return Ok(0);
    }
    let output = sources(p)?;
    let files = existing(p)?;
    let stale = files
        .iter()
        .filter(|path| !output.contains_key(*path))
        .collect::<Vec<_>>();
    let mut pending = vec![];
    for (path, rows) in output {
        if !path.exists() || read(&path)? != rows {
            pending.push((path, serialize(&rows)));
        }
    }
    println!(
        "场景差异: {} 个文件，过期 {} 个",
        pending.len(),
        stale.len()
    );
    if !apply {
        return Ok(i32::from(!pending.is_empty() || !stale.is_empty()));
    }
    ensure!(
        stale.is_empty(),
        "发现过期场景，请先移走：{}",
        stale[0].display()
    );
    changes(pending)?;
    Ok(0)
}
