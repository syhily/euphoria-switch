#![cfg(all(feature = "gpu", not(feature = "gpu-probe")))]
#![allow(clippy::unwrap_used)]

use euphoria_switch::deko3d::CODE_MEMORY_SIZE;
use euphoria_switch::deko3d::dksh::DKSH_MAGIC;
use euphoria_switch::deko3d::dksh::DkshError;
use euphoria_switch::deko3d::dksh::aligned_code_offset;
use euphoria_switch::deko3d::dksh::code_fits_in_budget;
use euphoria_switch::deko3d::dksh::parse_dksh;
use euphoria_switch::deko3d::dksh::program_cost;

fn sample_dksh(control_sz: u32, code_sz: u32, programs_off: u32, count: u32) -> Vec<u8> {
    let total = 1024;
    let mut buf = vec![0u8; total];
    let words: [u32; 6] = [DKSH_MAGIC, 24, control_sz, code_sz, programs_off, count];
    for (i, w) in words.iter().enumerate() {
        buf[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    let base = programs_off as usize;
    if base + 64 <= total {
        buf[base + 8..base + 12].copy_from_slice(&7u32.to_le_bytes());
        buf[base + 20..base + 24].copy_from_slice(&512u32.to_le_bytes());
    }
    buf
}

#[test]
fn parses_valid_single_program_dksh_and_extracts_program_header_fields() {
    let buf = sample_dksh(256, 512, 24, 1);
    let layout = parse_dksh(&buf).expect("valid DKSH header");
    assert_eq!(layout.code_offset, 256);
    assert_eq!(layout.code_size, 512);
    assert_eq!(layout.programs_offset, 24);
    assert_eq!(layout.program_count, 1);
    assert_eq!(layout.program_header_offset(), 24);
    assert_eq!(layout.code_end(), 768);

    let cost = program_cost(&layout, &buf).expect("program header readable");
    assert_eq!(cost.num_gprs, 7);
    assert_eq!(cost.per_warp_scratch_bytes, 512);
    assert_eq!(cost.code_size_bytes, 512);
}

#[test]
fn rejects_short_buffers_bad_magic_and_zero_or_multiple_programs() {
    assert_eq!(parse_dksh(&[]), Err(DkshError::Truncated));
    assert_eq!(parse_dksh(&[0x44, 0x4b, 0x53, 0x48]), Err(DkshError::Truncated));
    assert_eq!(parse_dksh(&[0u8; 23]), Err(DkshError::Truncated));

    let mut bad_magic = sample_dksh(256, 256, 24, 1);
    bad_magic[0] = 0x58;
    assert_eq!(parse_dksh(&bad_magic), Err(DkshError::BadMagic(0x48534b58)));

    assert_eq!(
        parse_dksh(&sample_dksh(256, 256, 24, 0)),
        Err(DkshError::UnsupportedProgramCount(0))
    );
    assert_eq!(
        parse_dksh(&sample_dksh(256, 256, 24, 2)),
        Err(DkshError::UnsupportedProgramCount(2))
    );
}

#[test]
fn rejects_out_of_bounds_sections_and_program_headers_without_overflow_panic() {
    assert_eq!(
        parse_dksh(&sample_dksh(256, 100_000, 24, 1)),
        Err(DkshError::SectionOutOfBounds)
    );
    assert_eq!(
        parse_dksh(&sample_dksh(256, 256, 1_000_000, 1)),
        Err(DkshError::SectionOutOfBounds)
    );

    // Craft headers with huge u32 offsets/sizes that would overflow u32 if summed naively
    let mut overflow = sample_dksh(256, 256, 24, 1);
    overflow[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    overflow[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(parse_dksh(&overflow), Err(DkshError::SectionOutOfBounds));

    overflow[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(parse_dksh(&overflow), Err(DkshError::SectionOutOfBounds));

    overflow = sample_dksh(0, 256, 24, 1);
    overflow[8..12].copy_from_slice(&4u32.to_le_bytes());
    assert_eq!(parse_dksh(&overflow), Err(DkshError::SectionOutOfBounds));
}

#[test]
fn code_offsets_are_aligned_and_budget_is_strictly_bounded_with_unusable_margin() {
    assert_eq!(aligned_code_offset(0), 0);
    assert_eq!(aligned_code_offset(1), 256);
    assert_eq!(aligned_code_offset(255), 256);
    assert_eq!(aligned_code_offset(256), 256);
    assert_eq!(aligned_code_offset(257), 512);

    let usable_limit = CODE_MEMORY_SIZE - 1024;
    assert!(code_fits_in_budget(0, 256));
    assert!(code_fits_in_budget(0, usable_limit));
    assert!(!code_fits_in_budget(0, usable_limit + 1));
    assert!(!code_fits_in_budget(usable_limit, 1));
    assert!(!code_fits_in_budget(0, u32::MAX));
}
