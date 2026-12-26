//! Numbers and dates for people.

use bifold_core::i18n;
use chrono::{Local, TimeZone};

pub fn bytes(n: u64) -> String {
    let (mut v, mut u) = (n as f64, 0);
    while v >= 1024.0 && u < 5 {
        v /= 1024.0;
        u += 1;
    }
    match u {
        0 => count(n, "byte"),
        _ => {
            let s = format!("{v:.*} {}", if v < 10.0 { 1 } else { 0 }, ["", "KB", "MB", "GB", "TB", "PB"][u]);
            if i18n::current().code == "en" { s } else { s.replace('.', ",") }
        }
    }
}
pub fn number(n: u64) -> String {
    let digits = n.to_string();
    let mut s = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            s.push(' ');
        }
        s.push(c);
    }
    s
}
pub fn count(n: u64, what: &str) -> String {
    i18n::count(n, &number(n), what)
}
pub fn date(t: i64) -> String {
    if t <= 0 {
        return String::new();
    }
    Local.timestamp_opt(t, 0).single().map(|d| d.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}
