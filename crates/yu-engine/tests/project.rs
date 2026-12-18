use std::path::{Path, PathBuf};
use yu_diag::code::vfs;
use yu_engine::project::*;
use yu_vfs::ypf::{murmur2, name_len_code};
use yu_vfs::{ChecksumPolicy, DataSource, LookupKey};

fn temp_root(tag: &str) -> PathBuf {
    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"));
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = base.join(format!("yu-cli-{tag}-{}-{unique}", std::process::id()));
    std::fs::create_dir_all(&dir)
        .unwrap_or_else(|e| panic!("create_dir_all({}) failed: {e}", dir.display()));
    dir
}

fn write_pack(path: &Path, entries: &[(&[u8], &[u8])]) {
    write_pack_ex(path, entries, false);
}

fn write_pack_ex(path: &Path, entries: &[(&[u8], &[u8])], stale_hash: bool) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let mut index = Vec::new();
    let mut record_starts = Vec::with_capacity(entries.len());
    for (name, _) in entries {
        record_starts.push(index.len());
        index.extend_from_slice(&murmur2(name, 0).to_le_bytes());
        index.push(name_len_code(name.len() as u8, 495));
        index.extend(name.iter().map(|b| !*b));
        index.push(0);

        index.push(0);

        index.extend_from_slice(&0u32.to_le_bytes());

        index.extend_from_slice(&0u32.to_le_bytes());

        index.extend_from_slice(&0u32.to_le_bytes());

        index.extend_from_slice(&0u32.to_le_bytes());

        index.extend_from_slice(&0u32.to_le_bytes());
    }
    let data_start = 0x20 + index.len();
    let mut data = Vec::new();
    let mut offset = data_start as u64;
    for (i, (name, bytes)) in entries.iter().enumerate() {
        let meta = record_starts[i] + 4 + 1 + name.len();
        index[meta + 2..meta + 6].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        index[meta + 6..meta + 10].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        index[meta + 10..meta + 14].copy_from_slice(&(offset as u32).to_le_bytes());
        let hash = if stale_hash { 0 } else { murmur2(bytes, 0) };
        index[meta + 18..meta + 22].copy_from_slice(&hash.to_le_bytes());
        data.extend_from_slice(bytes);
        offset += bytes.len() as u64;
    }
    let mut out = Vec::with_capacity(data_start + data.len());
    out.extend_from_slice(b"YPF\0");
    out.extend_from_slice(&495u32.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    out.extend_from_slice(&(data_start as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    out.extend_from_slice(&index);
    out.extend_from_slice(&data);
    std::fs::write(path, out).unwrap();
}

fn lookup(source: &dyn DataSource, raw: &[u8]) -> Vec<u8> {
    source
        .open(&LookupKey::new(raw, CODEC).unwrap())
        .unwrap_or_else(|d| panic!("open {:?} failed: {d}", String::from_utf8_lossy(raw)))
}

#[test]
fn update_packs_enumerate_in_numeric_order() {
    let root = temp_root("upd-order");
    write_pack(&root.join("data.ypf"), &[(b"a.txt".as_slice(), b"base")]);
    write_pack(&root.join("update3.ypf"), &[(b"a.txt", b"u3")]);
    write_pack(&root.join("update1.ypf"), &[(b"a.txt", b"u1")]);

    write_pack(&root.join("update10.ypf"), &[(b"b.txt", b"u10")]);
    let project = Project::discover(&root, None).unwrap();
    let names: Vec<String> = project
        .update_packs()
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["update1.ypf", "update3.ypf"]);
    assert_eq!(
        project.describe().packs,
        2,
        "data.ypf + update10.ypf are both base packs"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn open_source_layers_updates_over_base_pack() {
    let root = temp_root("upd-open");
    write_pack(
        &root.join("data.ypf"),
        &[(b"a.txt".as_slice(), b"base"), (b"shared.txt", b"base")],
    );
    write_pack(
        &root.join("update1.ypf"),
        &[(b"shared.txt", b"u1"), (b"only1.txt", b"one")],
    );
    write_pack(&root.join("update2.ypf"), &[(b"shared.txt", b"u2")]);

    let project = Project::discover(&root, None).unwrap();
    let source = project.open_source().unwrap();
    assert_eq!(lookup(source.as_ref(), b"a.txt"), b"base");

    assert_eq!(lookup(source.as_ref(), b"shared.txt"), b"u2");
    assert_eq!(lookup(source.as_ref(), b"only1.txt"), b"one");
    let diag = source
        .open(&LookupKey::new(b"nope.txt", CODEC).unwrap())
        .unwrap_err();
    assert_eq!(diag.code, vfs::MISSING);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn open_source_defaults_to_official_loose_first() {
    let root = temp_root("loose-first");
    write_pack(
        &root.join("data.ypf"),
        &[
            (b"shared.txt".as_slice(), b"pack"),
            (b"pack-only.txt", b"pack"),
        ],
    );
    std::fs::create_dir_all(root.join("data/ysbin")).unwrap();
    std::fs::write(root.join("data/shared.txt"), b"loose").unwrap();
    std::fs::write(root.join("data/ysbin/a.ybn"), b"script").unwrap();

    let project = Project::discover(&root, None).unwrap();
    assert_eq!(project.source_order(), SourceOrder::LooseFirst);
    let source = project.open_source().unwrap();
    assert_eq!(lookup(source.as_ref(), b"shared.txt"), b"loose");
    assert_eq!(lookup(source.as_ref(), b"pack-only.txt"), b"pack");
    assert_eq!(lookup(source.as_ref(), b"ysbin/a.ybn"), b"script");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn resources_overlay_overrides_pack_content() {
    let root = temp_root("resources-overlay");
    write_pack(
        &root.join("data.ypf"),
        &[
            (b"cgsys/title/logo.png".as_slice(), b"pack"),
            (b"cg/ev/ev01.png", b"pack"),
        ],
    );

    let project = Project::discover(&root, None).unwrap();
    assert!(project.resources().is_none());
    let source = project.open_source().unwrap();
    assert_eq!(lookup(source.as_ref(), b"cgsys/title/logo.png"), b"pack");

    std::fs::create_dir_all(root.join("resources/cgsys/title")).unwrap();
    std::fs::write(root.join("resources/cgsys/title/logo.png"), b"patch").unwrap();
    let project = Project::discover(&root, None).unwrap();
    let expected = root.join("resources");
    assert_eq!(project.resources(), Some(expected.as_path()));
    let source = project.open_source().unwrap();
    assert_eq!(lookup(source.as_ref(), b"cgsys/title/logo.png"), b"patch");
    assert_eq!(lookup(source.as_ref(), b"cg/ev/ev01.png"), b"pack");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn resources_overlay_sits_above_loose() {
    let root = temp_root("resources-vs-loose");
    write_pack(
        &root.join("data.ypf"),
        &[(b"cgsys/x.png".as_slice(), b"pack")],
    );
    std::fs::create_dir_all(root.join("data/cgsys")).unwrap();
    std::fs::create_dir_all(root.join("data/ysbin")).unwrap();
    std::fs::write(root.join("data/cgsys/x.png"), b"loose").unwrap();
    std::fs::create_dir_all(root.join("data/resources/cgsys")).unwrap();
    std::fs::write(root.join("data/resources/cgsys/x.png"), b"resources").unwrap();

    let project = Project::discover(&root, None).unwrap();
    let source = project.open_source().unwrap();
    assert_eq!(lookup(source.as_ref(), b"cgsys/x.png"), b"resources");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn patch_root_resources_fallback_and_precedence() {
    let root = temp_root("patch-root-game");
    let patch = temp_root("patch-root-romfs");
    write_pack(
        &root.join("data.ypf"),
        &[
            (b"cg/ev/a.png".as_slice(), b"pack-a"),
            (b"cg/ev/b.png", b"pack-b"),
            (b"cg/ev/c.png", b"pack-c"),
        ],
    );
    std::fs::create_dir_all(patch.join("resources/cg/ev")).unwrap();
    std::fs::write(patch.join("resources/cg/ev/a.png"), b"romfs-a").unwrap();
    std::fs::write(patch.join("resources/cg/ev/b.png"), b"romfs-b").unwrap();
    std::fs::create_dir_all(root.join("resources/cg/ev")).unwrap();
    std::fs::write(root.join("resources/cg/ev/b.png"), b"sd-b").unwrap();

    let mut project = Project::discover(&root, None).unwrap();
    project.set_patch_root(Some(patch.clone()));
    let source = project.open_source().unwrap();
    assert_eq!(lookup(source.as_ref(), b"cg/ev/a.png"), b"romfs-a");
    assert_eq!(lookup(source.as_ref(), b"cg/ev/b.png"), b"sd-b");
    assert_eq!(lookup(source.as_ref(), b"cg/ev/c.png"), b"pack-c");
    std::fs::remove_dir_all(&root).ok();
    std::fs::remove_dir_all(&patch).ok();
}

#[test]
fn project_checksum_policy_flows_into_open_source() {
    let root = temp_root("checksum-policy");
    write_pack_ex(
        &root.join("data.ypf"),
        &[(b"a.txt".as_slice(), b"patched")],
        true,
    );

    let mut project = Project::discover(&root, None).unwrap();

    assert_eq!(project.checksum_policy(), ChecksumPolicy::Strict);
    let source = project.open_source().unwrap();
    let diag = source
        .open(&LookupKey::new(b"a.txt", CODEC).unwrap())
        .unwrap_err();
    assert_eq!(diag.code, vfs::YPF_CHECKSUM);

    project.set_checksum_policy(ChecksumPolicy::Loose);
    let source = project.open_source().unwrap();
    assert_eq!(lookup(source.as_ref(), b"a.txt"), b"patched");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn pack_first_source_order_puts_pack_above_loose() {
    let root = temp_root("pack-first");
    write_pack(
        &root.join("data.ypf"),
        &[
            (b"shared.txt".as_slice(), b"pack"),
            (b"pack-only.txt", b"pack"),
        ],
    );
    std::fs::create_dir_all(root.join("data/ysbin")).unwrap();
    std::fs::write(root.join("data/shared.txt"), b"loose").unwrap();
    std::fs::write(root.join("data/ysbin/a.ybn"), b"script").unwrap();

    let mut project = Project::discover(&root, None).unwrap();
    project.set_source_order(SourceOrder::PackFirst);
    let source = project.open_source().unwrap();
    assert_eq!(lookup(source.as_ref(), b"shared.txt"), b"pack");
    assert_eq!(lookup(source.as_ref(), b"pack-only.txt"), b"pack");
    assert_eq!(lookup(source.as_ref(), b"ysbin/a.ybn"), b"script");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn mount_puts_updates_above_base_and_below_loose() {
    let root = temp_root("upd-mount");
    write_pack(
        &root.join("data.ypf"),
        &[(b"a.txt".as_slice(), b"base"), (b"shared.txt", b"base")],
    );
    write_pack(
        &root.join("update1.ypf"),
        &[(b"shared.txt", b"u1"), (b"only1.txt", b"one")],
    );
    std::fs::create_dir_all(root.join("data/cg")).unwrap();
    std::fs::write(root.join("data/shared.txt"), b"loose").unwrap();
    std::fs::write(root.join("data/cg/x.png"), b"png").unwrap();

    let project = Project::discover(&root, None).unwrap();
    let mount = project.mount().unwrap();

    assert_eq!(mount.open_path(b"shared.txt").unwrap(), b"loose");
    assert_eq!(mount.open_path(b"a.txt").unwrap(), b"base");
    assert_eq!(mount.open_path(b"only1.txt").unwrap(), b"one");
    assert_eq!(mount.open_path(b"cg/x.png").unwrap(), b"png");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn pac_directory_multipack_is_discovered_and_non_ypf_is_skipped() {
    let root = temp_root("pac-multi");
    write_pack(&root.join("pac/bn.ypf"), &[(b"ysbin/a.ybn", b"script")]);
    write_pack(&root.join("pac/cg.ypf"), &[(b"cg/b.png", b"png")]);
    write_pack(&root.join("pac/update1.ypf"), &[(b"cg/b.png", b"png-u1")]);

    std::fs::write(root.join("pac/ed01.ypf"), [0x00, 0x00, 0x01, 0xba, 0x21]).unwrap();

    let project = Project::discover(&root, None).unwrap();
    let packs = project.packs();
    let names: Vec<String> = packs
        .base
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        vec!["bn.ypf", "cg.ypf"],
        "base packs sort deterministically by file name"
    );
    assert_eq!(packs.updates.len(), 1);
    assert_eq!(
        packs.skipped.len(),
        1,
        "ed01.ypf is not a YPF; skipped and counted"
    );

    let source = project.open_source().unwrap();
    assert_eq!(lookup(source.as_ref(), b"ysbin/a.ybn"), b"script");

    assert_eq!(lookup(source.as_ref(), b"cg/b.png"), b"png-u1");

    let info = project.describe();
    assert_eq!(info.kind, "packed");
    assert_eq!((info.packs, info.updates, info.skipped), (2, 1, 1));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn root_and_pac_packs_are_both_scanned() {
    let root = temp_root("root-pac");
    write_pack(&root.join("data.ypf"), &[(b"a.txt".as_slice(), b"root")]);
    write_pack(&root.join("pac/extra.ypf"), &[(b"b.txt", b"pac")]);

    let project = Project::discover(&root, None).unwrap();
    assert_eq!(project.describe().packs, 2);
    let source = project.open_source().unwrap();
    assert_eq!(lookup(source.as_ref(), b"a.txt"), b"root");
    assert_eq!(lookup(source.as_ref(), b"b.txt"), b"pac");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn loose_only_project_uses_data_directory() {
    let root = temp_root("loose-only");
    std::fs::create_dir_all(root.join("data/ysbin")).unwrap();
    std::fs::write(root.join("data/ysbin/yst00000.ybn"), b"loose").unwrap();

    let project = Project::discover(&root, None).unwrap();
    assert_eq!(project.describe().kind, "loose");
    assert_eq!(project.data_root(), root.join("data"));
    let source = project.open_source().unwrap();
    assert_eq!(lookup(source.as_ref(), b"ysbin/yst00000.ybn"), b"loose");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn preferred_pack_overrides_base_and_updates_still_layer() {
    let root = temp_root("preferred");
    write_pack(&root.join("aaa.ypf"), &[(b"x.txt".as_slice(), b"aaa")]);
    write_pack(&root.join("zzz.ypf"), &[(b"x.txt", b"zzz")]);
    write_pack(&root.join("update1.ypf"), &[(b"y.txt", b"u1")]);

    let project = Project::discover(&root, Some(&root.join("zzz.ypf"))).unwrap();
    assert_eq!(
        project
            .describe()
            .path
            .file_name()
            .unwrap()
            .to_string_lossy(),
        "zzz.ypf"
    );
    assert_eq!(
        project.describe().packs,
        1,
        "an override mounts only the named base packs"
    );
    let source = project.open_source().unwrap();
    assert_eq!(lookup(source.as_ref(), b"x.txt"), b"zzz");
    assert_eq!(lookup(source.as_ref(), b"y.txt"), b"u1");
    std::fs::remove_dir_all(&root).ok();
}
