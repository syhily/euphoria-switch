use std::collections::HashSet;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::time::Duration;

use crate::GlyphImage;
use crate::GlyphKey;

const STORE_BUDGET_BYTES: usize = 16 * 1024 * 1024;
const STORE_MAX_ENTRIES: usize = 16_384;
const BUSY_WAIT: Duration = Duration::from_millis(50);

#[derive(Default)]
struct StoreState {
    ready: std::collections::HashMap<GlyphKey, (Arc<GlyphImage>, usize)>,
    pending: HashSet<GlyphKey>,
    order: VecDeque<GlyphKey>,
    bytes: usize,
}

pub struct GlyphStore {
    state: Mutex<StoreState>,
    ready_signal: Condvar,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Claim {
    Ready(Arc<GlyphImage>),
    Busy,
    Claimed,
}

impl GlyphStore {
    #[must_use]
    pub fn shared() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(StoreState::default()),
            ready_signal: Condvar::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, StoreState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[must_use]
    pub fn get(&self, key: &GlyphKey) -> Option<Arc<GlyphImage>> {
        self.lock().ready.get(key).map(|(image, _)| Arc::clone(image))
    }

    pub fn claim(&self, key: &GlyphKey) -> Claim {
        let mut state = self.lock();
        if let Some((image, _)) = state.ready.get(key) {
            return Claim::Ready(Arc::clone(image));
        }
        if state.pending.contains(key) {
            return Claim::Busy;
        }
        state.pending.insert(*key);
        Claim::Claimed
    }

    pub fn complete(&self, key: GlyphKey, image: Arc<GlyphImage>) {
        let mut state = self.lock();
        state.pending.remove(&key);
        if state.ready.contains_key(&key) {
            self.ready_signal.notify_all();
            return;
        }
        let bytes = (image.width as usize) * (image.height as usize) * 4 + 64;
        state.bytes += bytes;
        state.order.push_back(key);
        state.ready.insert(key, (image, bytes));
        while state.bytes > STORE_BUDGET_BYTES || state.ready.len() > STORE_MAX_ENTRIES {
            let Some(victim) = state.order.pop_front() else {
                break;
            };
            if let Some((_, victim_bytes)) = state.ready.remove(&victim) {
                state.bytes = state.bytes.saturating_sub(victim_bytes);
            }
        }
        self.ready_signal.notify_all();
    }

    pub fn abandon(&self, key: &GlyphKey) {
        self.lock().pending.remove(key);
        self.ready_signal.notify_all();
    }

    pub fn wait_busy(&self, key: &GlyphKey) -> Option<Arc<GlyphImage>> {
        let mut state = self.lock();
        let deadline = std::time::Instant::now() + BUSY_WAIT;
        while state.pending.contains(key) && !state.ready.contains_key(key) {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            state = self
                .ready_signal
                .wait_timeout(state, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        state.ready.get(key).map(|(image, _)| Arc::clone(image))
    }

    pub fn clear(&self) {
        let mut state = self.lock();
        state.ready.clear();
        state.pending.clear();
        state.order.clear();
        state.bytes = 0;
        self.ready_signal.notify_all();
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().ready.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
