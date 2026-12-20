@compute @workgroup_size(1)
fn exact_row_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let ry = gid.x;
    if (ry >= u.clip_h) { return; }
    let py = u.clip_y0 + i32(ry);
    if (py < 0 || py >= i32(u.dst_h)) { return; }
    let bc = u.clip_w * 4u;
    row_base = ry * bc;
    let masked = (u.flags & 2u) != 0u;
    let job_pixel = (u.flags & 1u) != 0u;
    let game = (u.flags & 256u) == 0u;
    let dst_byte_offset = u32(((py * i32(u.dst_w)) + u.clip_x0) * 4);
    let use_states = (u.flags & 1024u) != 0u;
    if (masked) {
        var mm1 = U64Pair(0u, 0u);
        if (use_states) { mm1 = U64Pair(row_states[ry * 4u + 2u], row_states[ry * 4u + 3u]); }
        exact_masked_row(job_pixel, u.layer_a, u.t, u.ta, bc, mm1);
    } else {
        var mm3 = U64Pair(0u, 0u);
        if (use_states) { mm3 = U64Pair(row_states[ry * 4u], row_states[ry * 4u + 1u]); }
        exact_unmasked_row(job_pixel, u.layer_a, dst_byte_offset, bc, game, mm3);
    }
    let cw = u.clip_w;
    for (var cx = 0u; cx < cw; cx++) {
        let o = cx * 4u;
        let b = d_get(o);
        let g = d_get(o + 1u);
        let r = d_get(o + 2u);
        let a = d_get(o + 3u);
        textureStore(out_tex, vec2<i32>(u.clip_x0 + i32(cx), py), vec4<f32>(f32(r) / 255.0, f32(g) / 255.0, f32(b) / 255.0, f32(a) / 255.0));
    }
}
