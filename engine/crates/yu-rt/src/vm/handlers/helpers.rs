use super::*;

pub(crate) fn sp_trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("YU_SP_TRACE").is_some())
}

impl Vm {
    pub(super) fn named_command_values<'a>(
        &mut self,
        st: &mut ExecState,
        cmd: &'a Cmd,
    ) -> Result<smallvec::SmallVec<[(u8, &'a str, Value); 8]>, VmError> {
        let names: &[String] = &cmd.param_names;
        let mut out = smallvec::SmallVec::new();
        for w in &cmd.windows {
            if w.rec.length == 0 {
                continue;
            }
            let name = names
                .get(usize::from(w.rec.kind))
                .map(String::as_str)
                .unwrap_or("");

            let value = self.eval_window(st, w)?;
            out.push((w.rec.kind, name, value));
        }
        Ok(out)
    }

    pub(super) fn emit_domain_from_values(
        &mut self,
        name: &str,
        domain: Domain,
        vals: smallvec::SmallVec<[(u8, &str, Value); 8]>,
    ) {
        let args = vals
            .into_iter()
            .map(|(slot, _, value)| ArgValue::new(slot, value))
            .collect();
        self.emit_domain(domain, name.to_string(), args);
    }
}

#[derive(Default)]
pub(super) struct TaskinfoFacts {
    pub(super) sid: u32,
    pub(super) pc: u32,
    pub(super) origin: (u32, u32),
    pub(super) text_line: i64,
    pub(super) next_voice: i64,
    pub(super) if_nest: i64,
    pub(super) gosub_nest: i64,
    pub(super) loop_nest: i64,
}

pub(super) fn family_index(name: &str, prefix: &str) -> Option<usize> {
    let rest = name.strip_prefix(prefix)?;
    let n = match rest {
        "" => 1,
        digits => digits.parse::<usize>().ok()?,
    };
    let idx = n.checked_sub(1)?;
    (idx < 16).then_some(idx)
}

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

pub(super) fn flags_get(flags: &[(u8, i64)], slot: u8) -> Option<i64> {
    flags.iter().find(|(s, _)| *s == slot).map(|(_, v)| *v)
}

pub(super) fn array_needle(
    varinfo_names: &[String],
    vm: &mut Vm,
    cmd: &Cmd,
    st: &ExecState,
    set: VarRef,
) -> Result<Option<Value>, VmError> {
    let ty = vm.store.shape(set).map(|s| s.0);
    let want = match ty {
        Some(ElemType::Str) => "STR",
        Some(ElemType::Float) => "FLT",
        Some(ElemType::Int) => "INT",
        None => return Ok(None),
    };
    let Some(slot) = varinfo_names
        .iter()
        .position(|n| n == want)
        .map(|i| i as u8)
    else {
        return Ok(None);
    };
    for w in &cmd.windows {
        if w.rec.length == 0 || w.rec.kind != slot {
            continue;
        }
        return Ok(Some(vm.eval_window(st, w)?));
    }
    let _ = cmd;
    Ok(None)
}

pub(super) fn varinfo_no_slot(varinfo_names: &[String]) -> Option<u8> {
    varinfo_slot(varinfo_names, "NO")
}

pub(super) fn varinfo_slot(varinfo_names: &[String], name: &str) -> Option<u8> {
    varinfo_names
        .iter()
        .position(|n| n == name)
        .map(|i| i as u8)
}

pub(super) fn str_less_ci(a: &[u8], b: &[u8]) -> bool {
    a.iter()
        .map(u8::to_ascii_lowercase)
        .cmp(b.iter().map(u8::to_ascii_lowercase))
        .is_lt()
}

pub(crate) fn windows_error(cmd: &Cmd, detail: &str) -> yu_log::Diag {
    diag::fatal(
        code::rt::CMD_WINDOWS,
        Boundary::Script,
        format!(
            "{}: {detail} (actually got {} windows)",
            cmd.name,
            cmd.windows.len()
        ),
    )
}

pub(crate) fn checked_param_index(
    n: usize,
    opcode: u8,
    slot: u8,
    vm: &crate::vm::Vm,
    command: &str,
) -> Result<usize, VmError> {
    if (1..=16).contains(&n) {
        return Ok(n - 1);
    }
    let pname = vm.param_name(opcode, slot).unwrap_or_default();

    param_slot_index(&pname, slot, command)
}

pub(crate) fn param_slot_index(name: &str, slot: u8, command: &str) -> Result<usize, VmError> {
    let n = param_index_of(name).unwrap_or(1);
    if !(1..=16).contains(&n) {
        return Err(diag::fatal(
            code::rt::CMD_WINDOWS,
            Boundary::Script,
            format!(
                "{command} argument `{name}` (slot {slot}) number {n} outside 1..16 (project ysc table anomaly; DIV-RT-034)"
            ),
        )
        .into());
    }
    Ok(n - 1)
}

pub(crate) fn param_index_of(name: &str) -> Option<usize> {
    let digits: String = name
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    if digits.is_empty() {
        Some(1)
    } else {
        digits.parse().ok()
    }
}

