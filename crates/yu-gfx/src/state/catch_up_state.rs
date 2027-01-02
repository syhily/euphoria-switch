use std::collections::BTreeMap;
use std::collections::VecDeque;

use rustc_hash::FxHashMap;

use crate::LayerId;
use crate::error;
use crate::state::catch_up::CatchUpStats;
use crate::state::catch_up::FallbackReason;
use crate::state::cg::ImageResult;

pub struct CatchUpState {
    pub(super) image_results: BTreeMap<LayerId, ImageResult>,

    pub(super) catch_up_cache: std::cell::RefCell<crate::state::catch_up::CatchUpCache>,

    pub(super) catch_up_counters: crate::state::catch_up::CatchUpCounters,

    pub(super) catch_up_reported: std::cell::RefCell<CatchUpReported>,

    pub(super) catch_up_diags: std::cell::RefCell<std::collections::VecDeque<yu_diag::Diag>>,
}

const MAX_REPORTED: usize = 64;
#[derive(Default)]
pub(super) struct CatchUpReported {
    pub reasons: FxHashMap<LayerId, Vec<FallbackReason>>,
    pub order: VecDeque<LayerId>,
}

impl CatchUpState {
    pub fn catch_up_stats(&self) -> CatchUpStats {
        self.catch_up_counters.snapshot()
    }
    pub fn reset_catch_up_stats(&self) {
        self.catch_up_counters.reset();
    }
    pub fn note_catch_up_fallback(&self, id: &LayerId, reason: FallbackReason) {
        self.catch_up_counters.bump_fallback(reason);
        {
            let mut reported = self.catch_up_reported.borrow_mut();
            if reported
                .reasons
                .get(id)
                .is_some_and(|reasons| reasons.contains(&reason))
            {
                return;
            }
            if !reported.reasons.contains_key(id) {
                while reported.reasons.len() >= MAX_REPORTED {
                    let Some(oldest) = reported.order.pop_front() else {
                        break;
                    };
                    reported.reasons.remove(&oldest);
                }
                reported.order.push_back(id.clone());
            }
            reported.reasons.entry(id.clone()).or_default().push(reason);
        }
        self.catch_up_diags.borrow_mut().push_back(
            error::recoverable(
                error::code::CATCH_UP_FALLBACK,
                format!(
                    "command-time pixels of `{}` fall back to the unprocessed texture: {}",
                    id.display(),
                    reason.name()
                ),
            )
            .at_data(id.as_bytes().to_vec(), 0),
        );
    }
}
