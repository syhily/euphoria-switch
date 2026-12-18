use yu_diag::Diag;

pub trait SoundLoader: Send {
    fn load(&self, name: &[u8]) -> Result<Option<Vec<u8>>, Diag>;
}

#[derive(Default)]
pub struct MemoryLoader {
    files: std::collections::BTreeMap<Vec<u8>, Vec<u8>>,
}

impl MemoryLoader {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, name: impl Into<Vec<u8>>, bytes: impl Into<Vec<u8>>) {
        self.files.insert(name.into(), bytes.into());
    }
}

impl SoundLoader for MemoryLoader {
    fn load(&self, name: &[u8]) -> Result<Option<Vec<u8>>, Diag> {
        Ok(self.files.get(name).cloned())
    }
}
