mod pass;
use yu_diag::Diag;

use crate::wgpu::WgpuRenderer;
use crate::wgpu::passes;
impl WgpuRenderer {
    pub(crate) fn encode_passes(
        &mut self,
        plan: &passes::FramePlan,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<u64, Diag> {
        let mut draw_calls = 0u64;
        for pass in &plan.passes {
            draw_calls += self.encode_planned_pass(plan, pass, encoder)?;
        }
        Ok(draw_calls)
    }
}
