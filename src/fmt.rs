//! Numbers in the user's language. Like Windows, GB means 1024³ bytes.

use crate::i18n::norwegian;

pub const GB: f64 = 1024.0 * 1024.0 * 1024.0;
pub const MB: u64 = 1 << 20;

pub fn dec(v: f64, n: usize) -> String {
    let s = format!("{v:.n$}");
    if norwegian() { s.replace('.', ",") } else { s }
}

pub fn gb(b: u64) -> String {
    let g = b as f64 / GB;
    if g >= 99.95 {
        format!("{} GB", dec(g, 0))
    } else if g >= 0.995 {
        format!("{} GB", dec(g, 1))
    } else {
        format!("{} MB", dec(b as f64 / MB as f64, 0))
    }
}

pub fn delta(d: i64) -> String {
    format!("{}{}", if d < 0 { "−" } else { "+" }, gb(d.unsigned_abs()))
}

pub fn pct(share: f64) -> String {
    let n = dec(share * 100.0, 0);
    if norwegian() { format!("{n} %") } else { format!("{n}%") }
}

pub fn count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(if norwegian() { '\u{a0}' } else { ',' });
        }
        out.push(c);
    }
    out
}

pub fn clock(secs: f64) -> String {
    let s = secs as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// "1 t 24 min", "24 min", "40 s".
pub fn span(secs: f64) -> String {
    let s = secs as u64;
    match s {
        0..60 => format!("{s} s"),
        60..3600 => format!("{} min", s / 60),
        _ => crate::tf!("{} t {} min", "{} h {} min", s / 3600, s / 60 % 60),
    }
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Civil date from days since 1970 (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, usize, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m as usize, doy - (153 * mp + 2) / 5 + 1)
}

/// "i dag", "i går", "12. des.", "12. des. 2024".
pub fn day(unix: u64, now: u64) -> String {
    let off = local_offset();
    let d = (unix as i64 + off).div_euclid(86_400);
    let today = (now as i64 + off).div_euclid(86_400);
    match today - d {
        0 => return crate::i18n::t("i dag", "today").into(),
        1 => return crate::i18n::t("i går", "yesterday").into(),
        _ => {}
    }
    let (y, m, dd) = civil(d);
    let same = civil(today).0 == y;
    const NO: [&str; 12] = ["jan.", "feb.", "mars", "april", "mai", "juni", "juli", "aug.", "sep.", "okt.", "nov.", "des."];
    const EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let s = crate::tf!("{dd}. {}", "{} {dd}", crate::i18n::t(NO, EN)[m - 1]);
    if same { s } else { format!("{s} {y}") }
}

/// Ends a text with one full stop, also when it ends in a date like "12. des."
pub fn stop(s: String) -> String {
    if s.ends_with('.') { s } else { s + "." }
}

pub fn time_of_day(unix: u64) -> String {
    let s = (unix as i64 + local_offset()).rem_euclid(86_400);
    format!("{:02}:{:02}", s / 3600, s / 60 % 60)
}

fn local_offset() -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    unsafe {
        let mut z: TIME_ZONE_INFORMATION = std::mem::zeroed();
        // 2 = daylight time
        let k = GetTimeZoneInformation(&mut z);
        -60 * (z.Bias + if k == 2 { z.DaylightBias } else { z.StandardBias }) as i64
    }
}

/// How long ago, in the coarsest unit that is still useful.
pub fn ago(days: u64) -> String {
    match days {
        0 => crate::i18n::t("i dag", "today").into(),
        1 => crate::i18n::t("i går", "yesterday").into(),
        2..60 => crate::tf!("for {days} dager siden", "{days} days ago"),
        60..730 => crate::tf!("for {} måneder siden", "{} months ago", days / 30),
        _ => crate::tf!("for {} år siden", "{} years ago", days / 365),
    }
}
