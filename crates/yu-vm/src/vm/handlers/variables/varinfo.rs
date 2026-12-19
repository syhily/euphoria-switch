use crate::vm::CmdWindow;
use crate::vm::VaractPlan;

mod compute;
mod math;
mod query;
mod varact;

pub(crate) fn build_varact_plan(names: &[String], windows: &[CmdWindow]) -> VaractPlan {
    let slot_of = |want: &str| names.iter().position(|n| n == want).map(|i| i as u8);
    let mut plan = VaractPlan {
        type_slot: slot_of("TYPE"),
        init_slot: slot_of("INIT"),
        dimsize_slot: slot_of("DIMSIZE"),
        dimsize_code: 0,
        push_slot: slot_of("PUSH"),
        pop_slot: slot_of("POP"),
        copy_slot: slot_of("COPY"),
        cut_slot: slot_of("CUT"),
        pos_slot: slot_of("POS"),
        length_slot: slot_of("LENGTH"),
        upper_slot: slot_of("UPPER"),
        upper2_slot: slot_of("UPPER2"),
        lower_slot: slot_of("LOWER"),
        lower2_slot: slot_of("LOWER2"),
        hantozen_slot: slot_of("HANTOZEN"),
        zentohan_slot: slot_of("ZENTOHAN"),
        g_slots: Vec::new(),
    };
    if let Some(slot) = plan.dimsize_slot {
        plan.dimsize_code = windows
            .iter()
            .find(|w| w.rec.kind == slot)
            .map(|w| (w.rec.slot >> 8) as u8)
            .unwrap_or(0);
    }
    for (index, name) in names.iter().enumerate() {
        let Ok(slot) = u8::try_from(index) else {
            break;
        };
        let family = if name.starts_with("G_INT") {
            Some(0u8)
        } else if name.starts_with("G_FLT") {
            Some(1u8)
        } else if name.starts_with("G_STR") {
            Some(2u8)
        } else {
            None
        };
        let Some(family) = family else { continue };
        let mask = ["G_INT", "G_FLT", "G_STR"]
            .get(usize::from(family))
            .and_then(|prefix| family_index(name, prefix))
            .filter(|idx| *idx < 4)
            .map(|idx| (family, idx as u8));
        plan.g_slots.push((slot, mask));
    }
    plan
}

pub(crate) fn family_index(name: &str, prefix: &str) -> Option<usize> {
    let rest = name.strip_prefix(prefix)?;
    let n = match rest {
        "" => 1,
        digits => digits.parse::<usize>().ok()?,
    };
    let idx = n.checked_sub(1)?;
    (idx < 16).then_some(idx)
}
