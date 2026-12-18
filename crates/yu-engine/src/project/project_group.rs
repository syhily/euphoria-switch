use super::*;
#[derive(Clone, Debug)]
pub struct Project {
    pub(crate) root: PathBuf,
    pub(crate) aux_root: PathBuf,

    pub(crate) data_root: PathBuf,

    pub(crate) packs: PackSet,

    pub(crate) loose: Option<PathBuf>,

    pub(crate) resources: Option<PathBuf>,

    pub(crate) patch_root: Option<PathBuf>,

    pub(crate) source_order: SourceOrder,

    pub(crate) checksum_policy: ChecksumPolicy,

    pub(crate) overlay: yu_vfs::SharedMem,
}

impl Project {
    pub fn discover(root: &Path, data_override: Option<&Path>) -> Result<Self, Failure> {
        let overlay = yu_vfs::SharedMem::new(CODEC);

        if let Some(data) = data_override {
            if data.is_file() {
                let dir = parent_dir(data);
                return Self::assemble(root, &dir, false, Some(data), overlay);
            }
            if data.is_dir() {
                return Self::assemble(root, data, false, None, overlay);
            }
            return Err(Failure::new(
                EXIT_MISSING,
                format!(
                    "the path --data points to does not exist: {}",
                    data.display()
                ),
            ));
        }

        if root.is_file() {
            let dir = parent_dir(root);
            return Self::assemble(&dir, &dir, false, Some(root), overlay);
        }
        if !root.is_dir() {
            return Err(Failure::new(
                EXIT_MISSING,
                format!(
                    "the project root does not exist: {}; expected <project>/data.ypf, <project>/data/ or <project>/pac/*.ypf",
                    root.display()
                ),
            ));
        }

        let dev = root.join("data");
        let data_root = if dev.is_dir() {
            dev
        } else {
            root.to_path_buf()
        };
        Self::assemble(root, &data_root, true, None, overlay)
    }

    pub(crate) fn assemble(
        root: &Path,
        data_root: &Path,
        scan_project_root: bool,
        preferred: Option<&Path>,
        overlay: yu_vfs::SharedMem,
    ) -> Result<Self, Failure> {
        let mut packs = PackSet::default();
        let mut updates: Vec<(u32, PathBuf)> = Vec::new();
        let mut seen: Vec<PathBuf> = Vec::new();

        let mut roots: Vec<&Path> = vec![data_root];
        if scan_project_root && root != data_root {
            roots.push(root);
        }
        for dir in scan_dirs(&roots) {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut files: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_file() && is_ypf_name(p))
                .collect();

            files.sort();
            for path in files {
                let identity = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                if seen.contains(&identity) {
                    continue;
                }
                seen.push(identity);
                if !has_ypf_magic(&path) {
                    packs.skipped.push(path);
                } else if let Some(n) = update_number(&path) {
                    updates.push((n, path));
                } else {
                    packs.base.push(path);
                }
            }
        }

        packs.base.sort();
        if let Some(preferred) = preferred {
            if !has_ypf_magic(preferred) {
                return Err(Failure::new(
                    EXIT_MISSING,
                    format!(
                        "the given data pack is not a YPF (magic mismatch): {}",
                        preferred.display()
                    ),
                ));
            }
            packs.base = vec![preferred.to_path_buf()];
        }
        updates.sort_by_key(|(n, _)| *n);
        packs.updates = updates.into_iter().map(|(_, path)| path).collect();

        let loose = looks_like_data_root(data_root).then(|| data_root.to_path_buf());
        if packs.is_empty() && loose.is_none() {
            return Err(Failure::new(
                EXIT_MISSING,
                format!(
                    "no data entry point: no YPF packs and no loose data directories under {} (ysbin/cg/config/save/pac etc.)",
                    data_root.display()
                ),
            ));
        }
        let resources_dir = data_root.join("resources");
        let resources = resources_dir.is_dir().then_some(resources_dir);

        Ok(Self {
            root: root.to_path_buf(),

            aux_root: if root.is_dir() {
                root.to_path_buf()
            } else {
                data_root.to_path_buf()
            },
            data_root: data_root.to_path_buf(),
            packs,
            loose,
            resources,
            patch_root: None,
            source_order: SourceOrder::default(),

            checksum_policy: ChecksumPolicy::Strict,
            overlay,
        })
    }

    pub fn checksum_policy(&self) -> ChecksumPolicy {
        self.checksum_policy
    }

    pub fn set_checksum_policy(&mut self, policy: ChecksumPolicy) {
        self.checksum_policy = policy;
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    pub fn ysc_version(&self) -> Option<u32> {
        let source = self.open_source().ok()?;
        let key = yu_vfs::LookupKey::new(b"ysbin/ysc.ybn", CODEC).ok()?;
        let bytes = source.open(&key).ok()?;
        if bytes.len() < 8 || &bytes[..4] != b"YSCM" {
            return None;
        }
        Some(u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]))
    }

    pub fn aux_root(&self) -> &Path {
        &self.aux_root
    }

    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    pub fn packs(&self) -> &PackSet {
        &self.packs
    }

    pub fn loose(&self) -> Option<&Path> {
        self.loose.as_deref()
    }

    pub fn resources(&self) -> Option<&Path> {
        self.resources.as_deref()
    }

    pub fn patch_root(&self) -> Option<&Path> {
        self.patch_root.as_deref()
    }

    pub fn set_patch_root(&mut self, root: Option<PathBuf>) {
        self.patch_root = root;
    }

    pub fn entry(&self) -> DataEntry {
        if self.packs.is_empty() {
            DataEntry::Loose(self.loose.clone().unwrap_or_else(|| self.data_root.clone()))
        } else {
            DataEntry::Packed(self.packs.clone())
        }
    }

    pub fn update_packs(&self) -> Vec<PathBuf> {
        self.packs.updates.clone()
    }

    pub fn source_order(&self) -> SourceOrder {
        self.source_order
    }

    pub fn set_source_order(&mut self, order: SourceOrder) {
        self.source_order = order;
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
        if let Some(dir) = &self.loose {
            if dir.is_dir() {
                mount.push(Box::new(DirSource::open(dir, CODEC).map_err(|d| {
                    Failure::runtime(format!("failed to open {}: {d}", dir.display()))
                })?));
            }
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
        Ok(Box::new(DirSource::open(&self.aux_root, CODEC).map_err(
            |d| Failure::runtime(format!("failed to open {}: {d}", self.aux_root.display())),
        )?))
    }

    pub fn mount(&self) -> Result<Mount, Failure> {
        let mut mount = Mount::new(CODEC);
        self.push_sources(&mut mount)?;
        Ok(mount)
    }

    pub fn describe(&self) -> DatasetInfo {
        let kind = if self.packs.is_empty() {
            "loose"
        } else {
            "packed"
        };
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
