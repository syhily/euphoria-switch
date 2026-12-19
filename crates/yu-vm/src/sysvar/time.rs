use yu_diag::Boundary;
use yu_model::code;
use yu_model::diag;
use yu_model::value::Value;

use crate::vm::HostLocalTime;

pub fn time_field(ms: u32, col: i64) -> Result<Value, yu_diag::Diag> {
    time_field_ms(i64::from(ms), col)
}

pub fn time_field_local(base: HostLocalTime, elapsed_ms: i64, col: i64) -> Result<Value, yu_diag::Diag> {
    let days = days_from_civil(base.year, base.month, base.day);
    let base_ms = (days * 86_400 + base.hour * 3_600 + base.minute * 60 + base.second) * 1_000 + base.millisecond;
    time_field_ms(base_ms + elapsed_ms, col)
}

fn time_field_ms(ms: i64, col: i64) -> Result<Value, yu_diag::Diag> {
    let secs = ms.div_euclid(1_000);
    let millis = ms.rem_euclid(1_000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d, wd) = civil_from_days(days);
    let value = match col {
        0 => y,
        1 => m,
        2 => d,
        3 => wd,
        4 => rem / 3600,
        5 => (rem % 3600) / 60,
        6 => rem % 60,
        7 => millis,
        other => {
            return Err(diag::fatal(
                code::rt::SYSVAR_UNIMPLEMENTED,
                Boundary::Script,
                format!("_TIME column {other} outside the manual's 0..7"),
            ));
        }
    };
    Ok(Value::Int(value))
}

pub fn civil_from_days(z: i64) -> (i64, i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };

    let wd = (days_since_epoch(z) + 4).rem_euclid(7);
    (y, m, d, wd)
}

fn days_since_epoch(z: i64) -> i64 {
    z - 719_468
}

pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
