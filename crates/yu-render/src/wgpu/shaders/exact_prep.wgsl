@compute @workgroup_size(1)
fn prep_row_states(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x != 0u) { return; }
    let masked = (u.flags & 2u) != 0u;
    let job_pixel = (u.flags & 1u) != 0u;
    let game = (u.flags & 256u) == 0u;
    let bc = u.clip_w * 4u;
    var mm3 = U64Pair(0u, 0u);
    var mm1 = U64Pair(0u, 0u);
    for (var ry = 0u; ry < u.clip_h; ry++) {
        let idx = ry * 4u;
        row_states[idx] = mm3.lo;
        row_states[idx + 1u] = mm3.hi;
        row_states[idx + 2u] = mm1.lo;
        row_states[idx + 3u] = mm1.hi;
        let py = u.clip_y0 + i32(ry);
        if (py < 0 || py >= i32(u.dst_h)) { continue; }
        row_base = ry * bc;
        let dst_byte_offset = u32(((py * i32(u.dst_w)) + u.clip_x0) * 4);
        if (masked) {
            mm1 = exact_masked_row(job_pixel, u.layer_a, u.t, u.ta, bc, mm1);
        } else {
            mm3 = exact_unmasked_row(job_pixel, u.layer_a, dst_byte_offset, bc, game, mm3);
        }
    }
}
