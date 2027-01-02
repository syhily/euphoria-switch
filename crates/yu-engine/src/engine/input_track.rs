use std::collections::BTreeSet;

use yu_model::input::InputTimeline;

pub(crate) struct InputTrack {
    pub(crate) timeline: InputTimeline,

    pub(crate) held: BTreeSet<String>,

    pub(crate) pressed_for: std::collections::BTreeMap<String, u64>,

    pub(crate) deferred_release: BTreeSet<String>,

    pub(crate) pulses: BTreeSet<String>,

    pub(crate) released_for_next: BTreeSet<String>,

    pub(crate) repressed_for_next: BTreeSet<String>,

    pub(crate) cursor: (i64, i64),
}