pub(super) fn compose_window_arg(comp: u16, value: Value) -> (Value, bool) {
    let value = if comp == 2 {
        match value {
            Value::Int(n) => Value::Int(n.wrapping_neg()),
            Value::Float(f) => Value::Float(-f),
            other => other,
        }
    } else {
        value
    };
    (value, matches!(comp, 1 | 2))
}

#[cfg(test)]
pub(super) fn has_image_extension(key: &[u8]) -> bool {
    has_image_extension_with(key, yu_format::Codec::Cp932)
}

pub(super) fn has_image_extension_with(key: &[u8], codec: yu_format::Codec) -> bool {
    let mut start = 0;
    let mut i = 0;
    while i < key.len() {
        let step = codec.char_len_at(key, i);
        if step == 1 && (key[i] == b'/' || key[i] == b'\\') {
            start = i + 1;
        }
        i += step;
    }
    let name = &key[start..];
    match name.iter().rposition(|&b| b == b'.') {
        Some(0) | None => false,
        Some(_) => true,
    }
}

#[allow(dead_code)]
pub(super) fn coerce_param(name: &str, v: Value) -> Value {
    if name.starts_with("PFLT") || name.starts_with("RFLT") {
        Value::Float(v.as_f64().unwrap_or(0.0))
    } else if name.starts_with("PSTR") || name.starts_with("RSTR") {
        match v {
            Value::Str(_) => v,
            other => Value::Str(other.to_event_repr().into_bytes()),
        }
    } else if name.starts_with("PINT") || name.starts_with("RINT") {
        Value::Int(
            v.as_int()
                .unwrap_or_else(|| v.as_f64().unwrap_or(0.0) as i64),
        )
    } else {
        v
    }
}

pub(super) fn compound(code: u8, cur: &Value, rhs: &Value) -> Result<Value, yu_log::Diag> {
    // An INT target always meets the truncated int64 right-hand side (the type-2 evaluator
    // `0x41d8c0` converts before the 0x7e09f8 operator functions run).
    let converted;
    let rhs = match (cur, rhs) {
        (Value::Int(_), Value::Float(f)) => {
            converted = Value::Int(crate::value::trunc_f64_to_i64(*f));
            &converted
        }
        _ => rhs,
    };
    Ok(match code {
        0 => rhs.clone(),
        1 => cur.add(rhs)?,
        2 => cur.sub(rhs)?,
        3 => cur.mul(rhs)?,
        4 | 5 => compound_div_rem(code, cur, rhs)?,
        6 | 7 | 8 => compound_bitwise(code, cur, rhs)?,
        other => {
            return Err(diag::fatal(
                code::rt::CMD_SLOT,
                Boundary::Script,
                format!("LET compound-assign code {other} exceeds the corpus-observed range 0..8"),
            ));
        }
    })
}

/// LET `x /= r` (`0x41f90c`), `x %= r` (`0x41f978`) and the FLT forms (`0x41fc08`, `0x41fc68`):
/// a zero right-hand side leaves the variable untouched. A FLT target divides as IEEE doubles
/// (x87 control word 0x027F), but `%=` takes the int64 remainder of both operands truncated toward
/// zero. A divisor that truncates to zero (`0.1 %= 0.2`) raises #DE in the engine; the port keeps the value.
fn compound_div_rem(code: u8, cur: &Value, rhs: &Value) -> Result<Value, yu_log::Diag> {
    match (cur, rhs) {
        (Value::Int(c), Value::Int(r)) => {
            if *r == 0 {
                Ok(cur.clone())
            } else if code == 4 {
                Ok(Value::Int(c.wrapping_div(*r)))
            } else {
                Ok(Value::Int(c.wrapping_rem(*r)))
            }
        }
        (Value::Float(c), other) => {
            let Some(r) = other.as_f64() else {
                return if code == 4 {
                    cur.div(other)
                } else {
                    cur.rem(other)
                };
            };
            if r == 0.0 {
                return Ok(cur.clone());
            }
            if code == 4 {
                Ok(Value::Float(c / r))
            } else {
                let (a, b) = (
                    crate::value::trunc_f64_to_i64(*c),
                    crate::value::trunc_f64_to_i64(r),
                );
                // A divisor that truncates to zero reaches `idiv` in the engine (#DE at 0x4606c9);
                // the port keeps the value as it does for `%= 0`.
                if b == 0 {
                    return Ok(cur.clone());
                }
                Ok(Value::Float(a.wrapping_rem(b) as f64))
            }
        }
        _ if code == 4 => cur.div(rhs),
        _ => cur.rem(rhs),
    }
}

/// LET `&=` (`0x41fd24`), `|=` (`0x41fdc8`), `^=` (`0x41fe6c`) on a FLT target: like `%=`, the
/// int64 operation on both operands truncated toward zero, stored back as a double.
fn compound_bitwise(code: u8, cur: &Value, rhs: &Value) -> Result<Value, yu_log::Diag> {
    if let Value::Float(c) = cur {
        if let Some(r) = rhs.as_f64() {
            let (a, b) = (
                crate::value::trunc_f64_to_i64(*c),
                crate::value::trunc_f64_to_i64(r),
            );
            let v = match code {
                6 => a & b,
                7 => a | b,
                _ => a ^ b,
            };
            return Ok(Value::Float(v as f64));
        }
    }
    match code {
        6 => cur.bitand(rhs),
        7 => cur.bitor(rhs),
        _ => cur.bitxor(rhs),
    }
}

