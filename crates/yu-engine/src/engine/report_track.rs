use std::collections::BTreeMap;

use crate::engine::FrameReport;
use crate::engine::options::FrameDiagTotal;

pub(crate) struct ReportTrack {
    pub(crate) frame_diag_totals: BTreeMap<(String, String, String), FrameDiagTotal>,

    pub(crate) last_report: FrameReport,

    pub(crate) last_catch_up: yu_gfx::state::CatchUpStats,
}
