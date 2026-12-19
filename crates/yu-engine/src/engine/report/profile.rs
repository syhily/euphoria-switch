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

    pub fn top_commands(&self, limit: usize) -> Vec<(String, u64)> {
        self.vm.as_ref().map(|vm| vm.top_commands(limit)).unwrap_or_default()
    }

    pub fn command_hits(&self) -> &[u64] {
        self.vm.as_ref().map(Vm::command_hits).unwrap_or_default()
    }

    pub fn aot_stats(&self) -> yu_vm::vm::AotStats {
        self.vm.as_ref().map(Vm::aot_stats).unwrap_or_default()
    }

    pub fn set_command_profile_sample(&mut self, sample: u64) {
        if let Some(vm) = self.vm.as_mut() {
            vm.set_command_profile_sample(sample);
        }
    }

    pub fn set_command_profile(&mut self, on: bool) {
        if let Some(vm) = self.vm.as_mut() {
            vm.set_command_profile(on);
        }
    }

    pub fn take_command_hit_deltas(&mut self) -> Vec<(u8, u64)> {
        self.vm
            .as_mut()
            .map(|vm| vm.take_command_hit_deltas())
            .unwrap_or_default()
    }

    pub fn command_name(&self, opcode: u8) -> String {
        self.vm
            .as_ref()
            .map(|vm| vm.command_name(opcode))
            .unwrap_or_else(|| format!("#{opcode}"))
    }

    pub fn current_position(&self) -> Option<(String, u32, String)> {
        self.vm.as_ref().map(|vm| vm.current_position())
    }

    pub fn reset_command_profile(&mut self) {
        if let Some(vm) = self.vm.as_mut() {
            vm.reset_command_profile();
        }
    }

    pub fn take_command_profile(&mut self, limit: usize) -> (Vec<(String, u64, u64)>, u64) {
        self.vm
            .as_mut()
            .map(|vm| vm.take_command_profile(limit))
            .unwrap_or_default()
    }

    pub fn varact_stats(&self) -> [u64; 6] {
        self.vm.as_ref().map(|vm| vm.varact_stats()).unwrap_or([0; 6])
    }

    pub fn translation_stats(&self) -> Option<yu_vm::translation::TranslationStats> {
        self.vm.as_ref().and_then(Vm::translation_stats)
    }

    pub fn translation_counts(&self) -> Option<(usize, usize, usize)> {
        self.vm.as_ref().and_then(Vm::translation_counts)
    }

    pub fn take_varact_sites(&mut self, limit: usize) -> Vec<((u32, u32), u64)> {
        self.vm
            .as_mut()
            .map(|vm| vm.take_varact_sites(limit))
            .unwrap_or_default()
    }

    pub fn script_name(&self, script: u32) -> String {
        self.vm
            .as_ref()
            .map(|vm| vm.script_name(script))
            .unwrap_or_else(|| format!("s{script}"))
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
            .map(|vm| vm.call_task_at_label(task, label))
            .unwrap_or(Ok(false))
    }

    pub fn debug_jump_task(&mut self, task: &str, script_id: u32, pc: u32) -> Result<bool, yu_vm::VmError> {
        self.vm
            .as_mut()
            .map(|vm| vm.debug_jump_task(task, script_id, pc))
            .unwrap_or(Ok(false))
    }

    pub fn script_position(&self, script: u32, pc: u32) -> Option<u32> {
        self.vm.as_ref().and_then(|vm| vm.script_position(script, pc))
    }

    pub fn take_profile_sites(&mut self, limit: usize) -> Vec<(String, u32, u32, u64)> {
        self.vm
            .as_mut()
            .map(|vm| vm.take_profile_sites(limit))
            .unwrap_or_default()
    }

    pub fn task_positions(&self) -> Vec<(String, u32, u32)> {
        self.vm.as_ref().map(|vm| vm.task_positions()).unwrap_or_default()
    }

    pub fn varact_op_stats(&self) -> ([u64; 8], u64) {
        self.vm.as_ref().map(|vm| vm.varact_op_stats()).unwrap_or(([0; 8], 0))
    }
}
