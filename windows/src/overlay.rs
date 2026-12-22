use std::collections::BTreeMap;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use yu_vfs::DataSource;
use yu_vfs::DirTree;
use yu_vfs::Entry;
use yu_vfs::LookupKey;

pub struct EmbeddedOverlay {
    blobs: HashMap<LookupKey, &'static [u8]>,
    tree: DirTree,
    cache: Mutex<OverlayCache>,
}

struct OverlayCache {
    entries: BTreeMap<LookupKey, Arc<Vec<u8>>>,
    order: Vec<LookupKey>,
    bytes: usize,
}

impl EmbeddedOverlay {
    const CACHE_MAX_BYTES: usize = 32 * 1024 * 1024;

    pub fn new(items: &[(&'static str, &'static [u8])]) -> Arc<Self> {
        let mut blobs = HashMap::with_capacity(items.len());
        let mut tree = DirTree::new();
        for (rel, bytes) in items {
            let win_rel = rel.replace('/', "\\");
            if let Ok(key) = LookupKey::new(win_rel.as_bytes(), yu_format::Codec::Cp932) {
                if key.is_root() {
                    continue;
                }
                let _ = tree.insert_file(&key, bytes.len() as u64);
                blobs.insert(key, *bytes);
            }
        }
        Arc::new(Self {
            blobs,
            tree,
            cache: Mutex::new(OverlayCache {
                entries: BTreeMap::new(),
                order: Vec::new(),
                bytes: 0,
            }),
        })
    }

    fn fetch(&self, path: &LookupKey) -> Option<Arc<Vec<u8>>> {
        {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(hit) = cache.entries.get(path) {
                let hit = Arc::clone(hit);
                cache.order.retain(|k| k != path);
                cache.order.push(path.clone());
                return Some(hit);
            }
        }
        let raw = self.blobs.get(path)?;
        let bytes = Arc::new((*raw).to_vec());
        let len = bytes.len();
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        while cache.bytes + len > Self::CACHE_MAX_BYTES {
            if cache.order.is_empty() {
                break;
            }
            let oldest = cache.order.remove(0);
            if let Some(evicted) = cache.entries.remove(&oldest) {
                cache.bytes = cache.bytes.saturating_sub(evicted.len());
            }
        }
        cache.order.retain(|k| k != path);
        cache.order.push(path.clone());
        cache.bytes = cache.bytes.saturating_add(len);
        cache.entries.insert(path.clone(), Arc::clone(&bytes));
        Some(bytes)
    }
}

impl yu_engine::project::ProjectOverlaySource for EmbeddedOverlay {
    fn label(&self) -> &str {
        "embedded-overlay"
    }
}

impl DataSource for EmbeddedOverlay {
    fn open(&self, path: &LookupKey) -> Result<Vec<u8>, yu_diag::Diag> {
        self.fetch(path).map(|b| (*b).clone()).ok_or_else(|| missing_err(path))
    }

    fn open_range(&self, path: &LookupKey, offset: u64, len: usize) -> Result<Vec<u8>, yu_diag::Diag> {
        if let Some(raw) = self.blobs.get(path) {
            let start = usize::try_from(offset).unwrap_or(raw.len()).min(raw.len());
            let end = start.saturating_add(len).min(raw.len());
            return Ok(raw[start..end].to_vec());
        }
        Err(missing_err(path))
    }

    fn file_len(&self, path: &LookupKey) -> Option<u64> {
        self.blobs.get(path).map(|b| b.len() as u64)
    }

    fn exists(&self, path: &LookupKey) -> bool {
        self.blobs.contains_key(path)
    }

    fn list(&self, path: &LookupKey) -> Result<Vec<Entry>, yu_diag::Diag> {
        self.tree.list(path, self.source_name()).map_err(|_| missing_err(path))
    }

    fn source_name(&self) -> &str {
        "embedded-overlay"
    }
}

fn missing_err(path: &LookupKey) -> yu_diag::Diag {
    yu_vfs::missing(path, "embedded-overlay")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use yu_vfs::DataSource;

    use super::EmbeddedOverlay;
    use super::LookupKey;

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
}
