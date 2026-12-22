use std::collections::BTreeMap;

use yu_gfx::BlendMode;
use yu_gfx::surface::kernels::KernelBuild;
use yu_gfx::surface::kernels::RowKernel;
use yu_test_support::repo_str;

type CellsByRow = BTreeMap<(i32, i32, i32), BTreeMap<i32, Vec<Vec<i32>>>>;

fn rgba(px: [u8; 4]) -> [u8; 4] {
    [px[2], px[1], px[0], px[3]]
}

pub(super) fn rgba_mm3(b: [u32; 4]) -> [u32; 4] {
    [b[2], b[1], b[0], b[3]]
}

pub(super) fn parse(text: &str) -> Vec<Vec<i32>> {
    text.lines()
        .skip(1)
        .filter(|line| !line.is_empty())
        .map(|line| line.split('\t').map(|v| v.parse().expect("integer cell")).collect())
        .collect()
}

pub(super) fn mode(code: i32) -> BlendMode {
    BlendMode::from_code(i64::from(code)).unwrap()
}

pub(super) fn check_capture(text: &str, build: KernelBuild) {
    let mut cells: BTreeMap<(i32, i32, i32, i32), Vec<Vec<i32>>> = BTreeMap::new();
    for row in parse(text) {
        let [w, m, a, flag7e, x] = <[i32; 5]>::try_from(row[..5].to_vec()).unwrap();
        cells.entry((w, m, a, flag7e)).or_default().push(row);
        assert_eq!(x as usize, cells[&(w, m, a, flag7e)].len() - 1, "x order");
    }
    let mut checked = 0;
    for ((w, m, a, flag7e), pixels) in &cells {
        assert_eq!(pixels.len(), *w as usize);
        let mut kernel = RowKernel::new(mode(*m), *a as i16, *flag7e == 1, 0, *w as usize).with_build(build);
        for row in pixels {
            let px: Vec<u8> = row[5..13].iter().map(|v| *v as u8).collect();
            let want: Vec<u8> = row[13..17].iter().map(|v| *v as u8).collect();
            assert_eq!(
                kernel.blend(rgba(px[0..4].try_into().unwrap()), rgba(px[4..8].try_into().unwrap())),
                rgba(<[u8; 4]>::try_from(want).unwrap()),
                "capture {row:?}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 76);
}

pub(super) fn check_rows(text: &str, build: KernelBuild, mm3: Option<&[(String, String)]>) {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::ints;

    let meta = repo_str!("/reverse/evidence/cpu_blend_rows.json");
    let (group_w, src_w, src_x) = (7, 5, 1);
    assert!(meta.contains("\"group\":[7,5]") && meta.contains("\"src\":[5,4,1,1]"));
    let entries: BTreeMap<(i32, i32, i32), [u32; 4]> = match mm3 {
        Some(rows) => {
            let values = ints(get(rows, "rows"));
            assert_eq!(values.len(), 60 * 4);
            values
                .chunks(4)
                .map(|e| {
                    let ran = e[0] == 0 && e[2] == 1 && e[1] >= 256;
                    assert_eq!(e[3] >= 0, ran, "rows probe mm3 entries");
                    let v = if e[3] < 0 { 0 } else { e[3] as u32 };
                    (
                        (e[0] as i32, e[1] as i32, e[2] as i32),
                        rgba_mm3([v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff, (v >> 24) & 0xff]),
                    )
                })
                .collect()
        }
        None => BTreeMap::new(),
    };
    let mut cells: CellsByRow = BTreeMap::new();
    for row in parse(text) {
        let (head, _) = row.split_at(5);
        let [m, a, flag7e, _, y] = <[i32; 5]>::try_from(head.to_vec()).unwrap();
        cells.entry((m, a, flag7e)).or_default().entry(y).or_default().push(row);
    }
    let mut checked = 0;
    for ((m, a, flag7e), by_y) in &cells {
        let mut mm3 = entries.get(&(*m, *a, *flag7e)).copied().unwrap_or([0; 4]);
        let uses_mm3 = build == KernelBuild::Game && *m == 0 && *flag7e == 1 && *a >= 256;
        for (y, pixels) in by_y {
            let mut pixels = pixels.clone();
            pixels.sort_by_key(|row| row[3]);
            let mut kernel = RowKernel::new(
                mode(*m),
                *a as i16,
                *flag7e == 1,
                ((*y * group_w + src_x) * 4) as usize,
                src_w as usize,
            )
            .with_build(build)
            .with_mm3(mm3);
            for row in &pixels {
                let px: Vec<u8> = row[5..13].iter().map(|v| *v as u8).collect();
                let want: Vec<u8> = row[13..17].iter().map(|v| *v as u8).collect();
                assert_eq!(
                    kernel.blend(rgba(px[0..4].try_into().unwrap()), rgba(px[4..8].try_into().unwrap())),
                    rgba(<[u8; 4]>::try_from(want).unwrap()),
                    "rows {row:?}"
                );
                checked += 1;
            }
            if uses_mm3 {
                mm3 = kernel.mm3();
            }
        }
    }
    assert_eq!(checked, 1200);
}
