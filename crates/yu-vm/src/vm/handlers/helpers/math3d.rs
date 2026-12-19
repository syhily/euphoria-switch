pub struct Math3dProjection<'a> {
    pub lno: i64,
    pub lbg: i64,
    pub parent: i64,
    pub wsx: f64,
    pub wsy: f64,
    pub tip: i64,
    pub pos_scale: f64,
    pub f: &'a dyn Fn(i64) -> f64,
}

pub fn math3d_project(input: Math3dProjection<'_>) -> (f64, f64, f64, f64) {
    let Math3dProjection {
        lno,
        lbg,
        parent,
        wsx,
        wsy,
        tip,
        pos_scale,
        f,
    } = input;
    let cam_x = f(3) * pos_scale + f(28);
    let cam_y = f(4) * pos_scale + f(29);
    let cam_z = f(5) + f(30);
    let def_z = f(27);
    let mx = f(20) / 100.0;
    let my = f(21) / 100.0;
    if tip != 0 {
        let x = f(13) * pos_scale - f(18) * f(16) / 100.0;
        let y = f(14) * pos_scale - f(19) * f(17) / 100.0;
        return (x, y, f(16), f(17));
    }

    let z_bg = ((cam_z + def_z - f(8)) / 100.0).exp2();
    let mut z_layer = ((cam_z + def_z - f(15)) / 100.0).exp2();
    let mut x = ((f(6) - f(9)) - cam_x * mx) * z_bg + f(11) * mx + wsx * 0.5;
    let mut y = f(12) * my + wsy * 0.5 + ((f(7) - f(10)) - cam_y * my) * z_bg;
    if lno != lbg {
        let bx = f(9) * z_bg + x;
        let by = y + f(10) * z_bg;
        if parent == 0 {
            x = bx + (f(13) * pos_scale * mx - f(18)) * z_layer;
            y = by + (f(14) * pos_scale * my - f(19)) * z_layer;
        } else {
            z_layer = ((cam_z + def_z - f(24)) / 100.0).exp2();
            x = bx + (((f(13) + f(22)) * pos_scale * mx - f(18)) - f(25)) * z_layer;
            y = by + (((f(14) + f(23)) * pos_scale * my - f(19)) - f(26)) * z_layer;
        }
    }
    x += f(18) * (100.0 - f(16)) * z_layer / 100.0;
    y += f(19) * (100.0 - f(17)) * z_layer / 100.0;
    (x, y, f(16) * z_layer, f(17) * z_layer)
}
