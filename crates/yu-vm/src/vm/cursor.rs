use crate::task::TaskView;

pub struct Cursor {
    pub(crate) cur_script: u32,

    pub(crate) cur_pc: u32,

    pub(crate) cur_task: String,

    pub(crate) cur_task_seq: u64,

    pub(crate) task_view: Vec<TaskView>,
}

impl Cursor {
    pub(crate) fn task_view(&self) -> &[TaskView] {
        &self.task_view
    }
}
