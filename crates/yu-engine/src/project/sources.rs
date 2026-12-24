use std::path::Path;
use std::sync::Arc;

use yu_vfs::DataSource;
use yu_vfs::DirSource;
use yu_vfs::Mount;

use crate::Failure;
use crate::project::Project;
use crate::project::ProjectDirSources;
use crate::project::open_ypf;

fn exclude_packed_archives(path: &Path, _is_dir: bool) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("ypf"))
}

fn map_dir_open(dir: &Path, error: yu_diag::Diag) -> Failure {
    Failure::runtime(format!("failed to open {}: {error}", dir.display()))
}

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

    fn dir_sources(&self) -> Result<Arc<ProjectDirSources>, Failure> {
        let mut guard = self.dir_cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(cached) = guard.as_ref() {
            return Ok(Arc::clone(cached));
        }
        let loose = self
            .loose
            .as_ref()
            .filter(|dir| dir.is_dir())
            .map(|dir| {
                DirSource::open_with_filter(dir, &exclude_packed_archives)
                    .map(Arc::new)
                    .map_err(|error| map_dir_open(dir, error))
            })
            .transpose()?;
        let resources = self
            .resources
            .as_ref()
            .map(|dir| {
                DirSource::open(dir)
                    .map(Arc::new)
                    .map_err(|error| map_dir_open(dir, error))
            })
            .transpose()?;
        let aux_dir = if self.aux_root.is_dir() {
            Some(&self.aux_root)
        } else {
            None
        };
        let aux = aux_dir
            .map(|dir| {
                DirSource::open_with_filter(dir, &exclude_packed_archives)
                    .map(Arc::new)
                    .map_err(|error| map_dir_open(dir, error))
            })
            .transpose()?;
        let sources = Arc::new(ProjectDirSources { loose, resources, aux });
        *guard = Some(Arc::clone(&sources));
        Ok(sources)
    }

    pub(crate) fn push_loose(&self, mount: &mut Mount) -> Result<(), Failure> {
        let sources = self.dir_sources()?;
        if let Some(loose) = &sources.loose {
            mount.push_shared(Arc::clone(loose) as Arc<dyn DataSource>);
        }
        Ok(())
    }

    pub(crate) fn push_resources(&self, mount: &mut Mount) -> Result<(), Failure> {
        let sources = self.dir_sources()?;
        if let Some(resources) = &sources.resources {
            mount.push_shared(Arc::clone(resources) as Arc<dyn DataSource>);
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
        let sources = self.dir_sources()?;
        match &sources.aux {
            Some(aux) => Ok(Box::new(Arc::clone(aux))),
            None => Ok(Box::new(yu_vfs::MemSource::new())),
        }
    }

    pub fn mount(&self) -> Result<Mount, Failure> {
        let mut mount = Mount::new();
        self.push_sources(&mut mount)?;
        Ok(mount)
    }
}
