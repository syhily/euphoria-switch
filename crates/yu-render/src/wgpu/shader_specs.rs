use naga::back::PipelineConstants;
use wgpu::BindGroupLayoutEntry;
use yu_gfx::BlendMode;
use yu_shader::pipeline::StageBuildOptions;

use crate::wgpu::layout_entries;
use crate::wgpu::pipelines::blend_state;
use crate::wgpu::pipelines::src_mode;

const PRESENT_WGSL: &str = include_str!("shaders/present.wgsl");
const TEXT_GLYPH_WGSL: &str = include_str!("shaders/text_glyph.wgsl");

pub struct StageProgram {
    pub stage: naga::ShaderStage,
    pub entry_point: &'static str,
    pub constants: PipelineConstants,
}

pub struct PipelineProgram {
    pub name: &'static str,
    pub wgsl: &'static str,
    pub groups: Vec<Vec<BindGroupLayoutEntry>>,
    pub stages: Vec<StageProgram>,
}

fn quad_layout() -> Vec<Vec<BindGroupLayoutEntry>> {
    vec![layout_entries::quad_entries()]
}

fn render_program(
    name: &'static str,
    wgsl: &'static str,
    groups: Vec<Vec<BindGroupLayoutEntry>>,
    fragment: &'static str,
) -> PipelineProgram {
    PipelineProgram {
        name,
        wgsl,
        groups,
        stages: vec![
            StageProgram {
                stage: naga::ShaderStage::Vertex,
                entry_point: "vs_main",
                constants: PipelineConstants::new(),
            },
            StageProgram {
                stage: naga::ShaderStage::Fragment,
                entry_point: fragment,
                constants: PipelineConstants::new(),
            },
        ],
    }
}

pub fn pipeline_programs() -> Vec<PipelineProgram> {
    let mut programs = Vec::new();
    let mut seen_quad = std::collections::BTreeSet::new();
    for mode in BlendMode::ALL {
        for opaque_tex in [false, true] {
            let Some(sm) = src_mode(mode) else { continue };
            if blend_state(mode).is_none() {
                continue;
            }
            let constants: PipelineConstants = [
                ("SRC_MODE".to_string(), f64::from(sm)),
                ("OPAQUE_TEX".to_string(), if opaque_tex { 1.0 } else { 0.0 }),
            ]
            .into_iter()
            .collect();
            let key = format!("{sm}:{opaque_tex}");
            if seen_quad.insert(key) {
                programs.push(PipelineProgram {
                    name: "quad",
                    wgsl: crate::wgpu::shaders::QUAD,
                    groups: quad_layout(),
                    stages: vec![
                        StageProgram {
                            stage: naga::ShaderStage::Vertex,
                            entry_point: "vs_main",
                            constants: constants.clone(),
                        },
                        StageProgram {
                            stage: naga::ShaderStage::Fragment,
                            entry_point: "fs_main",
                            constants,
                        },
                    ],
                });
            }
        }
    }
    programs.push(PipelineProgram {
        name: "quad normal pixel",
        wgsl: crate::wgpu::shaders::QUAD,
        groups: quad_layout(),
        stages: vec![
            StageProgram {
                stage: naga::ShaderStage::Vertex,
                entry_point: "vs_main",
                constants: PipelineConstants::from_iter([("SRC_MODE".to_string(), 3.0)]),
            },
            StageProgram {
                stage: naga::ShaderStage::Fragment,
                entry_point: "fs_main",
                constants: PipelineConstants::from_iter([("SRC_MODE".to_string(), 3.0)]),
            },
        ],
    });
    programs.push(PipelineProgram {
        name: "quad merge2",
        wgsl: crate::wgpu::shaders::QUAD,
        groups: quad_layout(),
        stages: vec![
            StageProgram {
                stage: naga::ShaderStage::Vertex,
                entry_point: "vs_main",
                constants: PipelineConstants::from_iter([("SRC_MODE".to_string(), 0.0)]),
            },
            StageProgram {
                stage: naga::ShaderStage::Fragment,
                entry_point: "fs_main",
                constants: PipelineConstants::from_iter([("SRC_MODE".to_string(), 0.0)]),
            },
        ],
    });
    programs.push(render_program(
        "paint",
        crate::wgpu::shaders::PAINT,
        vec![layout_entries::paint_entries()],
        "fs_main",
    ));
    programs.push(render_program(
        "layer merge",
        crate::wgpu::shaders::MERGE,
        vec![layout_entries::layer_merge_entries()],
        "fs_main",
    ));
    programs.push(render_program(
        "composite",
        crate::wgpu::shaders::COMPOSITE,
        vec![layout_entries::composite_entries()],
        "fs_main",
    ));
    programs.push(render_program(
        "lerp",
        crate::wgpu::shaders::LERP,
        vec![layout_entries::lerp_entries()],
        "fs_main",
    ));
    programs.push(render_program(
        "transition psc",
        crate::wgpu::shaders::TRANSITION_PSC,
        vec![layout_entries::transition_entries()],
        "fs_main",
    ));
    let trans_groups = vec![layout_entries::transition_entries()];
    programs.push(PipelineProgram {
        name: "transition mask normal pass 0",
        wgsl: crate::wgpu::shaders::TRANSITION_MASK_NORMAL,
        groups: trans_groups.clone(),
        stages: vec![
            StageProgram {
                stage: naga::ShaderStage::Vertex,
                entry_point: "vs_main",
                constants: PipelineConstants::new(),
            },
            StageProgram {
                stage: naga::ShaderStage::Fragment,
                entry_point: "fs_main",
                constants: PipelineConstants::new(),
            },
        ],
    });
    programs.push(PipelineProgram {
        name: "transition mask normal pass 1",
        wgsl: crate::wgpu::shaders::TRANSITION_MASK_NORMAL,
        groups: trans_groups,
        stages: vec![
            StageProgram {
                stage: naga::ShaderStage::Vertex,
                entry_point: "vs_main",
                constants: PipelineConstants::new(),
            },
            StageProgram {
                stage: naga::ShaderStage::Fragment,
                entry_point: "fs_add",
                constants: PipelineConstants::new(),
            },
        ],
    });
    programs.push(render_program(
        "transition anchored",
        crate::wgpu::shaders::TRANSITION,
        vec![layout_entries::anchor_transition_entries()],
        "fs_main",
    ));
    programs.push(render_program(
        "transform",
        crate::wgpu::shaders::TRANSFORM,
        vec![layout_entries::transform_entries()],
        "fs_main",
    ));
    programs.push(render_program(
        "resample",
        crate::wgpu::shaders::RESAMPLE,
        vec![layout_entries::resample_entries()],
        "fs_main",
    ));
    programs.push(render_program(
        "scale psb",
        crate::wgpu::shaders::SCALE_PSB,
        vec![layout_entries::scale_entries()],
        "fs_main",
    ));
    programs.push(render_program(
        "scale psa",
        crate::wgpu::shaders::SCALE_PSA,
        vec![layout_entries::scale_entries()],
        "fs_main",
    ));
    programs.push(render_program(
        "present",
        PRESENT_WGSL,
        vec![layout_entries::quad_entries()],
        "fs_main",
    ));
    programs.push(PipelineProgram {
        name: "exact sample",
        wgsl: crate::wgpu::shaders::exact_sample_wgsl(),
        groups: vec![layout_entries::exact_composite_entries()],
        stages: vec![StageProgram {
            stage: naga::ShaderStage::Compute,
            entry_point: "sample_rows",
            constants: PipelineConstants::new(),
        }],
    });
    for mode in 0..19u32 {
        programs.push(PipelineProgram {
            name: Box::leak(format!("exact prep m{mode}").into_boxed_str()),
            wgsl: crate::wgpu::shaders::exact_prep_wgsl(mode),
            groups: vec![layout_entries::exact_composite_entries()],
            stages: vec![StageProgram {
                stage: naga::ShaderStage::Compute,
                entry_point: "prep_row_states",
                constants: PipelineConstants::new(),
            }],
        });
        programs.push(PipelineProgram {
            name: Box::leak(format!("exact main m{mode}").into_boxed_str()),
            wgsl: crate::wgpu::shaders::exact_main_wgsl(mode),
            groups: vec![layout_entries::exact_composite_entries()],
            stages: vec![StageProgram {
                stage: naga::ShaderStage::Compute,
                entry_point: "exact_row_main",
                constants: PipelineConstants::new(),
            }],
        });
    }
    programs.push(PipelineProgram {
        name: "text glyph",
        wgsl: TEXT_GLYPH_WGSL,
        groups: vec![layout_entries::text_glyph_entries()],
        stages: vec![StageProgram {
            stage: naga::ShaderStage::Compute,
            entry_point: "main",
            constants: PipelineConstants::new(),
        }],
    });
    programs
}

