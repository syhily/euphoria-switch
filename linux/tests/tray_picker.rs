#![allow(clippy::unwrap_used)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use euphoria_linux::dialog_ui::parse_picked_stdout;
use euphoria_linux::dialog_ui::picker_commands;
use euphoria_linux::dialog_ui::run_picker_commands;
use euphoria_linux::tray::build_menu_entries;
use euphoria_linux::tray::escape_sni_label;
use euphoria_linux::tray::localized_menu_label;
use euphoria_linux::tray::rgba_to_sni_argb;
use yu_gfx::MenuItemInfo;

static SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("euphoria-linux-tray-{}-{label}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_script(path: &PathBuf, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

fn item(name: &[u8], id: &[u8], code: i64) -> MenuItemInfo {
    MenuItemInfo {
        id: id.to_vec(),
        name: name.to_vec(),
        z: 0,
        enabled: true,
        check: false,
        code,
        is_separator: false,
        has_children: false,
    }
}

#[test]
fn sni_argb_byte_order_and_label_escaping() {
    assert_eq!(
        rgba_to_sni_argb(&[10, 20, 30, 40, 1, 2, 3, 4, 99]),
        vec![40, 10, 20, 30, 4, 1, 2, 3]
    );
    assert_eq!(escape_sni_label("a_b_c"), "a__b__c");
}

#[test]
fn menu_labels_strip_mnemonics_and_translate_common_items() {
    let end_x: &[u8] = &[0x8f, 0x49, 0x97, 0xb9, 0x28, 0x26, 0x58, 0x29];
    let end_plain: &[u8] = &[0x8f, 0x49, 0x97, 0xb9];
    assert_eq!(localized_menu_label(end_x, b"menu1"), "退出(&X)");
    assert_eq!(localized_menu_label(end_plain, b"menu2"), "退出");
    assert_eq!(localized_menu_label(b"Open &File", b"menu3"), "Open File");
    assert_eq!(localized_menu_label(b"", b"fallback-id"), "fallback-id");
}

#[test]
fn menu_entries_recursion_is_bounded_and_separators_kept() {
    let mut root = vec![item(b"A", b"r/1", 11)];
    root.push(MenuItemInfo {
        is_separator: true,
        ..item(b"", b"r/sep", 0)
    });
    root.push(MenuItemInfo {
        has_children: true,
        ..item(b"Sub", b"r/sub", 0)
    });

    let mut children_of = |id: &[u8]| {
        if id == b"r/sub" {
            vec![MenuItemInfo {
                has_children: true,
                ..item(b"Child", id, 99)
            }]
        } else {
            Vec::new()
        }
    };
    let entries = build_menu_entries(&root, 0, &mut children_of);
    assert_eq!(entries.len(), 3);
    assert!(entries[1].is_separator);
    assert_eq!(entries[2].children.len(), 1);
    assert_eq!(entries[2].children[0].code, 99);
}

#[test]
fn picker_command_order_and_stdout_parsing() {
    let cmds = picker_commands(std::path::Path::new("/tmp/game dir"), "Choose & Dir");
    assert_eq!(cmds[0].0, "kdialog");
    assert_eq!(cmds[1].0, "zenity");
    assert!(cmds[0].1.iter().any(|a| a == "/tmp/game dir"));
    assert!(cmds[1].1.iter().any(|a| a == "/tmp/game dir/"));

    assert_eq!(parse_picked_stdout(b"/foo/bar\n"), Some(PathBuf::from("/foo/bar")));
    assert_eq!(parse_picked_stdout(b"  \n"), None);
}

#[test]
fn picker_runner_respects_cancel_without_second_prompt() {
    let dir = temp_dir("picker-cancel");
    let target_dir = dir.join("chosen");
    fs::create_dir_all(&target_dir).unwrap();
    let marker = dir.join("second-called");

    let first = dir.join("kdialog");
    let second = dir.join("zenity");
    write_script(&first, "exit 1");
    write_script(
        &second,
        &format!("touch '{}'; echo '{}'", marker.display(), target_dir.display()),
    );

    let cmds = vec![
        (first.to_string_lossy().into_owned(), Vec::new()),
        (second.to_string_lossy().into_owned(), Vec::new()),
    ];
    assert_eq!(run_picker_commands(&cmds), None);
    assert!(
        !marker.exists(),
        "second picker must not run after user cancelled first"
    );

    write_script(&first, &format!("printf '%s\\n' '{}'", target_dir.display()));
    assert_eq!(run_picker_commands(&cmds), Some(target_dir));

    let missing = dir.join("missing-binary");
    let fallback_cmds = vec![
        (missing.to_string_lossy().into_owned(), Vec::new()),
        (second.to_string_lossy().into_owned(), Vec::new()),
    ];
    assert_eq!(run_picker_commands(&fallback_cmds), Some(dir.join("chosen")));
    assert!(marker.exists(), "second picker runs when first binary is missing");

    let _ = fs::remove_dir_all(&dir);
}
