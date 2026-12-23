use crate::surface::engine_row::MmxRowState;
use crate::surface::engine_row::masked::MaskedRowParams;
use crate::surface::engine_row::masked::blend_masked_engine_row;
use crate::surface::engine_row::unmasked::UnmaskedRowParams;
use crate::surface::engine_row::unmasked::blend_unmasked_engine_row;

pub struct UnmaskedRowStream {
    params: UnmaskedRowParams,
    state: MmxRowState,
    src_b: Vec<u8>,
}

impl UnmaskedRowStream {
    pub fn new(params: UnmaskedRowParams) -> Self {
        Self {
            params,
            state: MmxRowState::default(),
            src_b: Vec::new(),
        }
    }

    pub fn blend_row(&mut self, dst: &mut [u8], src: &[u8], dst_byte_offset: usize) {
        debug_assert_eq!(dst.len(), src.len());
        if !self.params.job67 && self.params.mode_code == 0 && self.params.layer_a >= 256 {
            dst.copy_from_slice(src);
            return;
        }
        crate::surface::engine_row::rgba_to_bgra_buf(src, &mut self.src_b);
        crate::surface::engine_row::swap_rb_in_place(dst);
        blend_unmasked_engine_row(&self.params, dst, &self.src_b, dst_byte_offset, &mut self.state);
        crate::surface::engine_row::swap_rb_in_place(dst);
    }

    pub fn blend_row_bgra_target(&mut self, dst_bgra: &mut [u8], src_rgba: &[u8], dst_byte_offset: usize) {
        debug_assert_eq!(dst_bgra.len(), src_rgba.len());
        crate::surface::engine_row::rgba_to_bgra_buf(src_rgba, &mut self.src_b);
        blend_unmasked_engine_row(&self.params, dst_bgra, &self.src_b, dst_byte_offset, &mut self.state);
    }
}

pub struct MaskedRowStream {
    params: MaskedRowParams,
    state: MmxRowState,
    src_b: Vec<u8>,
    mask_b: Vec<u8>,
}

impl MaskedRowStream {
    pub fn new(params: MaskedRowParams) -> Self {
        Self {
            params,
            state: MmxRowState::default(),
            src_b: Vec::new(),
            mask_b: Vec::new(),
        }
    }

    pub fn blend_row(&mut self, dst: &mut [u8], src: &[u8], mask: &[u8]) {
        debug_assert_eq!(dst.len(), src.len());
        debug_assert_eq!(dst.len(), mask.len());
        crate::surface::engine_row::rgba_to_bgra_buf(src, &mut self.src_b);
        crate::surface::engine_row::rgba_to_bgra_buf(mask, &mut self.mask_b);
        crate::surface::engine_row::swap_rb_in_place(dst);
        blend_masked_engine_row(&self.params, dst, &self.src_b, &self.mask_b, &mut self.state);
        crate::surface::engine_row::swap_rb_in_place(dst);
    }

    pub fn blend_row_bgra_target(&mut self, dst_bgra: &mut [u8], src_rgba: &[u8], mask_rgba: &[u8]) {
        debug_assert_eq!(dst_bgra.len(), src_rgba.len());
        debug_assert_eq!(dst_bgra.len(), mask_rgba.len());
        crate::surface::engine_row::rgba_to_bgra_buf(src_rgba, &mut self.src_b);
        crate::surface::engine_row::rgba_to_bgra_buf(mask_rgba, &mut self.mask_b);
        blend_masked_engine_row(&self.params, dst_bgra, &self.src_b, &self.mask_b, &mut self.state);
    }
}
