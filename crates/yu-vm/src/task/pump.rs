use std::time::Instant;

use crate::task::ChainReport;
use crate::task::Effect;
use crate::task::ProgramExit;
use crate::task::PumpCtx;
use crate::task::StepOutcome;
use crate::task::TaskExecutor;
use crate::task::TaskNode;
use crate::task::view_of;
pub(super) fn pump_node(
    exec: &mut dyn TaskExecutor,
    nodes: &mut Vec<TaskNode>,
    seq: u64,
    ctx: &mut PumpCtx,
    report: &mut ChainReport,
) {
    let cap = ctx.cap;
    let mut pumped = 0usize;
    let mut finished = false;

    let mut cur_index: Option<usize> = None;

    if ctx.view_dirty {
        exec.sync_task_view(view_of(nodes, &ctx.pending));
        ctx.view_dirty = false;
    }
    loop {
        if let Some(cap) = cap {
            if pumped >= cap {
                break;
            }
        }

        let cur = match cur_index {
            Some(index) if nodes.get(index).is_some_and(|node| node.seq == seq) => index,
            _ => {
                let Some(index) = nodes.iter().position(|n| n.seq == seq) else {
                    break;
                };
                cur_index = Some(index);
                index
            }
        };
        let budget = cap.map_or(usize::MAX, |c| c.saturating_sub(pumped));
        let start = report.profile.as_ref().map(|_| Instant::now());
        let (ran, out) = exec.step_burst(&mut nodes[cur], budget);
        if let (Some(p), Some(start)) = (&mut report.profile, start) {
            p.execution += start.elapsed();
            p.bursts += 1;
        }
        let mut chain_changed = false;
        for effect in exec.drain_effects() {
            match effect {
                Effect::RequestExtraFrame => ctx.extra = true,
                Effect::SpawnTask(seed) => {
                    if let Some(n) = nodes.iter_mut().find(|n| n.id == seed.id) {
                        n.reconfigure(seed);
                    } else if let Some(n) = ctx.pending.iter_mut().find(|n| n.id == seed.id) {
                        n.reconfigure(seed);
                    } else {
                        let s = ctx.next_seq;
                        ctx.next_seq = ctx.next_seq.wrapping_add(1);
                        ctx.pending.push(TaskNode::from_seed(seed, s));
                    }
                    chain_changed = true;
                }
                Effect::SetEnabled(id, on) => {
                    if let Some(n) = nodes.iter_mut().find(|n| n.id == id) {
                        n.enabled = on;
                    } else if let Some(n) = ctx.pending.iter_mut().find(|n| n.id == id) {
                        n.enabled = on;
                    }

                    chain_changed = true;
                }
                Effect::SetActive(id, on) => {
                    if let Some(n) = nodes.iter_mut().find(|n| n.id == id) {
                        n.active = on;
                    } else if let Some(n) = ctx.pending.iter_mut().find(|n| n.id == id) {
                        n.active = on;
                    }
                    chain_changed = true;
                }
                Effect::FinishTask(id) => {
                    if let Some(pos) = nodes.iter().position(|n| n.id == id && !n.finished) {
                        let removed = nodes.remove(pos);
                        exec.task_removed(&id);
                        if removed.seq == seq {
                            finished = true;
                        }
                    } else if let Some(pos) = ctx.pending.iter().position(|n| n.id == id) {
                        ctx.pending.remove(pos);
                        exec.task_removed(&id);
                    }
                    chain_changed = true;
                }
            }
        }
        if chain_changed {
            cur_index = None;

            exec.sync_task_view(view_of(nodes, &ctx.pending));
            ctx.view_dirty = false;
        }
        if finished {
            pumped += ran.saturating_sub(1);
            break;
        }

        let node_now = |nodes: &[TaskNode]| {
            if chain_changed {
                nodes.iter().position(|n| n.seq == seq)
            } else {
                Some(cur)
            }
        };
        match out {
            Ok(StepOutcome::Continue) => {
                pumped += ran;
                if chain_changed && nodes.iter().position(|n| n.seq == seq).is_none() {
                    break;
                }
            }
            Ok(StepOutcome::Yield | StepOutcome::TextYield) => {
                let Some(cur) = node_now(nodes) else {
                    break;
                };
                pumped += ran;
                nodes[cur].steps += 1;
                if matches!(out, Ok(StepOutcome::TextYield)) {
                    nodes[cur].text_rest = true;
                }
                break;
            }
            Ok(StepOutcome::Finish) => {
                let Some(cur) = node_now(nodes) else {
                    break;
                };
                pumped += ran;
                nodes[cur].finished = true;
                nodes[cur].steps += 1;

                ctx.view_dirty = true;
                break;
            }
            Ok(StepOutcome::ExitProgram { restart }) => {
                let Some(cur) = node_now(nodes) else {
                    break;
                };

                pumped += ran;
                nodes[cur].finished = true;
                nodes[cur].steps += 1;
                ctx.program_exit = Some(ProgramExit { restart });
                ctx.view_dirty = true;
                break;
            }
            Err(e) => {
                let Some(cur) = node_now(nodes) else {
                    break;
                };
                pumped += ran.saturating_sub(1);

                let (id, script_id, pc, main) = (
                    nodes[cur].id.clone(),
                    nodes[cur].script_id,
                    nodes[cur].pc,
                    nodes[cur].main,
                );
                report.errors.push(format!("task {id} s{script_id} pc{pc}: {e}"));
                if main {
                    report.main_finished = true;
                }
                nodes[cur].finished = true;
                nodes[cur].steps += 1;
                ctx.view_dirty = true;
                break;
            }
        }
    }
    if finished {
        if let Some(cur) = nodes.iter().position(|n| n.seq == seq) {
            nodes[cur].finished = true;
        }
    }
    report.commands_pumped += pumped as u64;
}
