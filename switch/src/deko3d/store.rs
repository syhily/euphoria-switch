use std::collections::HashMap;
use std::fs;
use std::sync::Mutex;

use crate::deko3d::dksh::parse_dksh;
use crate::deko3d::dksh::program_cost;

#[derive(Debug)]
pub struct ShaderStore {
    dir: String,
    state: Mutex<ShaderStoreState>,
}

#[derive(Debug, Default)]
struct ShaderStoreState {
    index: Option<HashMap<String, String>>,
    bytes: HashMap<String, Vec<u8>>,
}

impl ShaderStore {
    pub fn new(dir: &str) -> Self {
        Self {
            dir: dir.trim_end_matches('/').to_string(),
            state: Mutex::new(ShaderStoreState::default()),
        }
    }

    pub fn shared() -> &'static Self {
        static SHARED: std::sync::OnceLock<ShaderStore> = std::sync::OnceLock::new();
        SHARED.get_or_init(|| Self::new(&shader_root()))
    }

    pub fn dir(&self) -> &str {
        &self.dir
    }

    pub fn load(&self, key: &str) -> Option<Vec<u8>> {
        let mut state = self.state.lock().ok()?;
        if let Some(bytes) = state.bytes.get(key) {
            return Some(bytes.clone());
        }
        if state.index.is_none() {
            state.index = self.read_index();
        }
        let name = state.index.as_ref()?.get(key)?.clone();
        let bytes = fs::read(format!("{}/{name}", self.dir)).ok()?;
        let layout = parse_dksh(&bytes).ok()?;
        program_cost(&layout, &bytes).ok()?;
        state.bytes.insert(key.to_string(), bytes.clone());
        Some(bytes)
    }

    fn read_index(&self) -> Option<HashMap<String, String>> {
        let text = fs::read_to_string(format!("{}/manifest.tsv", self.dir)).ok()?;
        let mut map = HashMap::new();
        for line in text.lines() {
            let mut parts = line.split('\t');
            if let (Some(k), Some(name)) = (parts.next(), parts.next())
                && !k.is_empty()
                && !name.is_empty()
                && !name.contains('/')
                && !name.contains('\\')
                && name != ".."
            {
                map.insert(k.to_string(), name.to_string());
            }
        }
        (!map.is_empty()).then_some(map)
    }
}

pub fn shader_root() -> String {
    std::env::var("EUPHORIA_SWITCH_SHADER_DIR").unwrap_or_else(|_| "romfs:/shaders".to_string())
}
