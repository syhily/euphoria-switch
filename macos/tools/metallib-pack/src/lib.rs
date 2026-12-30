use std::collections::HashSet;
use std::collections::VecDeque;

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
use naga::valid::FunctionInfo;
use naga::valid::ModuleInfo;
use wgpu_types::BindGroupLayoutEntry;
use wgpu_types::BindingType;
use wgpu_types::ShaderStages;

pub fn entry_point_resources(
    groups: &[Vec<BindGroupLayoutEntry>],
    stage: naga::ShaderStage,
) -> naga::back::msl::EntryPointResources {
    let wstage = match stage {
        naga::ShaderStage::Vertex => ShaderStages::VERTEX,
        naga::ShaderStage::Fragment => ShaderStages::FRAGMENT,
        naga::ShaderStage::Compute => ShaderStages::COMPUTE,
        _ => panic!("unsupported stage"),
    };
    let mut buffers: u8 = 0;
    let mut textures: u8 = 0;
    let mut samplers: u8 = 0;
    let mut need_sizes = false;
    let mut resources = naga::back::msl::BindingMap::default();
    for (group, entries) in groups.iter().enumerate() {
        for entry in entries {
            if !entry.visibility.contains(wstage) {
                continue;
            }
            let mut target = naga::back::msl::BindTarget::default();
            match entry.ty {
                BindingType::Buffer { .. } => {
                    target.buffer = Some(buffers);
                    buffers += 1;
                    if let BindingType::Buffer {
                        ty: wgpu_types::BufferBindingType::Storage { read_only },
                        ..
                    } = entry.ty
                    {
                        target.mutable = !read_only;
                        need_sizes = true;
                    }
                }
                BindingType::Sampler(_) => {
                    target.sampler = Some(naga::back::msl::BindSamplerTarget::Resource(samplers));
                    samplers += 1;
                }
                BindingType::Texture { .. } => {
                    target.texture = Some(textures);
                    textures += 1;
                }
                BindingType::StorageTexture { access, .. } => {
                    target.texture = Some(textures);
                    textures += 1;
                    target.mutable = match access {
                        wgpu_types::StorageTextureAccess::ReadOnly => false,
                        _ => true,
                    };
                }
                _ => panic!("unsupported binding type"),
            }
            resources.insert(
                naga::ResourceBinding {
                    group: group as u32,
                    binding: entry.binding,
                },
                target,
            );
        }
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

pub fn hide_unused_constants(module: &mut Module, info: &ModuleInfo, ep_index: usize) {
    let used = collect_constants_used_by_entry(module, info, ep_index);
    for (handle, constant) in module.constants.iter_mut() {
        if constant.name.is_some() && !used.contains(&handle) {
            constant.name = None;
        }
    }
}

pub fn entry_point_index(module: &Module, stage: naga::ShaderStage, name: &str) -> usize {
    module
        .entry_points
        .iter()
        .position(|ep| ep.stage == stage && ep.name == name)
        .expect("entry point present in module")
}
