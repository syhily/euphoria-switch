use yu_engine::project::Project;

fn main() {
    let project = Project::discover(std::path::Path::new("game"), None).unwrap();
    let mount = project.mount().unwrap();
    for key in [
        "cgsys\\config\\tip_esc_thumb.png",
        "cgsys\\config\\tip_esc_thumb",
        "cgsys\\config\\system\\tip_esc_thumb.png",
    ] {
        if let Ok(b) = mount.open_path(key.as_bytes()) {
            println!(
                "found {key} len={} png_magic={} ct={}",
                b.len(),
                b.starts_with(b"\x89PNG"),
                if b.len() > 25 { b[25] } else { 0 }
            );
            if b.starts_with(b"\x89PNG") {
                std::fs::write(format!("/tmp/{}", key.replace('\\', "_")), &b).unwrap();
            }
        } else {
            println!("miss {key}");
        }
    }
}
