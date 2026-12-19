use yu_diag::Boundary;

use crate::code;
use crate::diag;
use crate::value::var_ref::VarRef;

pub(super) fn element_count(dims: &[usize]) -> usize {
    if dims.is_empty() {
        1
    } else {
        const MAX_ELEMS: usize = 1 << 26;
        dims.iter()
            .try_fold(1usize, |a, &d| a.checked_mul(d))
            .filter(|n| *n <= MAX_ELEMS)
            .unwrap_or(MAX_ELEMS)
    }
}

pub fn linear_offset(dims: &[usize], indices: &[i64]) -> Result<usize, yu_diag::Diag> {
    linear_offset_for(None, dims, indices)
}

pub(super) fn array_index_bounds_error(
    var: Option<VarRef>,
    k: usize,
    idx: i64,
    dim: usize,
    dims: &[usize],
    negative: bool,
) -> yu_diag::Diag {
    let who = var.map(|v| format!("{} ", v.display())).unwrap_or_default();
    let detail = if negative && dim == 0 {
        format!(
            "{who} index [{k}] is negative: {idx} (dims {dims:?}); official 0x4284b9's unsigned comparison underflows and lets it pass when a dim is 0,\
             then reads out of bounds; the kernel rejects out-of-bounds access to empty arrays (DIV-RT-002)"
        )
    } else if negative {
        format!(
            "{who} index [{k}] is negative: {idx} (dims {dims:?}); official reports 0x1a202 as an unsigned out-of-bounds\
             (0.495 0x4284b9 cmp/ja; manual says negative value specified), ignoring this access (DIV-RT-002)"
        )
    } else {
        format!(
            "{who} index [{k}]={idx} out of bounds (dimension {k} length {dim}, all dims {dims:?});\
             official reports 0x1a202 and takes the script error path; ignoring this access (DIV-RT-002)"
        )
    };
    diag::recoverable(code::rt::VAR_SHAPE, Boundary::Script, detail)
}

pub fn linear_offset_for(var: Option<VarRef>, dims: &[usize], indices: &[i64]) -> Result<usize, yu_diag::Diag> {
    if indices.len() != dims.len() {
        return Err(diag::fatal(
            code::rt::VAR_SHAPE,
            Boundary::Script,
            format!(
                "array dimension mismatch: target has {} dimensions, got {} indices",
                dims.len(),
                indices.len()
            ),
        ));
    }
    let mut flat: usize = 0;
    for (k, (&dim, &idx)) in dims.iter().zip(indices.iter()).enumerate() {
        if idx < 0 {
            return Err(array_index_bounds_error(var, k, idx, dim, dims, true));
        }
        let idx = idx as usize;
        if idx >= dim {
            return Err(array_index_bounds_error(var, k, idx as i64, dim, dims, false));
        }
        flat = flat * dim + idx;
    }
    Ok(flat)
}

pub fn linear_offset_prefix_for(var: Option<VarRef>, dims: &[usize], indices: &[i64]) -> Result<usize, yu_diag::Diag> {
    if indices.len() > dims.len() {
        return Err(diag::fatal(
            code::rt::VAR_SHAPE,
            Boundary::Script,
            format!(
                "array dimension mismatch: target has {} dimensions, got {} indices",
                dims.len(),
                indices.len()
            ),
        ));
    }
    let mut flat: usize = 0;
    for (k, &idx) in indices.iter().enumerate() {
        let dim = dims[k];
        if idx < 0 {
            return Err(array_index_bounds_error(var, k, idx, dim, dims, true));
        }
        let idx = idx as usize;
        if idx >= dim {
            return Err(array_index_bounds_error(var, k, idx as i64, dim, dims, false));
        }
        flat = flat * dim + idx;
    }
    Ok(flat)
}