pub(super) fn target_var(w: &CmdWindow) -> Result<VarRef, yu_log::Diag> {
    let decoded;
    let instrs: &[crate::expr::RawInstr] = match &w.instrs {
        Some(instrs) => instrs,
        None => {
            decoded = crate::expr::decode(&w.payload)?;
            &decoded
        }
    };
    let first = instrs
        .iter()
        .find(|i| matches!(i.op, 0x48 | 0x56 | 0x76))
        .ok_or_else(|| {
            diag::fatal(
                code::rt::EXPR_MALFORMED,
                Boundary::Script,
                "the declare window has no variable reference",
            )
        })?;
    if first.payload.len() != 3 {
        return Err(diag::fatal(
            code::rt::EXPR_MALFORMED,
            Boundary::Script,
            "the variable reference payload is not 3 bytes",
        ));
    }
    Ok(VarRef::new(
        VarSpace::from_prefix(first.payload[0]),
        u16::from_le_bytes([first.payload[1], first.payload[2]]),
    ))
}

pub fn str_char_count_with(codec: yu_format::Codec, bytes: &[u8]) -> usize {
    let mut i = 0;
    let mut n = 0;
    while i < bytes.len() {
        i += codec.char_len_at(bytes, i);
        n += 1;
    }
    n
}

pub(super) fn copy_chars(bytes: &[u8], pos: usize, len: usize, codec: yu_format::Codec) -> Vec<u8> {
    let n = str_char_count_with(codec, bytes);
    let start = pos.saturating_sub(1).min(n);
    slice_chars_with(codec, bytes, start, start + len)
}

pub(super) fn cut_chars(bytes: &[u8], pos: usize, len: usize, codec: yu_format::Codec) -> Vec<u8> {
    let n = str_char_count_with(codec, bytes);
    let start = pos.saturating_sub(1).min(n);
    let end = (start + len).min(n);
    let mut out = slice_chars_with(codec, bytes, 0, start);
    out.extend_from_slice(&slice_chars_with(codec, bytes, end, n));
    out
}

pub(super) fn slice_chars_with(
    codec: yu_format::Codec,
    bytes: &[u8],
    start: usize,
    end: usize,
) -> Vec<u8> {
    if start >= end {
        return Vec::new();
    }
    let mut spans = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let step = codec.char_len_at(bytes, i);
        spans.push((i, i + step));
        i += step;
    }
    let start = start.min(spans.len());
    let end = end.min(spans.len());
    if start >= end {
        return Vec::new();
    }
    bytes[spans[start].0..spans[end - 1].1].to_vec()
}

pub(super) fn ascii_case(bytes: &[u8], upper: bool, codec: yu_format::Codec) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let step = codec.char_len_at(bytes, i);
        if step == 2 {
            out.extend_from_slice(&bytes[i..i + step]);
            i += step;
            continue;
        }
        out.push(if upper {
            bytes[i].to_ascii_uppercase()
        } else {
            bytes[i].to_ascii_lowercase()
        });
        i += 1;
    }
    out
}

pub(super) fn fullwidth_case(bytes: &[u8], upper: bool, codec: yu_format::Codec) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if codec == yu_format::Codec::Cp932 && i + 1 < bytes.len() && bytes[i] == 0x82 {
            let t = bytes[i + 1];
            let mapped = if upper && (0x81..=0x9a).contains(&t) {
                Some(0x82u8)
            } else if !upper && (0x60..=0x79).contains(&t) {
                Some(0x81u8)
            } else {
                None
            };
            if let Some(marker) = mapped {
                let tt = if marker == 0x82 {
                    0x60 + (t - 0x81)
                } else {
                    0x81 + (t - 0x60)
                };
                out.push(0x82);
                out.push(tt);
                i += 2;
                continue;
            }
        }
        let step = codec.char_len_at(bytes, i);
        if step == 2 {
            out.extend_from_slice(&bytes[i..i + step]);
            i += step;
            continue;
        }
        let b = bytes[i];
        out.push(if upper {
            b.to_ascii_uppercase()
        } else {
            b.to_ascii_lowercase()
        });
        i += 1;
    }
    out
}

pub(super) fn into_str_bytes(v: Value) -> Result<Vec<u8>, yu_log::Diag> {
    match v {
        Value::Str(bytes) => Ok(bytes),
        other => match other.cast_to_str()? {
            Value::Str(bytes) => Ok(bytes),
            _ => Ok(Vec::new()),
        },
    }
}

pub(super) fn button_family_rest(name: &str) -> Option<&str> {
    let rest = name
        .strip_prefix("_KEY_")
        .or_else(|| name.strip_prefix("_MOUSE_"))?;
    let excluded = matches!(rest, "LAST" | "X" | "Y")
        || rest
            .strip_suffix(['0', '1', '2', '3'])
            .map(|base| matches!(base, "X" | "Y"))
            .unwrap_or(false)
        || rest
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(true);
    (!excluded).then_some(rest)
}

