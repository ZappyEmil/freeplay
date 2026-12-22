//! Norsk tallformat. Som Windows brukes GB om 1024³ byte.

use crate::model::GB;

pub fn dec(v: f64, n: usize) -> String {
    format!("{v:.n$}").replace('.', ",")
}

pub fn gb(b: u64) -> String {
    let g = b as f64 / GB;
    if g >= 100.0 {
        format!("{} GB", dec(g, 0))
    } else if g >= 0.995 {
        format!("{} GB", dec(g, 1))
    } else {
        format!("{} MB", dec(b as f64 / 1048576.0, 0))
    }
}

pub fn delta(d: i64) -> String {
    format!("{}{}", if d < 0 { "−" } else { "+" }, gb(d.unsigned_abs()))
}

pub fn pct(share: f64) -> String {
    format!("{} %", dec(share * 100.0, 0))
}

pub fn rate(b: f64) -> String {
    if b < 1024.0 * 100.0 { "–".into() } else { format!("{} MB/s", dec(b / 1048576.0, 1)) }
}

pub fn count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

pub fn clock(secs: f64) -> String {
    let s = secs as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
