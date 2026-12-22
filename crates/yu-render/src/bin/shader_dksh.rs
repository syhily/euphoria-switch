#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use yu_render::wgpu::shader_specs::collect_program_stages;
use yu_render::wgpu::shader_specs::pipeline_programs;
use yu_shader::uam;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let out = PathBuf::from(args.get(1).map(String::as_str).unwrap_or("switch/shaders"));
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let programs = pipeline_programs();
    let stages = collect_program_stages(&programs)?;
    let mut manifest = String::new();
    for stage in &stages {
        let uam_stage = match stage.stage {
            naga::ShaderStage::Vertex => uam::StageKind::Vertex,
            naga::ShaderStage::Compute => uam::StageKind::Compute,
            _ => uam::StageKind::Fragment,
        };
        let dksh = uam::compile(uam_stage, &stage.glsl).map_err(|e| format!("{}: {e}", stage.key))?;
        std::fs::write(out.join(format!("{}.dksh", stage.key)), &dksh).map_err(|e| e.to_string())?;
        manifest.push_str(&format!("{}\t{}.dksh\n", stage.key, stage.key));
    }
    std::fs::write(out.join("manifest.tsv"), &manifest).map_err(|e| e.to_string())?;
    println!(
        "shader-dksh: compiled {} shader stages into {}",
        stages.len(),
        out.display()
    );
    Ok(())
}
