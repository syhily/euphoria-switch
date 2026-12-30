use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use metallib_pack::entry_point_index;
use metallib_pack::entry_point_resources;
use metallib_pack::hide_unused_constants;
use naga::ShaderStage;
use naga::back::msl;
use naga::back::msl::PipelineOptions;
use naga::back::msl::VertexBufferMapping;
use naga::back::msl::VertexBufferStepMode;
use naga_types::VertexFormat;
use yu_shader::plan;
use yu_shader::plan::StageVariant;

fn vertex_mappings() -> Vec<VertexBufferMapping> {
    vec![VertexBufferMapping {
        id: 30,
        stride: 20,
        step_mode: VertexBufferStepMode::ByVertex,
        attributes: vec![
            naga::back::msl::AttributeMapping {
                shader_location: 0,
                offset: 0,
                format: VertexFormat::Float32x2,
            },
            naga::back::msl::AttributeMapping {
                shader_location: 1,
                offset: 8,
                format: VertexFormat::Float32x2,
            },
            naga::back::msl::AttributeMapping {
                shader_location: 2,
                offset: 16,
                format: VertexFormat::Float32,
            },
        ],
    }]
}

fn compile_stage(
    variant: &StageVariant,
    spec: &plan::ProgramSpec,
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    stem: &str,
    tmp_dir: &Path,
    out_dir: &Path,
) -> String {
    let constants = yu_shader::backend::constants(variant.constants);
    let (specialized, specialized_info) = plan::specialize(module, info, variant.stage, variant.entry, &constants)
        .unwrap_or_else(|e| panic!("specialize {stem}:{}: {e}", variant.entry));
    let mut module = specialized.into_owned();
    let info = specialized_info.into_owned();
    let ep_index = entry_point_index(&module, variant.stage, variant.entry);
    hide_unused_constants(&mut module, &info, ep_index);

    let groups = (spec.groups)();
    let mut per_entry_map = msl::EntryPointResourceMap::new();
    per_entry_map.insert(variant.entry.to_string(), entry_point_resources(&groups, variant.stage));
    let options = msl::Options {
        lang_version: (2, 4),
        fake_missing_bindings: false,
        per_entry_point_map: per_entry_map,
        ..Default::default()
    };
    let pipeline_options = PipelineOptions {
        entry_point: Some((variant.stage, variant.entry.to_string())),
        allow_and_force_point_size: false,
        vertex_pulling_transform: false,
        vertex_buffer_mappings: if variant.stage == ShaderStage::Vertex && spec.vertex_buffers {
            vertex_mappings()
        } else {
            Vec::new()
        },
        binding_array_length_map: Default::default(),
    };
    let (source, translated) = msl::write_string(&module, &info, &options, &pipeline_options)
        .unwrap_or_else(|e| panic!("MSL write {stem}:{}: {e:?}", variant.entry));
    let msl_name = translated.entry_point_names[0]
        .as_ref()
        .expect("translated entry name")
        .clone();

    let metal_path = tmp_dir.join(format!("{stem}.{msl_name}.metal"));
    let air_path = tmp_dir.join(format!("{stem}.{msl_name}.air"));
    let lib_path = out_dir.join(format!("{stem}.{msl_name}.metallib"));
    fs::write(&metal_path, &source).unwrap_or_else(|e| panic!("write {}: {e}", metal_path.display()));

    let compile = Command::new("xcrun")
        .args(["-sdk", "macosx", "metal", "-c"])
        .arg(&metal_path)
        .arg("-o")
        .arg(&air_path)
        .status()
        .expect("run metal");
    assert!(compile.success(), "metal -c failed for {}", metal_path.display());
    let link = Command::new("xcrun")
        .args(["-sdk", "macosx", "metallib"])
        .arg(&air_path)
        .arg("-o")
        .arg(&lib_path)
        .status()
        .expect("run metallib");
    assert!(link.success(), "metallib failed for {}", lib_path.display());
    let wg = module.entry_points[ep_index].workgroup_size;
    format!("{msl_name} {} {} {}", wg[0], wg[1], wg[2])
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let out_dir = PathBuf::from(args.next().expect("usage: metallib-pack <out-dir>"));
    fs::create_dir_all(&out_dir).expect("create out-dir");
    for entry in fs::read_dir(&out_dir).expect("list out-dir") {
        let path = entry.expect("dir entry").path();
        if path
            .extension()
            .is_some_and(|ext| ext == "entries" || ext == "metallib")
        {
            let _ = fs::remove_file(path);
        }
    }

    let tmp_dir = out_dir.join(".build");
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).expect("create tmp_dir");

    let mut built = 0usize;
    let mut entries_by_stem: Vec<(String, Vec<String>)> = Vec::new();
    for spec in plan::programs() {
        let (module, info) = plan::parse(spec.program).unwrap_or_else(|e| panic!("{e}"));
        for variant in plan::stages_of(spec.program) {
            let stem = plan::desktop_stem(variant);
            let row = compile_stage(variant, spec, &module, &info, &stem, &tmp_dir, &out_dir);
            match entries_by_stem.iter_mut().find(|(existing, _)| *existing == stem) {
                Some((_, rows)) => rows.push(row),
                None => entries_by_stem.push((stem, vec![row])),
            }
            built += 1;
        }
    }
    for (stem, rows) in entries_by_stem {
        let mut text = format!("# plan={}\n", plan::plan_hash());
        text.push_str(&rows.join("\n"));
        text.push('\n');
        fs::write(out_dir.join(format!("{stem}.entries")), text).expect("write entries");
    }

    fs::remove_dir_all(&tmp_dir).expect("clean tmp_dir");
    println!(
        "metallib-pack: wrote {built} precompiled metallib modules into {}",
        out_dir.display()
    );
}
