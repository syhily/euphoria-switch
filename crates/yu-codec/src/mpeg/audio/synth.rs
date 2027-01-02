use crate::mpeg::audio::tables::SEC;
use crate::mpeg::audio::tables::WIN;

const SCALE: f32 = 1.0 / 32768.0;

fn dct(granule: &mut [f32], n: usize) {
    for k in 0..n {
        let mut t = [[0.0f32; 8]; 4];
        for i in 0..8 {
            let x0 = granule[k + i * 18];
            let x1 = granule[k + (15 - i) * 18];
            let x2 = granule[k + (16 + i) * 18];
            let x3 = granule[k + (31 - i) * 18];
            let t0 = x0 + x3;
            let t1 = x1 + x2;
            let t2 = (x1 - x2) * SEC[3 * i];
            let t3 = (x0 - x3) * SEC[3 * i + 1];
            t[0][i] = t0 + t1;
            t[1][i] = (t0 - t1) * SEC[3 * i + 2];
            t[2][i] = t3 + t2;
            t[3][i] = (t3 - t2) * SEC[3 * i + 2];
        }
        for x in t.iter_mut() {
            let (mut x0, mut x1, mut x2, mut x3) = (x[0], x[1], x[2], x[3]);
            let (mut x4, mut x5, mut x6, mut x7) = (x[4], x[5], x[6], x[7]);
            let mut xt = x0 - x7;
            x0 += x7;
            x7 = x1 - x6;
            x1 += x6;
            x6 = x2 - x5;
            x2 += x5;
            x5 = x3 - x4;
            x3 += x4;
            x4 = x0 - x3;
            x0 += x3;
            x3 = x1 - x2;
            x1 += x2;
            x[0] = x0 + x1;
            x[4] = (x0 - x1) * 0.707_106_77;
            x5 += x6;
            x6 = (x6 + x7) * 0.707_106_77;
            x7 += xt;
            x3 = (x3 + x4) * 0.707_106_77;
            x5 -= x7 * 0.198_912_367;
            x7 += x5 * 0.382_683_432;
            x5 -= x7 * 0.198_912_367;
            x0 = xt - x6;
            xt += x6;
            x[1] = (xt + x7) * 0.509_795_61;
            x[2] = (x4 + x3) * 0.541_196_11;
            x[3] = (x0 - x5) * 0.601_344_88;
            x[5] = (x0 + x5) * 0.899_976_19;
            x[6] = (x4 - x3) * 1.306_563_02;
            x[7] = (xt - x7) * 2.562_915_56;
        }
        let mut y = k;
        for i in 0..7 {
            let s = t[3][i] + t[3][i + 1];
            granule[y] = t[0][i];
            granule[y + 18] = t[2][i] + s;
            granule[y + 2 * 18] = t[1][i] + t[1][i + 1];
            granule[y + 3 * 18] = t[2][i + 1] + s;
            y += 4 * 18;
        }
        granule[y] = t[0][7];
        granule[y + 18] = t[2][7] + t[3][7];
        granule[y + 2 * 18] = t[1][7];
        granule[y + 3 * 18] = t[3][7];
    }
}

fn synthesize_pair(pcm: &mut [f32], at: usize, channels: usize, history: &[f32], window_base: usize) {
    let z = |k: usize| history[window_base + k];
    let mut a = (z(14 * 64) - z(0)) * 29.0;
    a += (z(64) + z(13 * 64)) * 213.0;
    a += (z(12 * 64) - z(2 * 64)) * 459.0;
    a += (z(3 * 64) + z(11 * 64)) * 2037.0;
    a += (z(10 * 64) - z(4 * 64)) * 5153.0;
    a += (z(5 * 64) + z(9 * 64)) * 6574.0;
    a += (z(8 * 64) - z(6 * 64)) * 37489.0;
    a += z(7 * 64) * 75038.0;
    pcm[at] = a * SCALE;

    let z = |k: usize| history[window_base + 2 + k];
    a = z(14 * 64) * 104.0;
    a += z(12 * 64) * 1567.0;
    a += z(10 * 64) * 9727.0;
    a += z(8 * 64) * 64019.0;
    a += z(6 * 64) * -9975.0;
    a += z(4 * 64) * -45.0;
    a += z(2 * 64) * 146.0;
    a += z(0) * -5.0;
    pcm[at + 16 * channels] = a * SCALE;
}

