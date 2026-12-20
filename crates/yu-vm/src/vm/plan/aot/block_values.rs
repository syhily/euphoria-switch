#[cfg(yu_aot)]
use crate::vm::ExecState;
#[cfg(yu_aot)]
use crate::vm::Vm;
use crate::vm::plan::aot::Reg;
use crate::vm::plan::aot::Sink;
#[cfg(yu_aot)]
use crate::vm::plan::aot::runtime::at;
#[cfg(yu_aot)]
use crate::vm::plan::aot::runtime::scan_false_iterations;

impl BlockValues {
    pub(super) fn operand(reg: &Reg, ids: &[usize]) -> Reg {
        match reg {
            Reg::Index(v, a) => Reg::Index(*v, ids[*a]),
            Reg::Cell(v, a, b) => Reg::Cell(*v, ids[*a], ids[*b]),
            Reg::Binary(op, a, b) => Reg::Binary(*op, ids[*a], ids[*b]),
            Reg::Negate(a) => Reg::Negate(ids[*a]),
            Reg::StrArgEq(which, i, span, ne) => Reg::StrArgEq(*which, ids[*i], *span, *ne),
            Reg::StrArrEq(arr, i, var, ne) => Reg::StrArrEq(*arr, ids[*i], *var, *ne),
            Reg::StrArrLit(arr, i, span, ne) => Reg::StrArrLit(*arr, ids[*i], *span, *ne),
            Reg::StrArr2Lit(arr, a, b, span, ne) => Reg::StrArr2Lit(*arr, ids[*a], ids[*b], *span, *ne),
            Reg::StrArr2Var(arr, a, b, var, ne) => Reg::StrArr2Var(*arr, ids[*a], ids[*b], *var, *ne),
            Reg::StrArrArr(l, a, r, b, ne) => Reg::StrArrArr(*l, ids[*a], *r, ids[*b], *ne),
            Reg::StrSysVar(which, i, var, ne) => Reg::StrSysVar(*which, ids[*i], *var, *ne),
            Reg::Input(i) => Reg::Input(ids[*i]),
            Reg::NdIndex(v, idx) => Reg::NdIndex(*v, idx.iter().map(|&i| ids[i]).collect()),
            Reg::SysArr(v, idx) => Reg::SysArr(*v, idx.iter().map(|&i| ids[i]).collect()),
            _ => reg.clone(),
        }
    }

    pub fn commit(&mut self, sink: &Sink, ids: &[usize], result: usize) {
        self.live
            .retain(|key, _| !matches!(key, Reg::SysInt(_) | Reg::SysArr(..) | Reg::ConstPool(_)));
        match *sink {
            Sink::Declare(v) | Sink::Assign(v, _) | Sink::Array(v, ..) | Sink::Shift(v, false, _) => {
                self.live.retain(|key, _| {
                    !matches!(
                        key,
                        Reg::Load(id) | Reg::Index(id, _) | Reg::Cell(id, ..) | Reg::SysInt(id)
                            if *id == v
                    ) && !matches!(key, Reg::StrArrEq(arr, ..) | Reg::StrArrLit(arr, ..) | Reg::StrArr2Lit(arr, ..) | Reg::StrArr2Var(arr, ..) if *arr == v)
                });
                let stored = match sink {
                    Sink::Declare(_) | Sink::Assign(_, 0) => Reg::Load(v),
                    Sink::Array(_, 0, indices) => match indices.as_slice() {
                        [a] => Reg::Index(v, ids[*a]),
                        [a, b] => Reg::Cell(v, ids[*a], ids[*b]),
                        _ => return,
                    },
                    _ => return,
                };
                self.live.insert(stored, ids[result]);
            }
            Sink::Shift(v, true, _) => {
                self.live
                    .retain(|key, _| !matches!(key, Reg::StrArrEq(arr, _, var, _) if *arr == v || *var == v));
                self.live
                    .retain(|key, _| !matches!(key, Reg::StrArrLit(arr, ..) if *arr == v));
            }
            _ => self.live.clear(),
        }
    }
}

#[derive(Default)]
pub struct BlockValues {
    pub live: std::collections::BTreeMap<Reg, usize>,
    pub(super) next: usize,
}

#[cfg(yu_aot)]
pub(super) fn scan_counted_prefix(
    vm: &mut Vm,
    st: &mut ExecState,
    array: u16,
    op: u8,
    constant: Option<i64>,
    hits: [u8; 3],
    (id, opcode): (u16, u8),
) {
    if vm.store.scalar_int(at(id)).is_none() {
        return;
    }
    let skipped = scan_prefix(vm, st, array, op, constant, hits);
    if skipped > 0 {
        assert!(vm.store.write_skipped_counter(at(id), skipped));
        vm.command_hits.add(opcode, skipped as u64);
        *vm.fused_commands.as_mut().expect("uncapped execution") += skipped;
    }
}

#[cfg(yu_aot)]
#[inline(always)]
pub(super) fn scan_prefix(
    vm: &mut Vm,
    st: &mut ExecState,
    array: u16,
    op: u8,
    constant: Option<i64>,
    hits: [u8; 3],
) -> usize {
    let Some(slot) = vm.store.slot(at(array)) else {
        return 0;
    };
    let ([len], yu_model::value::SlotData::Int(values)) = (slot.dims.as_slice(), &slot.storage) else {
        return 0;
    };
    let Some(values) = values.get(..*len) else {
        return 0;
    };
    let skipped = scan_false_iterations(st, values, op, constant);
    if skipped != 0 {
        for opcode in hits {
            vm.command_hits.add(opcode, skipped as u64);
        }
        *vm.fused_commands.as_mut().expect("uncapped execution") += skipped * 3;
    }
    skipped
}
