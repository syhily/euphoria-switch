use std::collections::BTreeSet;
use std::error::Error;
use std::fmt::Write;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use naga::ShaderStage;
use yu_render::wgpu::shader_specs::collect_program_stages;
use yu_render::wgpu::shader_specs::pipeline_programs;

fn word(data: &[u8], offset: usize) -> Result<u32, Box<dyn Error>> {
    Ok(u32::from_le_bytes(
        data.get(offset..offset + 4).ok_or("truncated DKSH")?.try_into()?,
    ))
}

fn main() -> Result<(), Box<dyn Error>> {
    let dir = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("usage: shader-dksh OUTPUT_DIRECTORY")?,
    );
    let uam = std::env::var_os("UAM").unwrap_or_else(|| "uam".into());
    fs::create_dir_all(&dir)?;
    let mut index = String::new();
    let mut seen = BTreeSet::new();
    let mut code_bytes = 0u64;
    let mut queue_bytes = 2048;
    for mut program in pipeline_programs() {
        for stage in std::mem::take(&mut program.stages) {
            let entry = stage.entry_point;
            let (kind, expected) = match stage.stage {
                ShaderStage::Vertex => ("vert", 0),
                ShaderStage::Fragment => ("frag", 1),
                ShaderStage::Compute => ("comp", 5),
                _ => return Err("unsupported shader stage".into()),
            };
            program.stages = vec![stage];
            let shader = collect_program_stages(std::slice::from_ref(&program))?
                .pop()
                .ok_or("missing stage")?;
            if !seen.insert(shader.key.clone()) {
                continue;
            }
            let input = dir.join(format!("{}.{}", shader.key, kind));
            let name = format!("{}.dksh", shader.key);
            let output = dir.join(&name);
            fs::write(&input, &shader.glsl)?;
            let status = Command::new(&uam)
                .args(["-s", kind, "-o"])
                .arg(&output)
                .arg(&input)
                .status()?;
            if !status.success() {
                return Err(format!("uam {status}: {} / {entry} ({})", program.name, shader.key).into());
            }
            let data = fs::read(&output)?;
            let control = word(&data, 8)? as usize;
            let code = word(&data, 12)?;
            let table = word(&data, 16)? as usize;
            if word(&data, 0)? != 0x48534b44
                || word(&data, 4)? != 24
                || word(&data, 20)? != 1
                || table < 24
                || table + 64 > control
                || control + code as usize != data.len()
                || !control.is_multiple_of(256)
                || code == 0
                || !code.is_multiple_of(256)
                || word(&data, table)? != expected
            {
                return Err(format!("invalid DKSH: {name}").into());
            }
            let gprs = word(&data, table + 8)?;
            let scratch = word(&data, table + 20)?;
            println!("{} {entry} code={code} gprs={gprs} scratch={scratch}", program.name);
            if program.name == "exact compose" {
                if code > 32 * 1024 || gprs > 64 || scratch > 4096 {
                    return Err(format!("{entry} exceeds exact kernel budget: {name}").into());
                }
                fs::copy(&output, dir.join(format!("{entry}.dksh")))?;
            }
            if !(1..=255).contains(&gprs) || scratch > 65536 {
                return Err(format!("shader exceeds Switch budget: {name}").into());
            }
            code_bytes += u64::from(code);
            queue_bytes = queue_bytes.max(scratch.next_multiple_of(512));
            writeln!(index, "{}\t{name}", shader.key)?;
        }
    }
    fs::write(dir.join("manifest.tsv"), index)?;
    println!(
        "{} stages, {code_bytes} code bytes, {queue_bytes} scratch bytes/warp",
        seen.len()
    );
    Ok(())
}
