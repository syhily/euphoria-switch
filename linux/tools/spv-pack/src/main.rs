use std::env;
use std::fs;
use std::path::Path;

use naga::back::PipelineConstants;
use naga::back::spv::PipelineOptions;
use naga::back::spv::WriterFlags;
use naga::back::spv::write_vec;

struct ShaderSource {
    label: &'static str,
    wgsl: String,
}

fn fnv1a_hex(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn compile_stem(stem: &str, src: &ShaderSource, constants: Option<&[(&str, f64)]>, out_dir: &Path) -> Vec<String> {
    let module = naga::front::wgsl::parse_str(&src.wgsl).unwrap_or_else(|e| panic!("parse {}: {e}", src.label));
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .unwrap_or_else(|e| panic!("validate {}: {e}", src.label));

    let mut names = Vec::new();
    for ep in &module.entry_points {
        let mut m = if let Some(consts) = constants {
            let map: PipelineConstants = consts.iter().map(|(k, v)| ((*k).to_string(), *v)).collect();
            let (cm, _) = naga::back::pipeline_constants::process_overrides(
                &module,
                &info,
                Some((ep.stage, ep.name.as_str())),
                &map,
            )
            .unwrap_or_else(|e| panic!("process overrides {}: {e:?}", ep.name));
            cm.into_owned()
        } else {
            module.clone()
        };
        let mi = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&m)
            .unwrap_or_else(|e| panic!("validate processed {}: {e}", ep.name));

        let index = m
            .entry_points
            .iter()
            .position(|e| e.stage == ep.stage && e.name == ep.name)
            .unwrap_or_else(|| panic!("entry {} not found after overrides", ep.name));
        let ep_name = m.entry_points[index].name.clone();
        let wg = m.entry_points[index].workgroup_size;
        m.entry_points[index].name = ep_name.clone();
        m.entry_points[index].function.name = Some(ep_name.clone());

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
            shader_stage: ep.stage,
            entry_point: ep_name.clone(),
        };
        let words = write_vec(&m, &mi, &options, Some(&pipeline_options))
            .unwrap_or_else(|e| panic!("spv write {}:{}: {e:?}", src.label, ep_name));
        let mut bytes = Vec::with_capacity(words.len() * 4);
        for w in words {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        let file_name = format!("{stem}.{ep_name}.spv");
        fs::write(out_dir.join(&file_name), bytes).unwrap_or_else(|e| panic!("write {file_name}: {e}"));
        names.push(format!("{ep_name} {} {} {}", wg[0], wg[1], wg[2]));
    }
    names
}

fn main() {
    let mut args = env::args().skip(1);
    let shader_dir = args.next().expect("usage: spv-pack <shader-dir> <out-dir>");
    let out_dir = args.next().expect("missing out-dir");
    let shader_dir = Path::new(&shader_dir);
    let out_dir = Path::new(&out_dir);
    fs::create_dir_all(out_dir).expect("create out-dir");

    for entry in fs::read_dir(out_dir).expect("read out-dir") {
        let path = entry.expect("entry").path();
        if path.is_file() {
            fs::remove_file(path).expect("clean stale file");
        }
    }

    let read_wgsl =
        |name: &str| fs::read_to_string(shader_dir.join(name)).unwrap_or_else(|e| panic!("read {name}: {e}"));
    let exact_compose = format!(
        "{}\n{}\n{}\n",
        read_wgsl("exact_compose_head.wgsl"),
        read_wgsl("exact_qword_kernels.wgsl"),
        read_wgsl("exact_compose_tail.wgsl")
    );

    let sources = vec![
        ShaderSource {
            label: "paint",
            wgsl: read_wgsl("paint.wgsl"),
        },
        ShaderSource {
            label: "lerp",
            wgsl: read_wgsl("lerp.wgsl"),
        },
        ShaderSource {
            label: "merge",
            wgsl: read_wgsl("merge.wgsl"),
        },
        ShaderSource {
            label: "composite",
            wgsl: read_wgsl("composite.wgsl"),
        },
        ShaderSource {
            label: "transform",
            wgsl: read_wgsl("transform.wgsl"),
        },
        ShaderSource {
            label: "resample",
            wgsl: read_wgsl("resample.wgsl"),
        },
        ShaderSource {
            label: "transition",
            wgsl: read_wgsl("transition.wgsl"),
        },
        ShaderSource {
            label: "scale_psb",
            wgsl: read_wgsl("scale_psb.wgsl"),
        },
        ShaderSource {
            label: "scale_psa",
            wgsl: read_wgsl("scale_psa.wgsl"),
        },
        ShaderSource {
            label: "exact_compose",
            wgsl: exact_compose,
        },
    ];

    let mut count = 0usize;
    for src in &sources {
        let key = fnv1a_hex(&src.wgsl);
        let entries = compile_stem(&key, src, None, out_dir);
        fs::write(out_dir.join(format!("{key}.entries")), entries.join("\n") + "\n").expect("write entries");
        count += entries.len();
    }

    let quad_wgsl = read_wgsl("quad.wgsl");
    let quad_key = fnv1a_hex(&quad_wgsl);
    for src_mode in 0u32..13 {
        let constants = [("SRC_MODE", f64::from(src_mode))];
        let name = format!("{quad_key}_src{src_mode}");
        let quad_src = ShaderSource {
            label: "quad",
            wgsl: quad_wgsl.clone(),
        };
        let entries = compile_stem(&name, &quad_src, Some(&constants), out_dir);
        fs::write(out_dir.join(format!("{name}.entries")), entries.join("\n") + "\n").expect("write quad entries");
        count += entries.len();
    }

    println!(
        "spv-pack: wrote {count} precompiled SPIR-V modules into {}",
        out_dir.display()
    );
}
