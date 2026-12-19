use crate::value::ElemType;
use crate::value::VarRef;
use crate::value::VarSpace;
use crate::vm::Vm;
impl Vm {
    pub(crate) fn scenario_token_vars(&mut self, pint: i64, pint2: i64, pint3: i64) -> Option<(VarRef, VarRef)> {
        let records = &self.tables().boot.vars.records;
        let find = |id: u16, ty: u8| {
            records
                .iter()
                .find(|r| r.var_id == id && r.value_type == ty)
                .map(|r| (r.var_id, r.dims.clone()))
        };
        let mut pair: Option<((u16, Vec<u32>), (u16, Vec<u32>))> = None;
        for cand in [pint, pint.saturating_sub(4)] {
            let Ok(sid) = u16::try_from(cand) else {
                continue;
            };
            let Some((s, sdims)) = find(sid, 3) else {
                continue;
            };
            if sdims.as_slice() != [1024] {
                continue;
            }
            for iid in [sid.saturating_add(1), sid.saturating_add(4), sid.saturating_add(5)] {
                if let Some((i, idims)) = find(iid, 1) {
                    if idims.as_slice() == [1024] {
                        pair = Some(((s, sdims.clone()), (i, idims)));
                        break;
                    }
                }
            }
            if pair.is_some() {
                break;
            }
        }
        if pair.is_none() {
            if let (Ok(sid), Ok(iid)) = (u16::try_from(pint2), u16::try_from(pint3)) {
                if let (Some((s, sdims)), Some((i, idims))) = (find(sid, 3), find(iid, 1)) {
                    if sdims.len() == 1 && idims.len() == 1 {
                        pair = Some(((s, sdims), (i, idims)));
                    }
                }
            }
        }
        if pair.is_none() {
            for w in records.windows(2) {
                let (a, b) = (&w[0], &w[1]);
                if a.value_type == 3 && a.dims.as_slice() == [1024] && b.value_type == 1 && b.dims.as_slice() == [1024]
                {
                    pair = Some(((a.var_id, a.dims.clone()), (b.var_id, b.dims.clone())));
                    break;
                }
            }
        }
        let ((sid, sdims), (iid, idims)) = pair?;
        for (id, ty, dims) in [(sid, 3u8, sdims), (iid, 1u8, idims)] {
            let et = ElemType::from_code(ty)?;
            let dims: Vec<usize> = dims.iter().map(|&d| d as usize).collect();
            self.store_mut()
                .declare_if_absent(VarRef::new(VarSpace::for_elem(et), id), et, &dims, &et.default_value());
        }
        Some((VarRef::new(VarSpace::Dollar, sid), VarRef::new(VarSpace::At, iid)))
    }
}
