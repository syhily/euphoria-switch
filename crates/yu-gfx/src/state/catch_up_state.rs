use std::collections::BTreeMap;

use crate::layer::LayerId;
use crate::state::cg::ImageResult;

pub(super) struct CatchUpState {
    pub(super) image_results: BTreeMap<LayerId, ImageResult>,

    pub(super) catch_up_cache: std::cell::RefCell<crate::state::catch_up::CatchUpCache>,

    pub(super) catch_up_counters: crate::state::catch_up::CatchUpCounters,

    pub(super) catch_up_reported: std::cell::RefCell<crate::state::catch_up::CatchUpReported>,

    pub(super) catch_up_diags: std::cell::RefCell<std::collections::VecDeque<yu_diag::Diag>>,
}
