use std::collections::HashSet;
use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use naga::AtomicFunction;
use naga::Block;
use naga::Constant;
use naga::Expression;
use naga::Function;
use naga::GatherMode;
use naga::Handle;
use naga::HitObjectFunction;
use naga::ImageQuery;
use naga::Module;
use naga::RayPipelineFunction;
use naga::RayQueryFunction;
use naga::SampleLevel;
use naga::Statement;
use naga::back::msl::PipelineOptions;
use naga::valid::FunctionInfo;
use naga::valid::ModuleInfo;
use wgpu_types::ShaderStages as S;

fn fnv1a_hex(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

type BgEntries = Vec<(u32, wgpu_types::ShaderStages, wgpu_types::BindingType)>;

fn tex(b: u32, stages: wgpu_types::ShaderStages) -> (u32, wgpu_types::ShaderStages, wgpu_types::BindingType) {
    (
        b,
        stages,
        wgpu_types::BindingType::Texture {
            sample_type: wgpu_types::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu_types::TextureViewDimension::D2,
            multisampled: false,
        },
    )
}
fn samp(b: u32, stages: wgpu_types::ShaderStages) -> (u32, wgpu_types::ShaderStages, wgpu_types::BindingType) {
    (
        b,
        stages,
        wgpu_types::BindingType::Sampler(wgpu_types::SamplerBindingType::Filtering),
    )
}
fn uni(b: u32, stages: wgpu_types::ShaderStages) -> (u32, wgpu_types::ShaderStages, wgpu_types::BindingType) {
    (
        b,
        stages,
        wgpu_types::BindingType::Buffer {
            ty: wgpu_types::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
    )
}

fn bg_for(label: &str) -> BgEntries {
    let f = S::FRAGMENT;
    let c = S::COMPUTE;
    match label {
        "paint" => vec![uni(0, f)],
        "quad" => vec![
            (
                0,
                f,
                wgpu_types::BindingType::Texture {
                    sample_type: wgpu_types::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu_types::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
            samp(1, f),
        ],
        "lerp" => vec![tex(0, f), tex(1, f), uni(2, f)],
        "merge" => vec![tex(0, f), tex(1, f), uni(2, f)],
        "composite" => vec![tex(0, f), tex(1, f), uni(2, f)],
        "transform" => vec![tex(0, f), uni(1, f)],
        "resample" => {
            vec![
                tex(0, f),
                uni(1, f),
                (
                    2,
                    f,
                    wgpu_types::BindingType::Buffer {
                        ty: wgpu_types::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ]
        }
        "transition" => vec![tex(0, f), tex(1, f), tex(2, f), tex(3, f), uni(4, f)],
        "scale_psb" | "scale_psa" => vec![
            (
                0,
                f,
                wgpu_types::BindingType::Texture {
                    sample_type: wgpu_types::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu_types::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
            samp(1, f),
            uni(2, f),
        ],
        "exact_compose" => {
            let tu = |b| {
                (
                    b,
                    c,
                    wgpu_types::BindingType::Texture {
                        sample_type: wgpu_types::TextureSampleType::Uint,
                        view_dimension: wgpu_types::TextureViewDimension::D2,
                        multisampled: false,
                    },
                )
            };
            vec![
                (
                    0,
                    c,
                    wgpu_types::BindingType::StorageTexture {
                        access: wgpu_types::StorageTextureAccess::WriteOnly,
                        format: wgpu_types::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu_types::TextureViewDimension::D2,
                    },
                ),
                tex(1, c),
                tex(2, c),
                uni(3, c),
                tu(4),
                tu(5),
                tu(6),
                tu(7),
                tex(8, c),
                (
                    9,
                    c,
                    wgpu_types::BindingType::Buffer {
                        ty: wgpu_types::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ]
        }
        _ => panic!("unknown bg layout for {label}"),
    }
}

fn entry_point_resources(label: &str, stage: naga::ShaderStage) -> naga::back::msl::EntryPointResources {
    let wstage = match stage {
        naga::ShaderStage::Vertex => S::VERTEX,
        naga::ShaderStage::Fragment => S::FRAGMENT,
        naga::ShaderStage::Compute => S::COMPUTE,
        _ => panic!("unsupported stage"),
    };
    let entries = bg_for(label);
    let mut buffers: u8 = 0;
    let mut textures: u8 = 0;
    let mut samplers: u8 = 0;
    let mut need_sizes = false;
    let mut resources = naga::back::msl::BindingMap::default();
    for (binding, vis, ty) in entries {
        if !vis.contains(wstage) {
            continue;
        }
        let mut target = naga::back::msl::BindTarget::default();
        match ty {
            wgpu_types::BindingType::Buffer { ty, .. } => {
                target.buffer = Some(buffers);
                buffers += 1;
                if let wgpu_types::BufferBindingType::Storage { read_only } = ty {
                    target.mutable = !read_only;
                    need_sizes = true;
                }
            }
            wgpu_types::BindingType::Sampler(_) => {
                target.sampler = Some(naga::back::msl::BindSamplerTarget::Resource(samplers));
                samplers += 1;
            }
            wgpu_types::BindingType::Texture { .. } => {
                target.texture = Some(textures);
                textures += 1;
            }
            wgpu_types::BindingType::StorageTexture { access, .. } => {
                target.texture = Some(textures);
                textures += 1;
                target.mutable = match access {
                    wgpu_types::StorageTextureAccess::ReadOnly => false,
                    _ => true,
                };
            }
            _ => panic!("unsupported binding type"),
        }
        resources.insert(naga::ResourceBinding { group: 0, binding }, target);
    }
    let sizes_buffer = if need_sizes || stage == naga::ShaderStage::Vertex {
        Some(buffers)
    } else {
        None
    };
    naga::back::msl::EntryPointResources {
        sizes_buffer,
        resources,
        immediates_buffer: None,
    }
}

struct ShaderSource {
    label: &'static str,
    wgsl: String,
    vertex_buffers: bool,
}

fn push_opt(out: &mut Vec<Handle<Expression>>, handle: Option<Handle<Expression>>) {
    if let Some(handle) = handle {
        out.push(handle);
    }
}

fn push_sample_level(out: &mut Vec<Handle<Expression>>, level: &SampleLevel) {
    match level {
        SampleLevel::Auto | SampleLevel::Zero => {}
        SampleLevel::Exact(h) | SampleLevel::Bias(h) => out.push(*h),
        SampleLevel::Gradient { x, y } => {
            out.push(*x);
            out.push(*y);
        }
    }
}

fn push_atomic_function(out: &mut Vec<Handle<Expression>>, fun: &AtomicFunction) {
    if let AtomicFunction::Exchange { compare } = fun {
        push_opt(out, *compare);
    }
}

fn push_gather_mode(out: &mut Vec<Handle<Expression>>, mode: &GatherMode) {
    match mode {
        GatherMode::BroadcastFirst | GatherMode::QuadSwap(_) => {}
        GatherMode::Broadcast(h)
        | GatherMode::Shuffle(h)
        | GatherMode::ShuffleDown(h)
        | GatherMode::ShuffleUp(h)
        | GatherMode::ShuffleXor(h)
        | GatherMode::QuadBroadcast(h) => out.push(*h),
    }
}

fn push_ray_query_function(out: &mut Vec<Handle<Expression>>, fun: &RayQueryFunction) {
    match fun {
        RayQueryFunction::Initialize {
            acceleration_structure,
            descriptor,
        } => {
            out.push(*acceleration_structure);
            out.push(*descriptor);
        }
        RayQueryFunction::Proceed { result } => out.push(*result),
        RayQueryFunction::GenerateIntersection { hit_t } => out.push(*hit_t),
        RayQueryFunction::ConfirmIntersection | RayQueryFunction::Terminate | RayQueryFunction::Begin => {}
    }
}

fn push_hit_object_function(out: &mut Vec<Handle<Expression>>, fun: &HitObjectFunction) {
    match fun {
        HitObjectFunction::TraceRay {
            acceleration_structure,
            descriptor,
            payload,
        } => {
            out.push(*acceleration_structure);
            out.push(*descriptor);
            out.push(*payload);
        }
        HitObjectFunction::RecordMiss { descriptor } => out.push(*descriptor),
        HitObjectFunction::RecordFromQuery { query } => out.push(*query),
        HitObjectFunction::ExecuteShader { payload } => out.push(*payload),
        HitObjectFunction::Reorder { hint: Some(reorder) } => {
            out.push(reorder.hint);
            out.push(reorder.bits);
        }
        HitObjectFunction::RecordEmpty | HitObjectFunction::Reorder { hint: None } => {}
    }
}

fn expr_operands(expr: &Expression) -> Vec<Handle<Expression>> {
    let mut out = Vec::new();
    match expr {
        Expression::Literal(_)
        | Expression::Constant(_)
        | Expression::Override(_)
        | Expression::ZeroValue(_)
        | Expression::FunctionArgument(_)
        | Expression::GlobalVariable(_)
        | Expression::LocalVariable(_)
        | Expression::CallResult(_)
        | Expression::AtomicResult { .. }
        | Expression::WorkGroupUniformLoadResult { .. }
        | Expression::RayQueryProceedResult
        | Expression::SubgroupBallotResult
        | Expression::SubgroupOperationResult { .. } => {}
        Expression::Compose { components, .. } => out.extend_from_slice(components),
        Expression::Access { base, index } => {
            out.push(*base);
            out.push(*index);
        }
        Expression::AccessIndex { base, .. } => out.push(*base),
        Expression::Splat { value, .. } => out.push(*value),
        Expression::Swizzle { vector, .. } => out.push(*vector),
        Expression::Load { pointer } => out.push(*pointer),
        Expression::ImageSample {
            image,
            sampler,
            coordinate,
            array_index,
            offset,
            level,
            depth_ref,
            ..
        } => {
            out.push(*image);
            out.push(*sampler);
            out.push(*coordinate);
            push_opt(&mut out, *array_index);
            push_opt(&mut out, *offset);
            push_sample_level(&mut out, level);
            push_opt(&mut out, *depth_ref);
        }
        Expression::ImageLoad {
            image,
            coordinate,
            array_index,
            sample,
            level,
        } => {
            out.push(*image);
            out.push(*coordinate);
            push_opt(&mut out, *array_index);
            push_opt(&mut out, *sample);
            push_opt(&mut out, *level);
        }
        Expression::ImageQuery { image, query } => {
            out.push(*image);
            if let ImageQuery::Size { level } = query {
                push_opt(&mut out, *level);
            }
        }
        Expression::Unary { expr, .. }
        | Expression::Derivative { expr, .. }
        | Expression::As { expr, .. }
        | Expression::Bitcast { expr, .. } => out.push(*expr),
        Expression::Binary { left, right, .. } => {
            out.push(*left);
            out.push(*right);
        }
        Expression::Select {
            condition,
            accept,
            reject,
        } => {
            out.push(*condition);
            out.push(*accept);
            out.push(*reject);
        }
        Expression::Relational { argument, .. } => out.push(*argument),
        Expression::Math {
            arg, arg1, arg2, arg3, ..
        } => {
            out.push(*arg);
            push_opt(&mut out, *arg1);
            push_opt(&mut out, *arg2);
            push_opt(&mut out, *arg3);
        }
        Expression::ArrayLength(expr) => out.push(*expr),
        Expression::RayQueryVertexPositions { query, .. } | Expression::RayQueryGetIntersection { query, .. } => {
            out.push(*query)
        }
        Expression::HitObjectQuery { hit_object, .. } => out.push(*hit_object),
        Expression::CooperativeLoad { data, .. } => {
            out.push(data.pointer);
            out.push(data.stride);
        }
        Expression::CooperativeMultiplyAdd { a, b, c } => {
            out.push(*a);
            out.push(*b);
            out.push(*c);
        }
    }
    out
}

fn collect_stmt_roots(stmt: &Statement, roots: &mut Vec<Handle<Expression>>, calls: &mut Vec<Handle<Function>>) {
    match stmt {
        Statement::Emit(range) => roots.extend(range.clone()),
        Statement::Block(block) => collect_block_roots(block, roots, calls),
        Statement::If {
            condition,
            accept,
            reject,
        } => {
            roots.push(*condition);
            collect_block_roots(accept, roots, calls);
            collect_block_roots(reject, roots, calls);
        }
        Statement::Switch { selector, cases } => {
            roots.push(*selector);
            for case in cases {
                collect_block_roots(&case.body, roots, calls);
            }
        }
        Statement::Loop {
            body,
            continuing,
            break_if,
        } => {
            push_opt(roots, *break_if);
            collect_block_roots(body, roots, calls);
            collect_block_roots(continuing, roots, calls);
        }
        Statement::Return { value } => push_opt(roots, *value),
        Statement::Store { pointer, value } => {
            roots.push(*pointer);
            roots.push(*value);
        }
        Statement::ImageStore {
            image,
            coordinate,
            array_index,
            value,
        } => {
            roots.push(*image);
            roots.push(*coordinate);
            push_opt(roots, *array_index);
            roots.push(*value);
        }
        Statement::Atomic {
            pointer,
            fun,
            value,
            result,
        } => {
            roots.push(*pointer);
            push_atomic_function(roots, fun);
            roots.push(*value);
            push_opt(roots, *result);
        }
        Statement::ImageAtomic {
            image,
            coordinate,
            array_index,
            fun,
            value,
        } => {
            roots.push(*image);
            roots.push(*coordinate);
            push_opt(roots, *array_index);
            push_atomic_function(roots, fun);
            roots.push(*value);
        }
        Statement::WorkGroupUniformLoad { pointer, result } => {
            roots.push(*pointer);
            roots.push(*result);
        }
        Statement::Call {
            function,
            arguments,
            result,
        } => {
            calls.push(*function);
            roots.extend_from_slice(arguments);
            push_opt(roots, *result);
        }
        Statement::RayQuery { query, fun } => {
            roots.push(*query);
            push_ray_query_function(roots, fun);
        }
        Statement::RayPipelineFunction(fun) => match fun {
            RayPipelineFunction::TraceRay {
                acceleration_structure,
                descriptor,
                payload,
            } => {
                roots.push(*acceleration_structure);
                roots.push(*descriptor);
                roots.push(*payload);
            }
            RayPipelineFunction::ReorderThread { hint, bits } => {
                roots.push(*hint);
                roots.push(*bits);
            }
        },
        Statement::HitObject { hit_object, fun } => {
            roots.push(*hit_object);
            push_hit_object_function(roots, fun);
        }
        Statement::SubgroupBallot { result, predicate } => {
            roots.push(*result);
            push_opt(roots, *predicate);
        }
        Statement::SubgroupGather { mode, argument, result } => {
            push_gather_mode(roots, mode);
            roots.push(*argument);
            roots.push(*result);
        }
        Statement::SubgroupCollectiveOperation { argument, result, .. }
        | Statement::SubgroupBallotFindBit { argument, result, .. } => {
            roots.push(*argument);
            roots.push(*result);
        }
        Statement::CooperativeStore { target, data } => {
            roots.push(*target);
            roots.push(data.pointer);
            roots.push(data.stride);
        }
        Statement::DebugPrintf { arguments, .. } => roots.extend_from_slice(arguments),
        Statement::Break
        | Statement::Continue
        | Statement::Kill
        | Statement::ControlBarrier(_)
        | Statement::MemoryBarrier(_) => {}
    }
}

fn collect_block_roots(block: &Block, roots: &mut Vec<Handle<Expression>>, calls: &mut Vec<Handle<Function>>) {
    for stmt in block.iter() {
        collect_stmt_roots(stmt, roots, calls);
    }
}

fn function_roots(fun: &Function, fun_info: &FunctionInfo) -> (Vec<Handle<Expression>>, Vec<Handle<Function>>) {
    let mut roots = Vec::new();
    let mut calls = Vec::new();
    for (_, local) in fun.local_variables.iter() {
        push_opt(&mut roots, local.init);
    }
    for &expr in fun.named_expressions.keys() {
        roots.push(expr);
    }
    for (handle, expr) in fun.expressions.iter() {
        if expr.bake_ref_count() <= fun_info[handle].ref_count {
            roots.push(handle);
        }
    }
    collect_block_roots(&fun.body, &mut roots, &mut calls);
    (roots, calls)
}

fn collect_constants_used_by_entry(module: &Module, info: &ModuleInfo, ep_index: usize) -> HashSet<Handle<Constant>> {
    let mut used_globals = HashSet::new();
    for (handle, _) in module.global_variables.iter() {
        if !info.get_entry_point(ep_index)[handle].is_empty() {
            used_globals.insert(handle);
        }
    }

    let mut used_consts = HashSet::new();
    let mut pending_fns = VecDeque::new();
    let mut done_fns = HashSet::new();

    let (roots, calls) = function_roots(&module.entry_points[ep_index].function, info.get_entry_point(ep_index));
    pending_fns.extend(calls);
    trace_local(&module.entry_points[ep_index].function, &roots, &mut used_consts);

    while let Some(fh) = pending_fns.pop_front() {
        if !done_fns.insert(fh) {
            continue;
        }
        let fun = &module.functions[fh];
        let fun_info = &info[fh];
        let (roots, calls) = function_roots(fun, fun_info);
        pending_fns.extend(calls);
        trace_local(fun, &roots, &mut used_consts);
        for (gh, _) in module.global_variables.iter() {
            if !fun_info[gh].is_empty() {
                used_globals.insert(gh);
            }
        }
    }

    let mut global_exprs_used = HashSet::new();
    let mut global_stack: Vec<Handle<Expression>> = Vec::new();
    for (handle, var) in module.global_variables.iter() {
        if used_globals.contains(&handle)
            && let Some(init) = var.init
        {
            global_stack.push(init);
        }
    }

    for &c in &used_consts {
        global_stack.push(module.constants[c].init);
    }

    while let Some(handle) = global_stack.pop() {
        if !global_exprs_used.insert(handle) {
            continue;
        }
        if let Expression::Constant(c) = module.global_expressions[handle]
            && used_consts.insert(c)
        {
            global_stack.push(module.constants[c].init);
        }
        global_stack.extend(expr_operands(&module.global_expressions[handle]));
    }

    used_consts
}

fn trace_local(fun: &Function, roots: &[Handle<Expression>], used_consts: &mut HashSet<Handle<Constant>>) {
    let mut used = HashSet::new();
    let mut stack = roots.to_vec();
    while let Some(handle) = stack.pop() {
        if !used.insert(handle) {
            continue;
        }
        if let Expression::Constant(c) = fun.expressions[handle] {
            used_consts.insert(c);
        }
        stack.extend(expr_operands(&fun.expressions[handle]));
    }
}

fn hide_unused_constants(module: &mut Module, info: &ModuleInfo, ep_index: usize) {
    let used = collect_constants_used_by_entry(module, info, ep_index);
    for (handle, constant) in module.constants.iter_mut() {
        if constant.name.is_some() && !used.contains(&handle) {
            constant.name = None;
        }
    }
}

fn entry_point_index(module: &Module, stage: naga::ShaderStage, name: &str) -> usize {
    module
        .entry_points
        .iter()
        .position(|ep| ep.stage == stage && ep.name == name)
        .expect("entry point present in module")
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let shader_dir = PathBuf::from(args.next().expect("usage: metallib-pack <shader-dir> <out-dir>"));
    let out_dir = PathBuf::from(args.next().expect("missing out-dir"));
    fs::create_dir_all(&out_dir).expect("create out-dir");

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
            vertex_buffers: true,
        },
        ShaderSource {
            label: "lerp",
            wgsl: read_wgsl("lerp.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "merge",
            wgsl: read_wgsl("merge.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "composite",
            wgsl: read_wgsl("composite.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "transform",
            wgsl: read_wgsl("transform.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "resample",
            wgsl: read_wgsl("resample.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "transition",
            wgsl: read_wgsl("transition.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "scale_psb",
            wgsl: read_wgsl("scale_psb.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "scale_psa",
            wgsl: read_wgsl("scale_psa.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "exact_compose",
            wgsl: exact_compose,
            vertex_buffers: false,
        },
    ];

    let tmp_dir = out_dir.join(".build");
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).expect("create tmp_dir");

    let mut built_count = 0usize;
    for src in &sources {
        let key = fnv1a_hex(&src.wgsl);
        let entries = compile_module(&key, src, &out_dir.join(&key), &tmp_dir, &out_dir);
        fs::write(out_dir.join(format!("{key}.entries")), entries.join("\n") + "\n").expect("write entries");
        built_count += entries.len();
    }

    let quad_wgsl = read_wgsl("quad.wgsl");
    let quad_key = fnv1a_hex(&quad_wgsl);
    for src_mode in 0u32..13 {
        {
            let constants = [("SRC_MODE", f64::from(src_mode))];
            let name = format!("{quad_key}_src{src_mode}");
            let quad_src = ShaderSource {
                label: "quad",
                wgsl: quad_wgsl.clone(),
                vertex_buffers: true,
            };
            let entries = compile_module_with_constants(&name, &quad_src, Some(&constants), &tmp_dir, &out_dir);
            fs::write(out_dir.join(format!("{name}.entries")), entries.join("\n") + "\n").expect("write quad entries");
            built_count += entries.len();
        }
    }

    fs::remove_dir_all(&tmp_dir).expect("clean tmp_dir");
    println!(
        "metallib-pack: wrote {} precompiled metallib modules into {}",
        built_count,
        out_dir.display()
    );
}

fn compile_module(stem: &str, src: &ShaderSource, _out_lib: &Path, tmp_dir: &Path, out_dir: &Path) -> Vec<String> {
    compile_module_with_constants(stem, src, None, tmp_dir, out_dir)
}

fn compile_module_with_constants(
    stem: &str,
    src: &ShaderSource,
    constants: Option<&[(&str, f64)]>,
    tmp_dir: &Path,
    out_dir: &Path,
) -> Vec<String> {
    let module = naga::front::wgsl::parse_str(&src.wgsl).expect("parse WGSL");
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("validate WGSL");

    let vertex_mappings = if src.vertex_buffers {
        vec![naga::back::msl::VertexBufferMapping {
            id: 30,
            stride: 20,
            step_mode: naga::back::msl::VertexBufferStepMode::ByVertex,
            attributes: vec![
                naga::back::msl::AttributeMapping {
                    shader_location: 0,
                    offset: 0,
                    format: naga_types::VertexFormat::Float32x2,
                },
                naga::back::msl::AttributeMapping {
                    shader_location: 1,
                    offset: 8,
                    format: naga_types::VertexFormat::Float32x2,
                },
                naga::back::msl::AttributeMapping {
                    shader_location: 2,
                    offset: 16,
                    format: naga_types::VertexFormat::Float32,
                },
            ],
        }]
    } else {
        Vec::new()
    };

    let mut names = Vec::new();
    for ep in &module.entry_points {
        let (m, _unused) = if let Some(consts) = constants {
            let map: naga::back::PipelineConstants =
                consts.iter().map(|(name, value)| (name.to_string(), *value)).collect();
            let (cm, ci) = naga::back::pipeline_constants::process_overrides(
                &module,
                &info,
                Some((ep.stage, ep.name.as_str())),
                &map,
            )
            .expect("process overrides");
            (cm.into_owned(), ci.into_owned())
        } else {
            (module.clone(), info.clone())
        };
        let mi_owned =
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&m)
                .expect("validate processed module");
        let mut m = m;
        let ep_index = entry_point_index(&m, ep.stage, &ep.name);
        hide_unused_constants(&mut m, &mi_owned, ep_index);

        let mut per_entry_map = naga::back::msl::EntryPointResourceMap::new();
        per_entry_map.insert(ep.name.clone(), entry_point_resources(src.label, ep.stage));
        let options = naga::back::msl::Options {
            lang_version: (2, 4),
            fake_missing_bindings: false,
            per_entry_point_map: per_entry_map,
            ..Default::default()
        };
        let pipeline_options = PipelineOptions {
            entry_point: Some((ep.stage, ep.name.clone())),
            allow_and_force_point_size: false,
            vertex_pulling_transform: false,
            vertex_buffer_mappings: if ep.stage == naga::ShaderStage::Vertex {
                vertex_mappings.clone()
            } else {
                Vec::new()
            },
            binding_array_length_map: Default::default(),
        };
        let (source, tinfo) = naga::back::msl::write_string(&m, &mi_owned, &options, &pipeline_options)
            .unwrap_or_else(|e| panic!("MSL write {}:{}: {e:?}", src.label, ep.name));
        let ep_msl_name = tinfo.entry_point_names[0]
            .as_ref()
            .expect("translated entry name")
            .clone();

        let metal_path = tmp_dir.join(format!("{stem}.{ep_msl_name}.metal"));
        let air_path = tmp_dir.join(format!("{stem}.{ep_msl_name}.air"));
        let lib_path = out_dir.join(format!("{stem}.{ep_msl_name}.metallib"));
        fs::write(&metal_path, &source).expect("write metal source");

        let st1 = Command::new("xcrun")
            .args(["-sdk", "macosx", "metal", "-c"])
            .arg(&metal_path)
            .arg("-o")
            .arg(&air_path)
            .status()
            .expect("run metal");
        assert!(st1.success(), "metal -c failed for {}", metal_path.display());
        let st2 = Command::new("xcrun")
            .args(["-sdk", "macosx", "metallib"])
            .arg(&air_path)
            .arg("-o")
            .arg(&lib_path)
            .status()
            .expect("run metallib");
        assert!(st2.success(), "metallib failed for {}", lib_path.display());
        let wg = ep.workgroup_size;
        names.push(format!("{} {} {} {}", ep_msl_name, wg[0], wg[1], wg[2]));
    }
    names
}

#[cfg(test)]
mod tests {
    use naga::back::msl;

    use super::entry_point_index;
    use super::hide_unused_constants;

    fn emit_msl(wgsl: &str, stage: naga::ShaderStage, name: &str, overrides: &[(&str, f64)]) -> String {
        let mut module = naga::front::wgsl::parse_str(wgsl).expect("parse WGSL");
        let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .expect("validate WGSL");
        let (processed, processed_info) = if overrides.is_empty() {
            (module.clone(), info)
        } else {
            let map: naga::back::PipelineConstants = overrides
                .iter()
                .map(|(key, value)| ((*key).to_string(), *value))
                .collect();
            let (cm, ci) = naga::back::pipeline_constants::process_overrides(&module, &info, Some((stage, name)), &map)
                .expect("process overrides");
            (cm.into_owned(), ci.into_owned())
        };
        module = processed;
        let ep_index = entry_point_index(&module, stage, name);
        hide_unused_constants(&mut module, &processed_info, ep_index);

        let (source, _) = msl::write_string(
            &module,
            &processed_info,
            &msl::Options::default(),
            &msl::PipelineOptions {
                entry_point: Some((stage, name.to_string())),
                ..Default::default()
            },
        )
        .expect("write MSL");
        source
    }

    #[test]
    fn hides_constants_unused_by_selected_entry_point() {
        let wgsl = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../crates/yu-render/src/wgpu/shaders/transform.wgsl"
        ));
        let vs_source = emit_msl(wgsl, naga::ShaderStage::Vertex, "vs_main", &[]);
        assert!(!vs_source.contains("PERM"), "{vs_source}");

        let fs_source = emit_msl(wgsl, naga::ShaderStage::Fragment, "fs_main", &[]);
        assert!(fs_source.contains("PERM"), "{fs_source}");
    }

    #[test]
    fn folds_quad_src_mode_variants_into_distinct_fragment_sources() {
        let wgsl = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../crates/yu-render/src/wgpu/shaders/quad.wgsl"
        ));
        let s2 = emit_msl(wgsl, naga::ShaderStage::Fragment, "fs_main", &[("SRC_MODE", 3.0)]);
        let s3 = emit_msl(wgsl, naga::ShaderStage::Fragment, "fs_main", &[("SRC_MODE", 4.0)]);
        assert_ne!(s2, s3);
        assert!(!s2.contains("SRC_MODE"), "{s2}");
    }

    #[test]
    fn keeps_constants_used_by_callee_function() {
        let wgsl = r#"
const SHARED: u32 = 7u;
const CALLEE_ONLY: u32 = 3u;
const UNUSED: u32 = 9u;

fn helper(x: u32) -> u32 {
    return x + CALLEE_ONLY;
}

fn unused_fn(x: u32) -> u32 {
    return x + UNUSED;
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    let v = helper(SHARED);
    return vec4<f32>(f32(v));
}
"#;
        let source = emit_msl(wgsl, naga::ShaderStage::Fragment, "fs_main", &[]);
        assert!(source.contains("constant uint SHARED"), "{source}");
        assert!(source.contains("constant uint CALLEE_ONLY"), "{source}");
        assert!(!source.contains("constant uint UNUSED"), "{source}");
    }
}
