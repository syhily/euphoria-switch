use std::env;
use std::fs;
use std::path::Path;

use naga::back::spv::PipelineOptions;
use naga::back::spv::WriterFlags;
use naga::back::spv::write_vec;
use yu_shader::plan;
use yu_shader::plan::StageVariant;

fn compile_stage(
    variant: &StageVariant,
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    stem: &str,
    out_dir: &Path,
) -> String {
    let constants = yu_shader::backend::constants(variant.constants);
    let (m, mi) = plan::specialize(module, info, variant.stage, variant.entry, &constants)
        .unwrap_or_else(|e| panic!("specialize {}:{}: {e}", stem, variant.entry));

    let mut binding_keys: Vec<naga::ResourceBinding> = Vec::new();
    for (_, var) in m.global_variables.iter() {
        if let Some(rb) = var.binding
            && !binding_keys
                .iter()
                .any(|seen| seen.group == rb.group && seen.binding == rb.binding)
        {
            binding_keys.push(rb);
        }
    }
    binding_keys.sort_by_key(|rb| (rb.group, rb.binding));

    let mut options = naga::back::spv::Options {
        lang_version: (1, 3),
        flags: WriterFlags::LABEL_VARYINGS | WriterFlags::FORCE_POINT_SIZE,
        fake_missing_bindings: false,
        ..naga::back::spv::Options::default()
    };
    let mut next_binding: std::collections::BTreeMap<u32, u32> = std::collections::BTreeMap::new();
    for rb in binding_keys {
        let next = next_binding.entry(rb.group).or_insert(0);
        let var_type = m
            .global_variables
            .iter()
            .find(|(_, v)| {
                v.binding
                    .is_some_and(|b| b.group == rb.group && b.binding == rb.binding)
            })
            .map(|(_, v)| v.ty);
        let array_size = var_type.and_then(|ty| match m.types[ty].inner {
            naga::TypeInner::BindingArray {
                size: naga::ArraySize::Constant(nz),
                ..
            } => Some(nz.get()),
            _ => None,
        });
        options.binding_map.insert(
            rb,
            naga::back::spv::BindingInfo {
                descriptor_set: rb.group,
                binding: *next,
                binding_array_size: array_size,
                external_texture: false,
            },
        );
        *next += 1;
    }
    let pipeline_options = PipelineOptions {
        shader_stage: variant.stage,
        entry_point: variant.entry.to_string(),
    };
    let words = write_vec(&m, &mi, &options, Some(&pipeline_options))
        .unwrap_or_else(|e| panic!("spv write {}:{}: {e:?}", stem, variant.entry));
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for w in words {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    let file_name = format!("{stem}.{}.spv", variant.entry);
    fs::write(out_dir.join(&file_name), bytes).unwrap_or_else(|e| panic!("write {file_name}: {e}"));
    let index = m
        .entry_points
        .iter()
        .position(|e| e.stage == variant.stage && e.name == variant.entry)
        .unwrap_or_else(|| panic!("entry {} not found after overrides", variant.entry));
    let wg = m.entry_points[index].workgroup_size;
    format!("{} {} {} {}", variant.entry, wg[0], wg[1], wg[2])
}

fn main() {
    let mut args = env::args().skip(1);
    let out_dir = args.next().expect("usage: spv-pack <out-dir>");
    let out_dir = Path::new(&out_dir);
    fs::create_dir_all(out_dir).expect("create out-dir");

    for entry in fs::read_dir(out_dir).expect("read out-dir") {
        let path = entry.expect("entry").path();
        if path.is_file() {
            fs::remove_file(path).expect("clean stale file");
        }
    }

    let mut count = 0usize;
    let mut entries_by_stem: Vec<(String, Vec<String>)> = Vec::new();
    for spec in plan::programs() {
        let (module, info) = plan::parse(spec.program).unwrap_or_else(|e| panic!("{e}"));
        for variant in plan::stages_of(spec.program) {
            let stem = plan::desktop_stem(variant);
            let row = compile_stage(variant, &module, &info, &stem, out_dir);
            match entries_by_stem.iter_mut().find(|(existing, _)| *existing == stem) {
                Some((_, rows)) => rows.push(row),
                None => entries_by_stem.push((stem, vec![row])),
            }
            count += 1;
        }
    }
    for (stem, rows) in entries_by_stem {
        let mut text = format!("# plan={}\n", plan::plan_hash());
        text.push_str(&rows.join("\n"));
        text.push('\n');
        fs::write(out_dir.join(format!("{stem}.entries")), text).expect("write entries");
    }

    println!(
        "spv-pack: wrote {count} precompiled SPIR-V modules into {}",
        out_dir.display()
    );
}