pub const DEKO3D_LAST_TEXTURE_UNIT: u8 = 31;

pub fn collect_program_stages(programs: &[PipelineProgram]) -> Result<Vec<yu_shader::pipeline::StageOutput>, String> {
    use yu_shader::pipeline::StageSampling;
    use yu_shader::pipeline::build_stage;
    use yu_shader::pipeline::group_slots;
    use yu_shader::pipeline::layout_binding_map;

    let mut by_key = std::collections::BTreeMap::new();
    for program in programs {
        let parsed = naga::front::wgsl::parse_str(program.wgsl)
            .map_err(|e| format!("{}: WGSL parse failed: {e}", program.name))?;
        let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&parsed)
            .map_err(|e| format!("{}: WGSL validation failed: {e:?}", program.name))?;
        let slots: Vec<Box<[u8]>> = program.groups.iter().map(|g| group_slots(Some(g))).collect();
        let binding_map = layout_binding_map(program.groups.iter().enumerate().map(|(i, g)| (i as u32, g.as_slice())));
        let mut sampling = StageSampling::default();
        for st in &program.stages {
            let out = build_stage(
                &parsed,
                &info,
                st.stage,
                StageBuildOptions {
                    entry_point: st.entry_point,
                    constants: &st.constants,
                    slots: &slots,
                    base_binding_map: &binding_map,
                    zero_initialize_workgroup_memory: true,
                    last_unit: DEKO3D_LAST_TEXTURE_UNIT,
                    sampling: &mut sampling,
                },
            )
            .map_err(|e| format!("{} / {}: {e}", program.name, st.entry_point))?;
            by_key.entry(out.key.clone()).or_insert(out);
        }
    }
    Ok(by_key.into_values().collect())
}
