use yu_vfs::DataSource;
use yu_vfs::DirSource;
use yu_vfs::Mount;

use crate::Failure;
use crate::project::Project;
use crate::project::open_ypf;

impl Project {
    pub(crate) fn push_sources(&self, mount: &mut Mount) -> Result<(), Failure> {
        self.push_packs(mount)?;
        self.push_loose(mount)?;
        self.push_resources(mount)?;
        mount.push(Box::new(self.overlay.clone()));
        Ok(())
    }

    pub(crate) fn push_packs(&self, mount: &mut Mount) -> Result<(), Failure> {
        let key = self.packs.base.clone();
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
        let mut sources: Vec<std::sync::Arc<dyn DataSource>> = Vec::with_capacity(self.packs.base.len());
        for path in &self.packs.base {
            sources.push(std::sync::Arc::new(open_ypf(path)?));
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
            mount.push(Box::new(DirSource::open(dir).map_err(|d| {
                Failure::runtime(format!("failed to open {}: {d}", dir.display()))
            })?));
        }
        Ok(())
    }

    pub(crate) fn push_resources(&self, mount: &mut Mount) -> Result<(), Failure> {
        if let Some(dir) = &self.resources {
            mount.push(Box::new(DirSource::open(dir).map_err(|d| {
                Failure::runtime(format!("failed to open {}: {d}", dir.display()))
            })?));
        }
        Ok(())
    }

    pub(crate) fn shared_mount(&self) -> Result<std::sync::Arc<Mount>, Failure> {
        {
            let guard = self
                .mount_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(mount) = guard.as_ref() {
                return Ok(std::sync::Arc::clone(mount));
            }
        }
        let mut mount = Mount::new();
        self.push_sources(&mut mount)?;
        let shared = std::sync::Arc::new(mount);
        let mut guard = self
            .mount_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(existing) = guard.as_ref() {
            return Ok(std::sync::Arc::clone(existing));
        }
        *guard = Some(std::sync::Arc::clone(&shared));
        Ok(shared)
    }

    pub fn open_source(&self) -> Result<Box<dyn DataSource>, Failure> {
        Ok(Box::new(self.shared_mount()?))
    }

    pub fn overlay(&self) -> &yu_vfs::SharedMem {
        &self.overlay
    }

    pub(crate) fn open_aux(&self) -> Result<Box<dyn DataSource>, Failure> {
        Ok(Box::new(DirSource::open(&self.aux_root).map_err(|d| {
            Failure::runtime(format!("failed to open {}: {d}", self.aux_root.display()))
        })?))
    }

    pub fn mount(&self) -> Result<Mount, Failure> {
        let mut mount = Mount::new();
        self.push_sources(&mut mount)?;
        Ok(mount)
    }
}
