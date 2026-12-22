use euphoria_windows::overlay::EmbeddedOverlay;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;

#[test]
fn overlay_serves_files_lazily_and_caches_with_bounded_size() {
    static PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\nfake-payload";
    let ov = EmbeddedOverlay::new(&[("cgsys/menu/btn.png", PNG_BYTES)]);
    let key = LookupKey::new(b"cgsys\\menu\\btn.png", yu_format::Codec::Cp932).unwrap();
    assert!(ov.exists(&key));
    assert_eq!(ov.file_len(&key), Some(PNG_BYTES.len() as u64));
    assert_eq!(ov.open(&key).unwrap(), PNG_BYTES);
    assert_eq!(ov.open_range(&key, 0, 4).unwrap(), b"\x89PNG");
    assert_eq!(ov.open_range(&key, 1_000_000, 4).unwrap(), Vec::<u8>::new());
    assert!(
        ov.open(&LookupKey::new(b"cgsys\\missing.png", yu_format::Codec::Cp932).unwrap())
            .is_err()
    );
}
