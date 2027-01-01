use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::ImageFormat;
use yu_vfs::LookupKey;

use crate::core::texture::Cached;
use crate::core::texture::MISSING;
use crate::core::texture::TextureStore;
use crate::core::texture::UNSUPPORTED;
use crate::core::texture::display_bytes;
use crate::core::texture::unimplemented;

impl TextureStore {
    pub(crate) fn resolve_lookup(&mut self, key: &[u8]) -> Result<LookupKey, Cached> {
        let candidates = self.candidates(key);
        for (candidate, format) in candidates {
            let lookup = match LookupKey::new(&candidate) {
                Ok(lookup) => lookup,
                Err(diag) => {
                    return Err(Cached {
                        result: Err(unimplemented(
                            MISSING,
                            key.to_vec(),
                            format!(
                                "candidate path cannot be normalized: {} ({})",
                                display_bytes(&candidate),
                                diag.detail
                            ),
                        )),
                    });
                }
            };
            if !self.source.exists(&lookup) {
                continue;
            }
            if let Some(format) = format
                && (format == ImageFormat::Psb || matches!(format, ImageFormat::Other(_)))
            {
                return Err(Cached {
                    result: Err(unimplemented(
                        UNSUPPORTED,
                        key.to_vec(),
                        format!(
                            "hit {}: no decoder for engine format code {}",
                            display_bytes(&candidate),
                            format.as_str()
                        ),
                    )),
                });
            }
            return Ok(lookup);
        }
        let tried = self.candidates(key).len();
        Err(Cached {
            result: Err(Diag::recoverable(MISSING, Boundary::Data)
                .at_data(key.to_vec(), 0)
                .with_detail(format!(
                    "asset {} does not exist; tried {tried} candidates",
                    display_bytes(key)
                ))),
        })
    }
}
