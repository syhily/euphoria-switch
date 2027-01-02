pub(crate) struct LifecycleState {
    pub(crate) main_finished: bool,

    pub(crate) restart_requested: bool,

    pub(crate) exited: bool,

    pub(crate) suspended: bool,
}
