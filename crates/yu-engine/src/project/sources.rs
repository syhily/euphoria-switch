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
        Ok(())
    }

    pub(crate) fn push_packs(&self, mount: &mut Mount) -> Result<(), Failure> {
        for path in &self.packs.base {
            mount.push(Box::new(open_ypf(path, self.checksum_policy)?));
        }
        for path in &self.packs.updates {
            mount.push(Box::new(open_ypf(path, self.checksum_policy)?));
        }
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
