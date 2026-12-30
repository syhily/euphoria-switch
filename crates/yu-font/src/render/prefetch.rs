use std::sync::Arc;
use std::sync::mpsc;
use std::thread::JoinHandle;

use crate::CacheLimits;
use crate::FontRenderer;
use crate::FontSource;
use crate::GlyphKey;
use crate::GlyphSheet;
use crate::GlyphStore;
use crate::StylePolicy;
use crate::TextStyle;

pub struct PrefetchJob {
    pub key: GlyphKey,
    pub style: TextStyle,
    pub ch: char,
}

type Inbox = Arc<std::sync::Mutex<mpsc::Receiver<PrefetchJob>>>;

pub struct GlyphPrefetch {
    tx: mpsc::Sender<PrefetchJob>,
    workers: Vec<JoinHandle<()>>,
}

impl GlyphPrefetch {
    #[must_use]
    pub fn spawn(
        bytes: &[Arc<Vec<u8>>],
        fallback: bool,
        store: Arc<GlyphStore>,
        sheet: Option<Arc<GlyphSheet>>,
        workers: usize,
    ) -> Option<Self> {
        if workers == 0 || bytes.is_empty() {
            return None;
        }
        let (tx, rx) = mpsc::channel::<PrefetchJob>();
        let inbox: Inbox = Arc::new(std::sync::Mutex::new(rx));
        let mut handles = Vec::with_capacity(workers);
        for index in 0..workers {
            let inbox = Arc::clone(&inbox);
            let store = Arc::clone(&store);
            let sheet = sheet.clone();
            let font_bytes = bytes.to_vec();
            let spawned = std::thread::Builder::new()
                .name(format!("yu-glyph-prefetch-{index}"))
                .stack_size(1024 * 1024)
                .spawn(move || worker(inbox, store, fallback, sheet, font_bytes));
            match spawned {
                Ok(handle) => handles.push(handle),
                Err(error) => {
                    log::warn!(target: "yu-font", "[prefetch] worker {index} failed to start: {error}");
                    break;
                }
            }
        }
        if handles.is_empty() {
            return None;
        }
        Some(Self { tx, workers: handles })
    }

    pub fn submit(&self, job: PrefetchJob) -> bool {
        self.tx.send(job).is_ok()
    }

    pub fn finish(self) {
        let Self { tx, workers } = self;
        drop(tx);
        for handle in workers {
            let _ = handle.join();
        }
    }
}

fn worker(
    inbox: Inbox,
    store: Arc<GlyphStore>,
    fallback: bool,
    sheet: Option<Arc<GlyphSheet>>,
    bytes: Vec<Arc<Vec<u8>>>,
) {
    let Some(mut renderer) = FontSource::from_embedded_bytes_list(&bytes)
        .ok()
        .map(|source| FontRenderer::new(source, WORKER_CACHE))
    else {
        return;
    };
    renderer.set_fallback(fallback);
    renderer.set_sheet(sheet);
    renderer.set_store(Some(store));
    loop {
        let next = inbox.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).recv();
        let Ok(job) = next else {
            return;
        };
        let _ = renderer.render_glyph(job.ch, &job.style, StylePolicy::Reference);
    }
}

const WORKER_CACHE: CacheLimits = CacheLimits {
    max_entries: 256,
    max_pixels: 1024 * 1024,
};
