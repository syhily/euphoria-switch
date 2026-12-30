use std::collections::BTreeSet;
use std::error::Error;
use std::fmt::Write;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use naga::ShaderStage;
use yu_shader::pipeline::StageSampling;
use yu_shader::plan;
use yu_shader::plan::Budget;
use yu_shader::plan::StageVariant;

fn word(data: &[u8], offset: usize) -> Result<u32, Box<dyn Error>> {
    Ok(u32::from_le_bytes(
        data.get(offset..offset + 4).ok_or("truncated DKSH")?.try_into()?,
    ))
}

fn stage_kind(stage: ShaderStage) -> Result<(&'static str, u32), Box<dyn Error>> {
    match stage {
        ShaderStage::Vertex => Ok(("vert", 0)),
        ShaderStage::Fragment => Ok(("frag", 1)),
        ShaderStage::Compute => Ok(("comp", 5)),
        _ => Err("unsupported shader stage".into()),
    }
}

fn within_budget(variant: &StageVariant, code: u32, gprs: u32, scratch: u32) -> Result<(), Box<dyn Error>> {
    let limits = variant.budget.limits();
    let name = plan::program_spec(variant.program).name;
    if !(1..=limits.gprs).contains(&gprs) {
        return Err(format!("{name} / {} uses {gprs} GPRs, budget {}", variant.entry, limits.gprs).into());
    }
    if scratch > limits.scratch {
        return Err(format!(
            "{name} / {} uses {scratch} scratch bytes, budget {}",
            variant.entry, limits.scratch
        )
        .into());
    }
    if code > limits.code_bytes {
        return Err(format!(
            "{name} / {} uses {code} code bytes, budget {}",
            variant.entry, limits.code_bytes
        )
        .into());
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let dir = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("usage: shader-dksh OUTPUT_DIRECTORY")?,
    );
    let uam = std::env::var_os("UAM").unwrap_or_else(|| "uam".into());
    fs::create_dir_all(&dir)?;
    let mut index = format!("# plan={} stages={}\n", plan::plan_hash(), plan::stages().len());
    let mut seen = BTreeSet::new();
    let mut code_bytes = 0u64;
    let mut queue_bytes = 2048;
    for variant in plan::stages() {
        let (kind, expected) = stage_kind(variant.stage)?;
        let mut sampling = StageSampling::default();
        let shader = plan::deko3d_glsl(variant, &mut sampling)?;
        if !seen.insert(shader.key.clone()) {
            continue;
        }
        let name = plan::program_spec(variant.program).name;
        let input = dir.join(format!("{}.{}", shader.key, kind));
        let output = dir.join(format!("{}.dksh", shader.key));
        fs::write(&input, &shader.glsl)?;
        let status = Command::new(&uam)
            .args(["-s", kind, "-o"])
            .arg(&output)
            .arg(&input)
            .status()?;
        if !status.success() {
            return Err(format!("uam {status}: {name} / {} ({})", variant.entry, shader.key).into());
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
            return Err(format!("invalid DKSH: {}.dksh", shader.key).into());
        }
        let gprs = word(&data, table + 8)?;
        let scratch = word(&data, table + 20)?;
        println!("{name} {} code={code} gprs={gprs} scratch={scratch}", variant.entry);
        within_budget(variant, code, gprs, scratch)?;
        if variant.budget == Budget::ExactCompose {
            fs::copy(&output, dir.join(format!("{}.dksh", variant.entry)))?;
        }
        code_bytes += u64::from(code);
        queue_bytes = queue_bytes.max(scratch.next_multiple_of(512));
        writeln!(index, "{}\t{}.dksh\t{name}\t{}", shader.key, shader.key, variant.entry)?;
    }
    fs::write(dir.join("manifest.tsv"), index)?;
    println!(
        "{} stages, {code_bytes} code bytes, {queue_bytes} scratch bytes/warp",
        seen.len()
    );
    Ok(())
}
