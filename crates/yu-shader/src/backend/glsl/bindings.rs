use naga::Expression;
use naga::Handle;
use naga::back::glsl;
use wgpu_types as wgt;

const SPLIT_GROUP: u32 = 0xffff;

type ReusedUnit = (
    usize,
    Handle<Expression>,
    Handle<naga::GlobalVariable>,
    Handle<naga::GlobalVariable>,
);

pub fn group_slots(group: Option<&[wgt::BindGroupLayoutEntry]>) -> Box<[u8]> {
    let mut ordered: Vec<&wgt::BindGroupLayoutEntry> = group.unwrap_or(&[]).iter().collect();
    ordered.sort_by_key(|e| e.binding);
    let mut counts = [0u8; 5];
    let max_binding = ordered.iter().map(|e| e.binding as usize + 1).max().unwrap_or(0);
    let mut slots = vec![!0u8; max_binding].into_boxed_slice();
    for e in ordered {
        if let Some(kind) = binding_kind(e.ty) {
            slots[e.binding as usize] = counts[kind as usize];
            counts[kind as usize] += e.count.map_or(1, |c| c.get() as u8);
        }
    }
    slots
}

pub fn layout_binding_map<'a>(
    groups: impl IntoIterator<Item = (u32, &'a [wgt::BindGroupLayoutEntry])>,
) -> glsl::BindingMap {
    let mut counts = [0u8; 5];
    let mut map = glsl::BindingMap::default();
    let mut entries: Vec<(u32, u32, wgt::BindingType, u32)> = Vec::new();
    for (g, group) in groups {
        for e in group {
            if binding_kind(e.ty).is_some() {
                let count = e.count.map_or(1, |c| c.get());
                entries.push((g, e.binding, e.ty, count));
            }
        }
    }
    entries.sort_by_key(|(g, b, _, _)| (*g, *b));
    for (g, b, ty, count) in entries {
        if let Some(kind) = binding_kind(ty) {
            map.insert(naga::ResourceBinding { group: g, binding: b }, counts[kind as usize]);
            counts[kind as usize] += count.min(u32::from(u8::MAX)) as u8;
        }
    }
    map
}

fn binding_kind(ty: wgt::BindingType) -> Option<u8> {
    match ty {
        wgt::BindingType::Buffer {
            ty: wgt::BufferBindingType::Uniform,
            ..
        } => Some(0),
        wgt::BindingType::Buffer { .. } => Some(1),
        wgt::BindingType::Texture { .. } => Some(2),
        wgt::BindingType::Sampler(_) => Some(3),
        wgt::BindingType::StorageTexture { .. } => Some(4),
        _ => None,
    }
}

pub(super) fn split_shared_images(
    module: &mut naga::Module,
    binding_map: &mut glsl::BindingMap,
    spare_units: &mut impl Iterator<Item = u8>,
) -> Vec<(naga::ResourceBinding, naga::ResourceBinding)> {
    let mut uses: Vec<ReusedUnit> = Vec::new();
    let functions = module.functions.len();
    for (index, f) in module
        .functions
        .iter()
        .map(|(_, f)| f)
        .chain(module.entry_points.iter().map(|ep| &ep.function))
        .enumerate()
    {
        for (_, expression) in f.expressions.iter() {
            let Expression::ImageSample { image, sampler, .. } = *expression else {
                continue;
            };
            if let (Expression::GlobalVariable(t), Expression::GlobalVariable(s)) =
                (&f.expressions[image], &f.expressions[sampler])
            {
                uses.push((index, image, *t, *s));
            }
        }
    }
    let mut made = Vec::new();
    let mut textures: Vec<Handle<naga::GlobalVariable>> = uses.iter().map(|u| u.2).collect();
    textures.sort();
    textures.dedup();
    for texture in textures {
        let mut samplers: Vec<Handle<naga::GlobalVariable>> = Vec::new();
        for u in uses.iter().filter(|u| u.2 == texture) {
            if !samplers.contains(&u.3) {
                samplers.push(u.3);
            }
        }
        let Some(own) = module.global_variables[texture].binding else {
            continue;
        };
        for &sampler in samplers.iter().skip(1) {
            let mine: Vec<_> = uses.iter().filter(|u| u.2 == texture && u.3 == sampler).collect();

            if mine
                .iter()
                .any(|m| uses.iter().any(|u| u.0 == m.0 && u.1 == m.1 && u.3 != sampler))
            {
                continue;
            }
            let Some(unit) = spare_units.next() else {
                break;
            };
            let binding = naga::ResourceBinding {
                group: SPLIT_GROUP,
                binding: made.len() as u32,
            };
            let mut copy = module.global_variables[texture].clone();
            copy.name = copy.name.map(|n| format!("{n}_split{}", made.len()));
            copy.binding = Some(binding);
            let copy = module.global_variables.append(copy, naga::Span::UNDEFINED);
            binding_map.insert(binding, unit);
            for m in mine {
                let f = if m.0 < functions {
                    module.functions.iter_mut().nth(m.0).map(|(_, f)| f)
                } else {
                    module.entry_points.get_mut(m.0 - functions).map(|ep| &mut ep.function)
                };
                if let Some(f) = f {
                    f.expressions[m.1] = Expression::GlobalVariable(copy);
                }
            }
            made.push((binding, own));
        }
    }
    made
}
