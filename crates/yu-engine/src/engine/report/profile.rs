use yu_vm::Vm;

use crate::engine::Engine;

impl Engine {
    pub fn save_snapshot(&self) -> Option<yu_save::SaveSnapshot> {
        self.save_host.as_ref().map(|host| {
            host.state()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .snapshot()
        })
    }

    pub fn command_hits(&self) -> Option<&[u64]> {
        self.vm.as_ref().map(Vm::command_hits)
    }

    pub fn aot_stats(&self) -> yu_vm::vm::AotStats {
        self.vm.as_ref().map_or_default(Vm::aot_stats)
    }

    pub fn current_position(&self) -> Option<(String, u32, String)> {
        self.vm.as_ref().map(|vm| vm.current_position())
    }

    pub fn translation_stats(&self) -> Option<yu_vm::translation::TranslationStats> {
        self.vm.as_ref().and_then(Vm::translation_stats)
    }

    pub fn translation_counts(&self) -> Option<(usize, usize, usize)> {
        self.vm.as_ref().and_then(Vm::translation_counts)
    }

    pub fn script_name(&self, script: u32) -> String {
        self.vm
            .as_ref()
            .map_or_else(|| format!("s{script}"), |vm| vm.script_name(script))
    }

    pub fn script_running(&self, script_file: &str) -> bool {
        let Some(vm) = self.vm.as_ref() else {
            return false;
        };
        let script_file = script_file.to_ascii_lowercase();
        vm.task_positions().iter().any(|(_, script, _)| {
            vm.script_name(*script)
                .replace('\\', "/")
                .to_ascii_lowercase()
                .ends_with(&script_file)
        })
    }

    pub fn call_task_at_label(&mut self, task: &str, label: &[u8]) -> Result<bool, yu_vm::VmError> {
        self.vm
            .as_mut()
            .map_or(Ok(false), |vm| vm.call_task_at_label(task, label))
    }

    pub fn debug_jump_task(&mut self, task: &str, script_id: u32, pc: u32) -> Result<bool, yu_vm::VmError> {
        self.vm
            .as_mut()
            .map_or(Ok(false), |vm| vm.debug_jump_task(task, script_id, pc))
    }

    pub fn script_position(&self, script: u32, pc: u32) -> Option<u32> {
        self.vm.as_ref().and_then(|vm| vm.script_position(script, pc))
    }

    pub fn task_positions(&self) -> Vec<(String, u32, u32)> {
        self.vm.as_ref().map_or_default(|vm| vm.task_positions())
    }
}
