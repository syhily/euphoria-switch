#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use euphoria_switch::deko3d::CODE_MEMORY_SIZE;
use euphoria_switch::deko3d::dksh::DkshError;
use euphoria_switch::deko3d::dksh::aligned_code_offset;
use euphoria_switch::deko3d::dksh::code_fits_in_budget;
use euphoria_switch::deko3d::dksh::parse_dksh;
use euphoria_switch::deko3d::dksh::program_cost;

fn shaders_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("shaders")
}

#[test]
fn shipped_manifest_lists_unique_sha256_named_dksh_files_matching_disk() {
    let dir = shaders_dir();
    let manifest = std::fs::read_to_string(dir.join("manifest.tsv")).unwrap();
    let mut keys = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut count = 0usize;

    for line in manifest.lines() {
        let (key, name) = line.split_once('\t').expect("tab-separated manifest row");
        assert_eq!(key.len(), 64);
        assert!(key.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        assert_eq!(name, format!("{key}.dksh"));
        assert!(keys.insert(key.to_owned()), "duplicate manifest key {key}");
        assert!(names.insert(name.to_owned()), "duplicate manifest name {name}");
        assert!(dir.join(name).is_file(), "manifest entry {name} missing on disk");
        count += 1;
    }
    assert!(count > 0, "manifest must list quad shader stages");
    assert_eq!(count, 28, "quad-only manifest has 28 graphics/helper stages");

    let disk_dksh: BTreeSet<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".dksh"))
        .collect();
    assert_eq!(disk_dksh, names);
}

#[test]
fn every_shipped_dksh_parses_loads_and_fits_in_code_memory_budget() {
    let dir = shaders_dir();
    let manifest = std::fs::read_to_string(dir.join("manifest.tsv")).unwrap();

    let mut total_aligned_used = 0u32;
    let mut stages_seen = [0u32; 6];
    for line in manifest.lines() {
        let (key, name) = line.split_once('\t').unwrap();
        let bytes = std::fs::read(dir.join(name)).unwrap();
        let layout = parse_dksh(&bytes).unwrap_or_else(|e| panic!("{key} failed parse_dksh: {e}"));
        assert_eq!(
            layout.control_offset, 256,
            "{key}: DKSH control region starts after 24-byte header padded to 256"
        );
        assert_eq!(
            layout.code_offset, 256,
            "{key}: code immediately follows 256-byte control section"
        );
        assert_eq!(layout.programs_offset, 24, "{key}: program header table starts at 24");
        assert_eq!(layout.program_count, 1);
        assert_eq!(layout.code_size % 256, 0, "{key}: code size aligned to 256");
        assert_eq!(
            layout.code_end(),
            bytes.len() as u64,
            "{key}: code section extends to EOF"
        );
        assert_eq!(layout.program_header_offset() + 64, 88);
        assert!(layout.program_header_offset() + 64 <= layout.control_offset as usize);

        let cost = program_cost(&layout, &bytes).unwrap();
        assert!(
            cost.num_gprs > 0 && cost.num_gprs <= 255,
            "{key}: plausible GPR count {}",
            cost.num_gprs
        );
        assert_eq!(cost.code_size_bytes, layout.code_size);

        assert!(
            code_fits_in_budget(total_aligned_used, layout.code_size),
            "{key} exceeds budget"
        );
        total_aligned_used = aligned_code_offset(total_aligned_used) + layout.code_size;

        let stage_word = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
        let program_type = match stage_word {
            0 => 0usize,
            1 => 4usize,
            5 => 5usize,
            other => panic!("{key}: unexpected DKSH program stage type {other}"),
        };
        stages_seen[program_type] += 1;
    }

    assert!(stages_seen[0] > 0, "expected vertex stages");
    assert!(stages_seen[4] > 0, "expected fragment stages");
    assert_eq!(
        stages_seen[5], 1,
        "only text glyph compute stage remains for deko3d compute tests"
    );
    assert_eq!(stages_seen[0] + stages_seen[4] + stages_seen[5], 28);
    assert!(
        total_aligned_used < 128 * 1024,
        "quad-only DKSH code footprint stays small: {total_aligned_used}"
    );
    assert!(total_aligned_used < CODE_MEMORY_SIZE / 2);
}

#[test]
fn parse_dksh_rejects_non_single_program_counts_and_unaligned_or_short_program_tables() {
    assert_eq!(parse_dksh(&[0u8; 23]), Err(DkshError::Truncated));

    let manifest = std::fs::read_to_string(shaders_dir().join("manifest.tsv")).unwrap();
    let first_name = manifest.lines().next().unwrap().split_once('\t').unwrap().1;
    let mut bytes = std::fs::read(shaders_dir().join(first_name)).unwrap();

    bytes[20..24].copy_from_slice(&2u32.to_le_bytes());
    assert_eq!(parse_dksh(&bytes), Err(DkshError::UnsupportedProgramCount(2)));

    bytes[20..24].copy_from_slice(&1u32.to_le_bytes());
    bytes[16..20].copy_from_slice(&16u32.to_le_bytes());
    assert_eq!(parse_dksh(&bytes), Err(DkshError::SectionOutOfBounds));
}
