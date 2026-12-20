struct CaseMeta {
    mode: u32,
    job67: u32,
    layer_a: i32,
    dst_byte_offset: u32,
    bc: u32,
    build_game: u32,
    masked: u32,
    job68: u32,
    t: i32,
    ta: i32,
    pad0: u32,
    pad1: u32,
}

@group(0) @binding(0) var<storage, read> src_buf: array<u32>;
@group(0) @binding(1) var<storage, read> mask_buf: array<u32>;
@group(0) @binding(2) var<storage, read_write> dst_buf: array<u32>;
@group(0) @binding(3) var tbl0: texture_2d<u32>;
@group(0) @binding(4) var tbl1: texture_2d<u32>;
@group(0) @binding(5) var tbl2: texture_2d<u32>;
@group(0) @binding(6) var tbl3: texture_2d<u32>;
@group(0) @binding(7) var<storage, read> case_meta: array<CaseMeta>;

var<private> t_dst: array<u32, 1024>;
var<private> t_src: array<u32, 1024>;
var<private> t_mask: array<u32, 1024>;
fn d_get(i: u32) -> u32 { return t_dst[i]; }
fn d_set(i: u32, v: u32) { t_dst[i] = v; }
fn s_get(i: u32) -> u32 { return t_src[i]; }
fn m_get(i: u32) -> u32 { return t_mask[i]; }

fn engine_table_lookup(mode: u32, d: u32, s: u32) -> u32 {
    if (mode == 0u) { return s; }
    if (mode == 1u) { return min(d + s, 255u); }
    if (mode == 2u) { return select(s - d, 0u, s < d); }
    if (mode >= 3u && mode <= 18u) {
        let idx = s * 256u + d;
        let coord = vec2<i32>(i32(idx & 255u), i32(idx >> 8u));
        if (mode <= 6u) { return textureLoad(tbl0, coord, 0)[mode - 3u]; }
        if (mode <= 10u) { return textureLoad(tbl1, coord, 0)[mode - 7u]; }
        if (mode <= 14u) { return textureLoad(tbl2, coord, 0)[mode - 11u]; }
        return textureLoad(tbl3, coord, 0)[mode - 15u];
    }
    return s;
}

@compute @workgroup_size(1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let ci = gid.x;
    if (ci >= arrayLength(&case_meta)) { return; }
    let c = case_meta[ci];
    let base = ci * 1024u;
    var mm3 = U64Pair(0u, 0u);
    var mm1 = U64Pair(0u, 0u);
    for (var r = 0u; r < 2u; r++) {
        let rb = base + r * 512u;
        for (var i = 0u; i < c.bc; i++) {
            let byte_idx = rb + i;
            let w = src_buf[byte_idx >> 2u];
            t_src[i] = (w >> ((byte_idx & 3u) * 8u)) & 0xffu;
            let wd = dst_buf[byte_idx >> 2u];
            t_dst[i] = (wd >> ((byte_idx & 3u) * 8u)) & 0xffu;
            let wm = mask_buf[byte_idx >> 2u];
            t_mask[i] = (wm >> ((byte_idx & 3u) * 8u)) & 0xffu;
        }
        if (c.masked != 0u) {
            mm1 = engine_masked_row(c.mode, c.job68 != 0u, c.layer_a, c.t, c.ta, c.bc, mm1);
        } else {
            mm3 = engine_unmasked_row(c.mode, c.job67 != 0u, c.layer_a, c.dst_byte_offset, c.bc, c.build_game != 0u, mm3);
        }
        for (var i = 0u; i < c.bc; i++) {
            let byte_idx = rb + i;
            let word_idx = byte_idx >> 2u;
            let shift = (byte_idx & 3u) * 8u;
            let prev = dst_buf[word_idx] & ~(0xffu << shift);
            dst_buf[word_idx] = prev | ((t_dst[i] & 0xffu) << shift);
        }
    }
}
