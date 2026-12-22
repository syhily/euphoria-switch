mod masked;
mod mmx;
mod stream;
mod unmasked;

pub use masked::MaskedRowParams;
pub use masked::blend_masked_engine_row;
pub use masked::mask_transition_lut;
pub use stream::MaskedRowStream;
pub use stream::UnmaskedRowStream;
pub use unmasked::UnmaskedRowParams;
pub use unmasked::blend_unmasked_engine_row;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct MmxRowState {
    pub mm1: u64,
    pub mm3: u64,
}

fn sar8(v: i32) -> i32 {
    v >> 8
}

#[inline]
fn lerp_byte(d: u8, s: u8, eff: i32) -> u8 {
    (i32::from(d) + sar8((i32::from(s) - i32::from(d)) * eff)).to_le_bytes()[0]
}

const BLEND_MODE_TABLES: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../reverse/evidence/cpu_blend_mode_tables.bin"
));

#[inline]
pub fn engine_table_t(mode: u8, d: u8, s: u8) -> u8 {
    match mode {
        0 => s,
        1 => (u32::from(d) + u32::from(s)).min(255) as u8,
        2 => s.saturating_sub(d),
        3..=18 => {
            let table_index = usize::from(mode - 3) * 65536 + (usize::from(s) << 8) + usize::from(d);
            BLEND_MODE_TABLES[table_index]
        }
        _ => s,
    }
}

fn table_t(mode: u8, d: i32, s: i32) -> i32 {
    i32::from(engine_table_t(mode, d as u8, s as u8))
}

#[inline]
fn blend_scalar_t_byte(d: u8, s: u8, eff: i32, mode: u8) -> u8 {
    let t = table_t(mode, i32::from(d), i32::from(s));
    (i32::from(d) + sar8((t - i32::from(d)) * eff)).to_le_bytes()[0]
}

fn swap_rb_in_place(buf: &mut [u8]) {
    let (pairs, tail) = buf.as_chunks_mut::<8>();
    for chunk in pairs {
        let v = u64::from_le_bytes(*chunk);
        let swapped =
            ((v & 0x0000_00ff_0000_00ff) << 16) | ((v & 0x00ff_0000_00ff_0000) >> 16) | (v & 0xff00_ff00_ff00_ff00);
        *chunk = swapped.to_le_bytes();
    }
    for px in tail.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
}

fn rgba_to_bgra_buf(src: &[u8], out: &mut Vec<u8>) {
    out.resize(src.len(), 0);
    out.copy_from_slice(src);
    swap_rb_in_place(out);
}

#[doc(hidden)]
pub fn bgra_swap_rb_in_place(buf: &mut [u8]) {
    swap_rb_in_place(buf);
}