fn synthesize_band(
    granule: &[f32],
    left: usize,
    pcm: &mut [f32],
    dest: usize,
    channels: usize,
    history: &mut [f32],
    history_base: usize,
) {
    let right = left + 576 * (channels - 1);
    let dest_left = dest;
    let dest_right = dest + channels - 1;
    let window_base = history_base + 15 * 64;

    history[window_base + 4 * 15] = granule[left + 18 * 16];
    history[window_base + 4 * 15 + 1] = granule[right + 18 * 16];
    history[window_base + 4 * 15 + 2] = granule[left];
    history[window_base + 4 * 15 + 3] = granule[right];

    history[window_base + 4 * 31] = granule[left + 1 + 18 * 16];
    history[window_base + 4 * 31 + 1] = granule[right + 1 + 18 * 16];
    history[window_base + 4 * 31 + 2] = granule[left + 1];
    history[window_base + 4 * 31 + 3] = granule[right + 1];

    synthesize_pair(pcm, dest_right, channels, history, history_base + 4 * 15 + 1);
    synthesize_pair(
        pcm,
        dest_right + 32 * channels,
        channels,
        history,
        history_base + 4 * 15 + 64 + 1,
    );
    synthesize_pair(pcm, dest_left, channels, history, history_base + 4 * 15);
    synthesize_pair(
        pcm,
        dest_left + 32 * channels,
        channels,
        history,
        history_base + 4 * 15 + 64,
    );

    for i in (0..15).rev() {
        let zi = window_base + 4 * i;
        history[zi] = granule[left + 18 * (31 - i)];
        history[zi + 1] = granule[right + 18 * (31 - i)];
        history[zi + 2] = granule[left + 1 + 18 * (31 - i)];
        history[zi + 3] = granule[right + 1 + 18 * (31 - i)];
        history[zi + 64] = granule[left + 1 + 18 * (1 + i)];
        history[zi + 64 + 1] = granule[right + 1 + 18 * (1 + i)];
        history[zi - 64 + 2] = granule[left + 18 * (1 + i)];
        history[zi - 64 + 3] = granule[right + 18 * (1 + i)];

        let mut a = [0.0f32; 4];
        let mut b = [0.0f32; 4];
        let w = (14 - i) * 16;
        for k in 0..8 {
            let w0 = WIN[w + 2 * k];
            let w1 = WIN[w + 2 * k + 1];
            let vz = zi - 64 * k;
            let vy = zi - 64 * (15 - k);
            for j in 0..4 {
                let z = history[vz + j];
                let y = history[vy + j];
                let bk = z * w1 + y * w0;
                if k == 0 {
                    b[j] = bk;
                    a[j] = z * w0 - y * w1;
                } else if k % 2 == 1 {
                    b[j] += bk;
                    a[j] += y * w1 - z * w0;
                } else {
                    b[j] += bk;
                    a[j] += z * w0 - y * w1;
                }
            }
        }

        pcm[dest_right + (15 - i) * channels] = a[1] * SCALE;
        pcm[dest_right + (17 + i) * channels] = b[1] * SCALE;
        pcm[dest_left + (15 - i) * channels] = a[0] * SCALE;
        pcm[dest_left + (17 + i) * channels] = b[0] * SCALE;
        pcm[dest_right + (47 - i) * channels] = a[3] * SCALE;
        pcm[dest_right + (49 + i) * channels] = b[3] * SCALE;
        pcm[dest_left + (47 - i) * channels] = a[2] * SCALE;
        pcm[dest_left + (49 + i) * channels] = b[2] * SCALE;
    }
}

pub(crate) fn synthesize_granule(
    filterbank: &mut [f32; 960],
    granule: &mut [f32],
    band_count: usize,
    channels: usize,
    pcm: &mut [f32],
    dest_offset: usize,
    history: &mut [f32],
) {
    for i in 0..channels {
        dct(&mut granule[576 * i..576 * i + 576], band_count);
    }
    history[..960].copy_from_slice(filterbank);
    for i in (0..band_count).step_by(2) {
        synthesize_band(
            granule,
            i,
            pcm,
            dest_offset + 32 * channels * i,
            channels,
            history,
            i * 64,
        );
    }
    let tail = &history[band_count * 64..band_count * 64 + 960];
    if channels == 1 {
        for i in (0..960).step_by(2) {
            filterbank[i] = tail[i];
        }
    } else {
        filterbank.copy_from_slice(tail);
    }
}
