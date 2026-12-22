use std::path::PathBuf;

use yu_vfs::DataSource;
use yu_vfs::DirSource;
use yu_vfs::Mount;

use crate::Failure;
use crate::project::CODEC;
use crate::project::DatasetInfo;
use crate::project::Project;
use crate::project::SourceOrder;
use crate::project::open_ypf;

impl Project {
    pub fn update_packs(&self) -> Vec<PathBuf> {
        self.packs.updates.clone()
    }

    pub fn source_order(&self) -> SourceOrder {
        self.source_order
    }

    pub fn set_source_order(&mut self, order: SourceOrder) {
        self.source_order = order;
    }

    pub fn clear_update_packs(&mut self) {
        self.packs.updates.clear();
    }

    pub(crate) fn push_sources(&self, mount: &mut Mount) -> Result<(), Failure> {
        match self.source_order {
            SourceOrder::LooseFirst => {
                self.push_packs(mount)?;
                self.push_loose(mount)?;
            }
            SourceOrder::PackFirst => {
                self.push_loose(mount)?;
                self.push_packs(mount)?;
            }
        }
        self.push_resources(mount)?;

        mount.push(Box::new(self.overlay.clone()));
        if let Some(extra) = &self.extra_overlay {
            mount.push(Box::new(SharedExtraOverlay(std::sync::Arc::clone(extra))));
        }
        Ok(())
    }

    pub(crate) fn push_packs(&self, mount: &mut Mount) -> Result<(), Failure> {
        let key = (
            self.packs.base.clone(),
            self.packs.updates.clone(),
            self.checksum_policy,
        );
        {
            let guard = self
                .pack_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(entry) = guard.as_ref()
                && entry.key == key
            {
                for source in &entry.sources {
                    mount.push_shared(std::sync::Arc::clone(source));
                }
                return Ok(());
            }
        }
        let mut sources: Vec<std::sync::Arc<dyn DataSource>> =
            Vec::with_capacity(self.packs.base.len() + self.packs.updates.len());
        for path in self.packs.base.iter().chain(self.packs.updates.iter()) {
            sources.push(std::sync::Arc::new(open_ypf(path, self.checksum_policy)?));
        }
        for source in &sources {
            mount.push_shared(std::sync::Arc::clone(source));
        }
        let mut guard = self
            .pack_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some(crate::project::PackCacheEntry { key, sources });
        Ok(())
    }

    pub(crate) fn push_loose(&self, mount: &mut Mount) -> Result<(), Failure> {
        if let Some(dir) = &self.loose
            && dir.is_dir()
        {
            mount.push(Box::new(DirSource::open(dir, CODEC).map_err(|d| {
                Failure::runtime(format!("failed to open {}: {d}", dir.display()))
            })?));
        }
        Ok(())
    }

    pub(crate) fn push_resources(&self, mount: &mut Mount) -> Result<(), Failure> {
        if let Some(patch_root) = &self.patch_root {
            let dir = patch_root.join("resources");
            if dir.is_dir() && self.resources.as_deref() != Some(dir.as_path()) {
                mount.push(Box::new(DirSource::open(&dir, CODEC).map_err(|d| {
                    Failure::runtime(format!("failed to open {}: {d}", dir.display()))
                })?));
            }
        }
        if let Some(dir) = &self.resources {
            mount.push(Box::new(DirSource::open(dir, CODEC).map_err(|d| {
                Failure::runtime(format!("failed to open {}: {d}", dir.display()))
            })?));
        }
        Ok(())
    }

    pub fn open_source(&self) -> Result<Box<dyn DataSource>, Failure> {
        let mut mount = Mount::new(CODEC);
        self.push_sources(&mut mount)?;
        Ok(Box::new(mount))
    }

    pub fn overlay(&self) -> &yu_vfs::SharedMem {
        &self.overlay
    }

    pub fn open_aux(&self) -> Result<Box<dyn DataSource>, Failure> {
        Ok(Box::new(DirSource::open(&self.aux_root, CODEC).map_err(|d| {
            Failure::runtime(format!("failed to open {}: {d}", self.aux_root.display()))
        })?))
    }

    pub fn mount(&self) -> Result<Mount, Failure> {
        let mut mount = Mount::new(CODEC);
        self.push_sources(&mut mount)?;
        Ok(mount)
    }

    pub fn describe(&self) -> DatasetInfo {
        let kind = if self.packs.is_empty() { "loose" } else { "packed" };
        let path = self
            .packs
            .base
            .first()
            .or_else(|| self.packs.updates.first())
            .cloned()
            .unwrap_or_else(|| self.data_root.clone());
        let bytes = self
            .packs
            .base
            .iter()
            .chain(self.packs.updates.iter())
            .filter_map(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .sum();
        DatasetInfo {
            kind,
            path,
            bytes,
            packs: self.packs.base.len(),
            updates: self.packs.updates.len(),
            skipped: self.packs.skipped.len(),
        }
    }
}

struct SharedExtraOverlay(std::sync::Arc<dyn crate::project::ProjectOverlaySource>);

impl DataSource for SharedExtraOverlay {
    fn open(&self, path: &yu_vfs::LookupKey) -> Result<Vec<u8>, yu_diag::Diag> {
        self.0.open(path)
    }

    fn open_prefix(&self, path: &yu_vfs::LookupKey, max: usize) -> Result<Vec<u8>, yu_diag::Diag> {
        self.0.open_prefix(path, max)
    }

    fn open_range(&self, path: &yu_vfs::LookupKey, offset: u64, len: usize) -> Result<Vec<u8>, yu_diag::Diag> {
        self.0.open_range(path, offset, len)
    }

    fn file_len(&self, path: &yu_vfs::LookupKey) -> Option<u64> {
        self.0.file_len(path)
    }

    fn exists(&self, path: &yu_vfs::LookupKey) -> bool {
        self.0.exists(path)
    }

    fn list(&self, path: &yu_vfs::LookupKey) -> Result<Vec<yu_vfs::Entry>, yu_diag::Diag> {
        self.0.list(path)
    }

    fn source_name(&self) -> &str {
        self.0.source_name()
    }
}