pub(super) fn cp932_lossy(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut s = String::with_capacity(bytes.len());
    for &b in bytes {
        if (0x20..0x7f).contains(&b) {
            s.push(b as char);
        } else {
            let _ = write!(s, "\\x{b:02x}");
        }
    }
    s
}

pub(super) fn flat_indices(dims: &[usize], flat: usize) -> Vec<i64> {
    if dims.is_empty() {
        return Vec::new();
    }
    let mut idx = vec![0i64; dims.len()];
    let mut rest = flat;
    for k in (0..dims.len()).rev() {
        let dim = dims[k].max(1);
        idx[k] = (rest % dim) as i64;
        rest /= dim;
    }
    idx
}

pub(super) fn parse_csv_cells(bytes: &[u8], codec: yu_format::Codec) -> Vec<Vec<u8>> {
    parse_csv_cells_lined(bytes, codec)
        .into_iter()
        .map(|(_, cell)| cell)
        .collect()
}

pub(super) fn parse_csv_cells_lined(bytes: &[u8], codec: yu_format::Codec) -> Vec<(u32, Vec<u8>)> {
    let mut buf = Vec::with_capacity(bytes.len() + 2);
    buf.extend_from_slice(bytes);
    buf.extend_from_slice(b"\r\n");
    let mut cells = Vec::new();
    let mut pos = 0usize;
    let mut field_start = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut seen_nonspace = false;
    let mut empty = true;
    let mut saw_comma = false;
    let mut line = 1u32;
    while pos < buf.len() {
        let ch = buf[pos];
        if ch == b',' && !in_double && !in_single {
            cells.push((line, buf[field_start..pos].to_vec()));
            pos += 1;
            field_start = pos;
            seen_nonspace = false;
            empty = false;
            saw_comma = true;
            continue;
        }
        if ch == b'\r' || ch == b'\n' {
            let advance = if ch == b'\r' && buf.get(pos + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
            if saw_comma {
                cells.push((line, buf[field_start..pos].to_vec()));
            } else if empty {
                cells.push((line, Vec::new()));
            }
            pos += advance;
            field_start = pos;
            in_double = false;

            seen_nonspace = false;
            empty = true;
            saw_comma = false;
            line += 1;
            continue;
        }
        if ch == b'"' {
            in_double = !in_double;
            pos += 1;
            continue;
        }
        if ch == b'\'' {
            in_single = !in_single;
            pos += 1;
            continue;
        }
        if !in_double && !in_single && !seen_nonspace && (ch == b' ' || ch == b'\t') {
            pos += 1;
            field_start = pos;
            continue;
        }
        pos += codec.char_len_at(&buf, pos);
        seen_nonspace = true;
        empty = false;
    }
    cells
}

pub(super) fn count_csv_cells_0466(
    bytes: &[u8],
    codec: yu_format::Codec,
    line: Option<i64>,
) -> usize {
    let target = line.filter(|n| *n > 0);
    let mut count = 0usize;
    let mut pos = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut seen = false;
    let mut cur = 1i64;
    let hit = |ln: i64| target.is_none_or(|t| t == ln);
    while pos < bytes.len() {
        let ch = bytes[pos];
        if ch == b',' && !in_double && !in_single {
            if hit(cur) {
                count += 1;
            }
            pos += 1;
            seen = true;
            continue;
        }
        if ch == b'\r' || ch == b'\n' {
            let advance = if ch == b'\r' && bytes.get(pos + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
            if seen && hit(cur) {
                count += 1;
            }
            pos += advance;
            in_double = false;

            seen = false;
            cur += 1;
            continue;
        }
        if ch == b'"' {
            in_double = !in_double;
            pos += 1;
            continue;
        }
        if ch == b'\'' {
            in_single = !in_single;
            pos += 1;
            continue;
        }
        if !in_double && !in_single && !seen && (ch == b' ' || ch == b'\t') {
            pos += 1;
            continue;
        }
        pos += codec.char_len_at(bytes, pos);
        seen = true;
    }
    if seen && hit(cur) {
        count += 1;
    }
    count
}

pub(super) fn csv_line_count_0466(bytes: &[u8]) -> usize {
    let mut lines = 1usize;
    let mut pos = 0usize;
    while pos < bytes.len() {
        match bytes[pos] {
            b'\r' => {
                pos += if bytes.get(pos + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                lines += 1;
            }
            b'\n' => {
                pos += 1;
                lines += 1;
            }
            _ => pos += 1,
        }
    }
    lines
}

pub(super) fn count_csv_cells(bytes: &[u8], codec: yu_format::Codec) -> usize {
    let mut count = 0usize;
    let mut pos = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut seen = false;
    while pos < bytes.len() {
        let ch = bytes[pos];
        if ch == b',' && !in_double && !in_single {
            count += 1;
            pos += 1;
            seen = true;
            continue;
        }
        if ch == b'\r' || ch == b'\n' {
            let advance = if ch == b'\r' && bytes.get(pos + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
            if seen {
                count += 1;
            }
            pos += advance;
            in_double = false;

            seen = false;
            continue;
        }
        if ch == b'"' {
            in_double = !in_double;
            pos += 1;
            continue;
        }
        if ch == b'\'' {
            in_single = !in_single;
            pos += 1;
            continue;
        }
        if !in_double && !in_single && !seen && (ch == b' ' || ch == b'\t') {
            pos += 1;
            continue;
        }
        pos += codec.char_len_at(bytes, pos);
        seen = true;
    }
    count
}

pub(super) fn domain_of(name: &str) -> Domain {
    if name.starts_with("CG") {
        Domain::Graphics
    } else if name.starts_with("SOUND")
        || name == "CDDA"
        || name == "MIDI"
        || name == "MIDIEND"
        || name == "MIDIINFO"
    {
        Domain::Sound
    } else if name == "SAVE" || name == "LOAD" || name.starts_with("SAVEINFO") || name == "SAVEEND"
    {
        Domain::Save
    } else if name.starts_with("FILE") {
        Domain::File
    } else if name.starts_with("MENU") {
        Domain::Menu
    } else if name.starts_with("WINDOW") {
        Domain::Window
    } else if name.starts_with("MOVIE") {
        Domain::Movie
    } else if name.starts_with("FLASH") {
        Domain::Flash
    } else if name.starts_with("EMOTE") {
        Domain::Emote
    } else if name.starts_with("SYSTEM") || name == "INPUT" || name == "MOUSE" {
        Domain::System
    } else if name.starts_with("FONT") {
        Domain::Graphics
    } else {
        Domain::Other
    }
}

pub(super) fn math3d_project(
    lno: i64,
    lbg: i64,
    parent: i64,
    wsx: f64,
    wsy: f64,
    tip: i64,
    pos_scale: f64,
    f: &dyn Fn(i64) -> f64,
) -> (f64, f64, f64, f64) {
    let cam_x = f(3) * pos_scale + f(28);
    let cam_y = f(4) * pos_scale + f(29);
    let cam_z = f(5) + f(30);
    let def_z = f(27);
    let mx = f(20) / 100.0;
    let my = f(21) / 100.0;
    if tip != 0 {
        let x = f(13) * pos_scale - f(18) * f(16) / 100.0;
        let y = f(14) * pos_scale - f(19) * f(17) / 100.0;
        return (x, y, f(16), f(17));
    }

    let z_bg = ((cam_z + def_z - f(8)) / 100.0).exp2();
    let mut z_layer = ((cam_z + def_z - f(15)) / 100.0).exp2();
    let mut x = ((f(6) - f(9)) - cam_x * mx) * z_bg + f(11) * mx + wsx * 0.5;
    let mut y = f(12) * my + wsy * 0.5 + ((f(7) - f(10)) - cam_y * my) * z_bg;
    if lno != lbg {
        let bx = f(9) * z_bg + x;
        let by = y + f(10) * z_bg;
        if parent == 0 {
            x = bx + (f(13) * pos_scale * mx - f(18)) * z_layer;
            y = by + (f(14) * pos_scale * my - f(19)) * z_layer;
        } else {
            z_layer = ((cam_z + def_z - f(24)) / 100.0).exp2();
            x = bx + (((f(13) + f(22)) * pos_scale * mx - f(18)) - f(25)) * z_layer;
            y = by + (((f(14) + f(23)) * pos_scale * my - f(19)) - f(26)) * z_layer;
        }
    }
    x += f(18) * (100.0 - f(16)) * z_layer / 100.0;
    y += f(19) * (100.0 - f(17)) * z_layer / 100.0;
    (x, y, f(16) * z_layer, f(17) * z_layer)
}

#[cfg(test)]
mod window_ops_tests {
    use super::compose_window_arg;
    use crate::test_evidence::{get, int, rows};
    use crate::value::Value;

    /// `ea_sequence_vectors.json` `cg_alpha_operator_matrix` (real `CG` handler, live A = 200,
    /// rhs 30, operator = record byte 3): `=` → 30, `+=` → 230, `-=` → 170 pending alpha; `*=`
    /// → 6000 clamped to 256 and `/=` → 6 go through `0x426f14` on the live value. `ArgValue`
    /// carries the operator so the graphics host can apply it before the normal pending-alpha clamp.
    #[test]
    fn cg_compound_operator_matrix_matches_0474() {
        let evidence = rows(include_str!(
            "../../../../../../reverse/evidence/ea_sequence_vectors.flat.tsv"
        ));
        let live = int(get(&evidence, "cg_alpha_operator_matrix.live_a"));
        let rhs = int(get(&evidence, "cg_alpha_operator_matrix.rhs"));
        let mut checked = 0;
        for i in 0.. {
            let base = format!("cg_alpha_operator_matrix.operators.{i}");
            if !evidence
                .iter()
                .any(|(p, _)| p == &format!("{base}.operator"))
            {
                break;
            }
            let op = int(get(&evidence, &format!("{base}.operator")));
            let expected = int(get(&evidence, &format!("{base}.pending_a")));
            assert_eq!(int(get(&evidence, &format!("{base}.flag"))), 1);
            match op {
                0..=2 => {
                    let (value, offset) = compose_window_arg(op as u16, Value::Int(rhs));
                    // `Layer::set_pending_alpha(value, relative)` with live alpha `live`.
                    let applied = if offset {
                        live + value.as_int().unwrap()
                    } else {
                        value.as_int().unwrap()
                    };
                    assert_eq!(applied.clamp(0, 256), expected, "operator {op}");
                }
                3 | 4 => {
                    let applied = if op == 3 {
                        live.wrapping_mul(rhs)
                    } else if rhs == 0 {
                        live
                    } else {
                        live.wrapping_div(rhs)
                    };
                    assert_eq!(applied.clamp(0, 256), expected, "operator {op}");
                }
                other => panic!("unexpected operator {other}"),
            }
            checked += 1;
        }
        assert_eq!(checked, 5);
    }

    #[test]
    fn plus_and_minus_operators_are_distinct() {
        assert_eq!(
            compose_window_arg(1, Value::Int(8)),
            (Value::Int(8), true),
            "+= is a positive increment"
        );
        assert_eq!(
            compose_window_arg(2, Value::Int(8)),
            (Value::Int(-8), true),
            "-= must negate"
        );
        assert_eq!(
            compose_window_arg(2, Value::Float(2.5)),
            (Value::Float(-2.5), true),
            "-= negates floats the same way"
        );
        assert_eq!(
            compose_window_arg(0, Value::Int(256)),
            (Value::Int(256), false),
            "plain assignment sets no increment flag"
        );
    }
}

#[cfg(test)]
mod image_extension_tests {
    use super::has_image_extension;

    #[test]
    fn cp932_trail_backslash_is_not_a_path_separator() {
        assert!(has_image_extension(b"cg/\x83\x5c.png"));
        assert!(has_image_extension(b"cg\\\x83\x5c.png"));
        assert!(!has_image_extension(b"cg/\x83\x5c"));
    }

    #[test]
    fn leading_dot_is_not_an_extension() {
        assert!(!has_image_extension(b"cg/.hidden"));
        assert!(has_image_extension(b"cg/a.png"));
        assert!(!has_image_extension(b"cg/a"));
    }

    #[test]
    fn trail_backslash_never_splits_last_component() {
        for lead in (0x81u8..=0x9f).chain(0xe0..=0xfc) {
            let mut key = b"cg/".to_vec();
            key.push(lead);
            key.push(0x5c);
            assert!(!has_image_extension(&key), "lead={lead:#04x}");
            key.extend_from_slice(b".png");
            assert!(has_image_extension(&key), "lead={lead:#04x}");
        }
    }
}

#[cfg(test)]
mod csv_parse_tests {
    use super::{
        ascii_case, compound, copy_chars, count_csv_cells, count_csv_cells_0466,
        csv_line_count_0466, cut_chars, fullwidth_case, math3d_project, parse_csv_cells,
        parse_csv_cells_lined, str_char_count_with,
    };
    use crate::test_evidence::{floats, get, ints, rows};
    use yu_format::Codec;

    /// `reverse/evidence/p0_flow_let_ops_vectors.json` `let_ops` (real `0x41f90c`/`0x41f978`
    /// and `0x41fc08`/`0x41fc68` on int, float and int-target/float-rhs operands): every
    /// operator and operand pair with the value the engine stored. A case carrying a `fault`
    /// (`0.1 %= 0.2` reaches `idiv` at `0x4606c9`) is the engine's #DE; the port keeps the value.
    #[test]
    fn let_compound_ops_match_the_0474_operator_table() {
        let evidence = rows(include_str!(
            "../../../../../../reverse/evidence/p0_flow_let_ops_vectors.flat.tsv"
        ));
        let code_of = |op: &str| match op {
            "=" => 0,
            "+=" => 1,
            "-=" => 2,
            "*=" => 3,
            "/=" => 4,
            "%=" => 5,
            "&=" => 6,
            "|=" => 7,
            "^=" => 8,
            other => panic!("operator {other}"),
        };
        let number = |text: &str, float: bool| {
            if float {
                crate::value::Value::Float(text.parse().expect("float literal"))
            } else {
                crate::value::Value::Int(text.parse().expect("int literal"))
            }
        };
        let mut checked = 0;
        for (path, value) in &evidence {
            let Some(rest) = path.strip_prefix("let_ops.") else {
                continue;
            };
            // `int_target_float_rhs` rows are keyed by the operator alone (the stored value of
            // `10 <op> 2.7`); every other kind carries `<lhs> <op> <rhs>.value`.
            let case = match rest.strip_suffix(".value") {
                Some(case) => case,
                None if rest.starts_with("int_target_float_rhs.") => rest,
                None => continue,
            };
            let (kind, rest) = case.split_once('.').expect("kind");
            let (op, operands) = ["=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^="]
                .iter()
                .find_map(|op| {
                    rest.strip_prefix(op)
                        .map(|tail| (*op, tail.strip_prefix('.').unwrap_or(tail)))
                })
                .expect("operator");
            if operands.is_empty() {
                // int_target_float_rhs rows: the stored value of `10 <op> 2.7`
                let want = if value.contains('.') {
                    crate::value::Value::Float(value.parse().unwrap())
                } else {
                    crate::value::Value::Int(value.parse().unwrap())
                };
                let got = compound(
                    code_of(op),
                    &crate::value::Value::Int(10),
                    &crate::value::Value::Float(2.7),
                )
                .unwrap();
                assert_eq!(got, want, "{path}");
                checked += 1;
                continue;
            }
            let (lhs, rhs) = operands.split_once(op).expect("lhs op rhs");
            let float = kind == "float";
            let cur = number(lhs.trim(), float);
            let rhs = number(rhs.trim(), float);
            let want = number(value, float || value.contains('.'));
            let got = compound(code_of(op), &cur, &rhs).unwrap();
            assert_eq!(got, want, "{path}");
            checked += 1;
        }
        assert_eq!(checked, 9 * 5 + 9 * 13 + 5);
    }

    /// `p0_flow_let_ops_vectors_game.json` against the SDK run: LOOPEND's limit rules
    /// (only −1 infinite, ≤ −2 once, the IF snapshot on continue), IFBREAK / IFCONTINUE,
    /// ELSE, IFBLEND (and its depth-0 error), the frame-less RETURN unlink, IFEND at depth 0
    /// and every LET operator (int and float, including the #DE of `0.1 %= 0.2`) are identical
    /// on the game build — the operator tables from the game's own initialiser
    /// (`0x7e49b0` / `0x7e49d4`), the handlers through the command table. The one differing
    /// leaf is the CRT address of the divide-error site (the CRTs differ); both builds raise
    /// interrupt 0 at the same two points.
    #[test]
    fn flow_let_ops_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../../../reverse/evidence/p0_flow_let_ops_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../../../reverse/evidence/p0_flow_let_ops_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            if path == "let_ops.float.%=.0.1 %= 0.2.fault" {
                assert_eq!(
                    get(&game, path),
                    "[[0,\"0x462b29\"],[8,\"0x462b29\"]]",
                    "the same two divide errors at the game CRT's remainder routine"
                );
                assert_eq!(value.as_str(), "[[0,\"0x4606c9\"],[8,\"0x4606c9\"]]");
                continue;
            }
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../../../reverse/evidence/p0_flow_let_ops_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "1");
        assert_eq!(get(&diff, "leaves.0.path"), "\"let_ops.float.%=.0.1 %= 0.2.fault\"");
        assert_eq!(get(&diff, "identical_cases"), "3");
        let check = rows(include_str!(
            "../../../../../../reverse/evidence/sdk_game_address_check.flat.tsv"
        ));
        for (twin, cmd) in [
            ("loopend", "44"),
            ("else", "11"),
            ("ifblend", "31"),
            ("ifend", "34"),
            ("return", "62"),
            ("let", "39"),
        ] {
            assert_eq!(
                get(&diff, &format!("twins.{twin}")),
                get(&check, &format!("handlers.{cmd}.game")),
                "{twin}"
            );
        }
        assert_eq!(get(&diff, "twins.taskend_unlink"), get(&check, "paired.taskend_unlink.game"));
        assert_eq!(get(&diff, "twins.int_op_table"), "\"0x7e49b0\"");
        assert_eq!(get(&diff, "twins.flt_op_table"), "\"0x7e49d4\"");
    }

    #[test]
    fn comma_inside_quotes_is_not_a_separator() {
        let cells = parse_csv_cells(b"a,\"b,c\"\r\n", Codec::Cp932);
        assert_eq!(cells, vec![b"a".to_vec(), b"\"b,c\"".to_vec(), Vec::new()]);
    }

    #[test]
    fn newline_terminates_even_inside_quotes() {
        let cells = parse_csv_cells(b"a,\"b\nc\"\r\n", Codec::Cp932);
        assert_eq!(
            cells,
            vec![b"a".to_vec(), b"\"b".to_vec(), Vec::new()],
            "a newline inside quotes still breaks the line; the second line without a comma is dropped"
        );
    }

    #[test]
    fn single_quote_state_persists_across_lines() {
        let cells = parse_csv_cells(b"a,'b\r\nc,d\r\n", Codec::Cp932);
        assert_eq!(
            cells,
            vec![b"a".to_vec(), b"'b".to_vec(), Vec::new()],
            "an unclosed quote means the second line's comma does not split"
        );
    }

    #[test]
    fn csvinfo_does_not_count_unterminated_last_cell() {
        assert_eq!(count_csv_cells(b"a,b\r\nc,d", Codec::Cp932), 3);
        assert_eq!(count_csv_cells(b"a,\"b,c\"\r\n", Codec::Cp932), 2);
    }

    #[test]
    fn lined_cells_carry_one_based_line_numbers() {
        let cells = parse_csv_cells_lined(b"a,b\r\nc,d\r\n", Codec::Cp932);
        assert_eq!(
            cells,
            vec![
                (1, b"a".to_vec()),
                (1, b"b".to_vec()),
                (2, b"c".to_vec()),
                (2, b"d".to_vec()),
                (3, Vec::new()),
            ]
        );
    }

    #[test]
    fn csvinfo_0466_counts_eof_cell_and_filters_line() {
        assert_eq!(count_csv_cells_0466(b"a,b\r\nc,d", Codec::Cp932, None), 4);
        assert_eq!(
            count_csv_cells_0466(b"a,b\r\nc,d", Codec::Cp932, Some(1)),
            2
        );
        assert_eq!(
            count_csv_cells_0466(b"a,b\r\nc,d", Codec::Cp932, Some(2)),
            2
        );
        assert_eq!(
            count_csv_cells_0466(b"a,b\r\nc,d", Codec::Cp932, Some(3)),
            0
        );

        assert_eq!(count_csv_cells_0466(b"a\r\n\r\n", Codec::Cp932, None), 1);
    }

    #[test]
    fn csvinfo_0466_line_count_counts_all_newlines() {
        assert_eq!(csv_line_count_0466(b""), 1);
        assert_eq!(csv_line_count_0466(b"a,b"), 1);
        assert_eq!(csv_line_count_0466(b"a,b\r\n"), 2);
        assert_eq!(csv_line_count_0466(b"a,b\r\nc,d"), 2);
        assert_eq!(csv_line_count_0466(b"a,\"b\nc\""), 2);
    }

    // Vectors from reverse/evidence/p1_var_save_vectors.json (real 0x44c094 under Unicorn).
    const MIXED: &[u8] = b"A\x82\xa0B\x82\xa2C"; // "AあBいC": 5 CP932 characters, 7 bytes

    #[test]
    fn varact_copy_cut_count_cp932_characters_from_one() {
        assert_eq!(str_char_count_with(Codec::Cp932, MIXED), 5);
        assert_eq!(copy_chars(MIXED, 2, 3, Codec::Cp932), b"\x82\xa0B\x82\xa2"); // "あBい"
                                                                                 // op_varact clamps POS to at least 1, so POS=0 behaves like POS=1.
        assert_eq!(copy_chars(MIXED, 1, 2, Codec::Cp932), b"A\x82\xa0"); // "Aあ"
        assert_eq!(cut_chars(MIXED, 2, 2, Codec::Cp932), b"A\x82\xa2C"); // "AいC"
    }

    #[test]
    fn varact_upper_lower_touch_ascii_half_width_only() {
        let mixed = b"aZ\x82\x81\x82\x79\x82\xa01"; // "aZａＺあ1"
        assert_eq!(
            ascii_case(mixed, true, Codec::Cp932),
            b"AZ\x82\x81\x82\x79\x82\xa01"
        );
        assert_eq!(
            ascii_case(mixed, false, Codec::Cp932),
            b"az\x82\x81\x82\x79\x82\xa01"
        );
        assert_eq!(ascii_case(b"\xb1\xb2", true, Codec::Cp932), b"\xb1\xb2"); // halfwidth kana untouched
    }

    #[test]
    fn varact_full_width_case_is_a_port_contract() {
        // UPPER2/LOWER2 run through the CRT CharUpperA path (0x4616d5): ASCII via the CRT
        // case table (so ASCII is folded too), double-byte characters via
        // LCMapStringA(CP932), which the Unicorn harness cannot emulate. The port contract for
        // the double-byte part is the Japanese NLS mapping ａ-ｚ <-> Ａ-Ｚ.
        assert_eq!(
            fullwidth_case(b"\x82\x81\x82\x82\x82\x9a", true, Codec::Cp932),
            b"\x82\x60\x82\x61\x82\x79"
        );
        assert_eq!(
            fullwidth_case(b"\x82\x60\x82\x61\x82\x79", false, Codec::Cp932),
            b"\x82\x81\x82\x82\x82\x9a"
        );
        assert_eq!(
            fullwidth_case(b"ab\x82\xa0", true, Codec::Cp932),
            b"AB\x82\xa0"
        );
    }

    #[test]
    fn math3d_project_matches_euphoria_hd_unicorn_vectors() {
        // `euphoria_hd_math3d` in the same evidence file: the game build's MATH3D (0x441a2c) on
        // four branch combinations under the process control word, inputs and outputs recorded.
        let evidence = rows(include_str!(
            "../../../../../../reverse/evidence/p1_math3d_and_blends_vectors.flat.tsv"
        ));
        let array = |path: &str| -> Vec<f64> { crate::test_evidence::floats(get(&evidence, path)) };
        let ints = |path: &str| -> Vec<i64> { crate::test_evidence::ints(get(&evidence, path)) };
        let mut names: Vec<&str> = Vec::new();
        for (path, _) in &evidence {
            if let Some(rest) = path.strip_prefix("euphoria_hd_math3d.") {
                if let Some((name, tail)) = rest.split_once('.') {
                    if !tail.is_empty() && !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
        }
        let mut checked = 0;
        for name in names {
            let case = format!("euphoria_hd_math3d.{name}");
            if !evidence
                .iter()
                .any(|(path, _)| path == &format!("{case}.int_in"))
            {
                continue;
            }
            let int_in = ints(&format!("{case}.int_in"));
            let flt = array(&format!("{case}.flt_in"));
            let scale = crate::test_evidence::float(get(&evidence, &format!("{case}.pos_scale")));
            let expected = array(&format!("{case}.exe_out_31_34"));
            let read = |n: i64| flt.get(n as usize).copied().unwrap_or(0.0);
            let (x, y, zx, zy) = math3d_project(
                int_in[1],
                int_in[2],
                int_in[4],
                int_in[5] as f64,
                int_in[6] as f64,
                int_in[7],
                scale,
                &read,
            );
            assert_eq!([x, y, zx, zy].to_vec(), expected, "{case}");
            checked += 1;
        }
        assert_eq!(checked, 4);
    }
}
