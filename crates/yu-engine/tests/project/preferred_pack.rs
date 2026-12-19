use yu_engine::project::Project;

use crate::lookup;
use crate::temp_root;
use crate::write_pack;

#[test]
fn preferred_pack_overrides_base_and_updates_still_layer() {
    let root = temp_root("preferred");
    write_pack(&root.join("aaa.ypf"), &[(b"x.txt".as_slice(), b"aaa")]);
    write_pack(&root.join("zzz.ypf"), &[(b"x.txt", b"zzz")]);
    write_pack(&root.join("update1.ypf"), &[(b"y.txt", b"u1")]);

    let project = Project::discover(&root, Some(&root.join("zzz.ypf"))).unwrap();
    assert_eq!(
        project.describe().path.file_name().unwrap().to_string_lossy(),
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
