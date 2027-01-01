use std::path::Path;
use std::process::Command;
use std::process::Stdio;

pub fn picker_commands(start_dir: &Path, title: &str) -> Vec<(String, Vec<String>)> {
    let start = start_dir.to_string_lossy().into_owned();
    let mut zenity_dir = start.clone();
    if !zenity_dir.ends_with('/') {
        zenity_dir.push('/');
    }
    vec![
        (
            "kdialog".to_string(),
            vec![
                "--title".to_string(),
                title.to_string(),
                "--getexistingdirectory".to_string(),
                start,
            ],
        ),
        (
            "zenity".to_string(),
            vec![
                "--file-selection".to_string(),
                "--directory".to_string(),
                "--title".to_string(),
                title.to_string(),
                "--filename".to_string(),
                zenity_dir,
            ],
        ),
    ]
}

pub fn parse_picked_stdout(stdout: &[u8]) -> Option<std::path::PathBuf> {
    let text = String::from_utf8_lossy(stdout);
    let trimmed = text.trim().trim_matches('\0').trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(trimmed))
    }
}

pub fn run_picker_commands(commands: &[(String, Vec<String>)]) -> Option<std::path::PathBuf> {
    for (program, args) in commands {
        let result = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        let Ok(out) = result else {
            continue;
        };
        if !out.status.success() {
            return None;
        }
        return parse_picked_stdout(&out.stdout).filter(|p| p.is_dir());
    }
    None
}

pub fn pick_game_folder_dialog(start_dir: &Path, title: &str) -> Option<std::path::PathBuf> {
    run_picker_commands(&picker_commands(start_dir, title))
}
