use crate::vm::CmdWindow;
use crate::vm::VaractPlan;

#[derive(Default)]
pub(crate) struct TaskinfoFacts {
    pub(crate) sid: u32,
    pub(crate) pc: u32,
    pub(crate) origin: (u32, u32),
    pub(crate) text_line: i64,
    pub(crate) next_voice: i64,
    pub(crate) if_nest: i64,
    pub(crate) gosub_nest: i64,
    pub(crate) loop_nest: i64,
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

pub fn build_varact_plan(names: &[String], windows: &[CmdWindow]) -> VaractPlan {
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

pub(crate) fn flags_get(flags: &[(u8, i64)], slot: u8) -> Option<i64> {
    flags.iter().find(|(s, _)| *s == slot).map(|(_, v)| *v)
}

pub(crate) fn varinfo_no_slot(varinfo_names: &[String]) -> Option<u8> {
    varinfo_slot(varinfo_names, "NO")
}

pub(crate) fn varinfo_slot(varinfo_names: &[String], name: &str) -> Option<u8> {
    varinfo_names.iter().position(|n| n == name).map(|i| i as u8)
}
