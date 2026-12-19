use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;

use crate::vm::Vm;
use crate::vm::handlers::IMAGE_HEADER_PROBE;

impl Vm {
    pub(crate) fn resolve_movie_meta(&mut self, key: &[u8]) -> Option<yu_model::event::MovieInfo> {
        if let Some(hit) = self.movie_meta_cache.get(key) {
            return *hit;
        }
        let mut candidates: Vec<Vec<u8>> = vec![key.to_vec()];
        let mut with_ext = key.to_vec();
        with_ext.extend_from_slice(b".ymv");
        candidates.push(with_ext);
        let mut found = None;
        'probe: for path in candidates {
            let Some(bytes) = self.open_asset_prefix(&path, yu_format::movie::ymv::HEADER_BYTES) else {
                continue;
            };
            match yu_format::movie::ymv::Ymv::parse_header(&bytes, &path) {
                Ok(info) => {
                    found = Some(yu_model::event::MovieInfo {
                        frames: info.frames,
                        width: info.width,
                        height: info.height,
                        fps: info.fps,
                        has_alpha: info.has_alpha,
                    });
                    break 'probe;
                }
                Err(err) => {
                    self.report(diag::recoverable(
                        code::rt::MOVIE_ASSET,
                        Boundary::Script,
                        format!("`{}`:{} {}", String::from_utf8_lossy(&path), err.code, err.detail),
                    ));
                    break 'probe;
                }
            }
        }
        self.movie_meta_cache.insert(key.to_vec(), found);
        found
    }

    pub(crate) fn resolve_asset_size(&mut self, key: &[u8]) -> Option<(u32, u32)> {
        if let Some(hit) = self.asset_size_cache.get(key) {
            return *hit;
        }
        let mut found = None;
        let ext_order = self.tables.boot.config.image_ext_order;

        let v500 = self.tables.boot.yscm.version == 500;
        let mut candidates: Vec<Vec<u8>> = Vec::new();
        if has_image_extension_with(key, self.name_text_codec()) {
            candidates.push(key.to_vec());
        }
        for &code in ext_order.iter() {
            if code == 0 {
                break;
            }
            let Some(ext) = yu_format::image::ext::extension(code, v500) else {
                continue;
            };
            let mut path = key.to_vec();
            path.extend_from_slice(ext.as_bytes());
            if !candidates.contains(&path) {
                candidates.push(path);
            }
        }

        if !has_image_extension_with(key, self.name_text_codec()) {
            let mut path = key.to_vec();
            path.extend_from_slice(b".webp");
            if !candidates.contains(&path) {
                candidates.push(path);
            }
        }
        'probe: for path in candidates {
            let size = match self.open_asset_prefix(&path, IMAGE_HEADER_PROBE) {
                Some(prefix) => match crate::image::pixel_size(&prefix) {
                    Some(size) => Some(size),
                    None => self.open_asset(&path).and_then(|full| crate::image::pixel_size(&full)),
                },
                None => None,
            };
            if let Some(size) = size {
                found = Some(size);
                break 'probe;
            }
        }
        self.asset_size_cache.insert(key.to_vec(), found);
        found
    }
}

fn has_image_extension_with(key: &[u8], codec: yu_format::Codec) -> bool {
    let mut start = 0;
    let mut i = 0;
    while i < key.len() {
        let step = codec.char_len_at(key, i);
        if step == 1 && (key[i] == b'/' || key[i] == b'\\') {
            start = i + 1;
        }
        i += step;
    }
    let name = &key[start..];
    match name.iter().rposition(|&b| b == b'.') {
        Some(0) | None => false,
        Some(_) => true,
    }
}

pub fn has_image_extension(key: &[u8]) -> bool {
    has_image_extension_with(key, yu_format::Codec::Cp932)
}
