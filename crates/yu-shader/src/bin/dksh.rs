use std::path::PathBuf;

use yu_shader::compile as uam;
use yu_shader::stages;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let out = PathBuf::from(args.get(1).map(String::as_str).unwrap_or("switch/shaders"));
    let src = PathBuf::from(
        args.get(2)
            .map(String::as_str)
            .unwrap_or("crates/yu-render/src/wgpu/shaders"),
    );
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let mut manifest = String::new();
    let stages = stages::collect(&src)?;
    for stage in &stages {
        let uam_stage = match stage.stage {
            naga::ShaderStage::Vertex => uam::Stage::Vertex,
            naga::ShaderStage::Fragment => uam::Stage::Fragment,
            naga::ShaderStage::Compute => uam::Stage::Compute,
            _ => continue,
        };
        let dksh = uam::compile(uam_stage, &stage.glsl)
            .map_err(|e| format!("{}: {e}", stage.source.display()))?;
        std::fs::write(out.join(stage.name()), &dksh).map_err(|e| e.to_string())?;
        manifest.push_str(&format!("{}\t{}\n", stage.key, stage.name()));
    }
    std::fs::write(out.join("manifest.tsv"), &manifest).map_err(|e| e.to_string())?;
    println!(
        "dksh: compiled {} shader stages into {}",
        stages.len(),
        out.display()
    );
    Ok(())
}
