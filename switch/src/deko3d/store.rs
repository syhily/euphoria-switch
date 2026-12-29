use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub(crate) struct ShaderStore(Arc<BTreeMap<String, Vec<u8>>>);

impl ShaderStore {
    pub(crate) fn new(stages: impl IntoIterator<Item = (String, Vec<u8>)>) -> Self {
        Self(Arc::new(stages.into_iter().collect()))
    }

    pub(crate) fn get(&self, key: &str) -> Option<&[u8]> {
        self.0.get(key).map(Vec::as_slice)
    }

    #[cfg(target_os = "horizon")]
    pub(crate) fn embedded() -> Self {
        let pack: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/shader_pack.rs"));
        Self::new(pack.iter().map(|(key, bytes)| (key.to_string(), bytes.to_vec())))
    }
}
