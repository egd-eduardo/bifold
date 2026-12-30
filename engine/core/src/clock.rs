//! Dates in the time zone of the computer. The system knows the zone and when
//! its clocks change; the calendar itself is a little arithmetic.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Time {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}
const DAY: i64 = 86400;

/// Days since 1970-01-01. The year begins in March here, so that a leap day comes last.
fn days(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let of_year = i64::from((month + 9) % 12 * 153 + 2) / 5 + i64::from(day) - 1;
    let era = y.rem_euclid(400);
    y.div_euclid(400) * 146_097 + era * 365 + era / 4 - era / 100 + of_year - 719_468
}
fn month_length(year: i64, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
impl Time {
    /// As if the clock here showed UTC. None if there is no such date.
    fn as_utc(&self) -> Option<i64> {
        let ok = (0..=9999).contains(&self.year) && (1..=12).contains(&self.month) && (1..=month_length(self.year, self.month)).contains(&self.day);
        // A leap second is allowed, and counts as the next one.
        (ok && self.hour < 24 && self.minute < 60 && self.second <= 60)
            .then(|| days(self.year, self.month, self.day) * DAY + i64::from(self.hour * 3600 + self.minute * 60 + self.second))
    }
    /// The moment at which clocks here show this. When they are put back it
    /// comes twice, and the first counts; a time that they skip counts too.
    pub fn stamp(&self) -> Option<i64> {
        let t = self.as_utc()?;
        let mut tries = [t - DAY, t + DAY].map(|near| local(near).and_then(|l| l.as_utc()).map(|l| t - (l - near)));
        tries.sort();
        tries.iter().flatten().copied().find(|c| local(*c) == Some(*self)).or(tries[1])
    }
}
/// `2026-12-30 09:05`
impl std::fmt::Display for Time {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02} {:02}:{:02}", self.year, self.month, self.day, self.hour, self.minute)
    }
}

/// Seconds since 1970
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
/// What clocks here show at this moment
#[cfg(unix)]
pub fn local(t: i64) -> Option<Time> {
    // SAFETY: plain numbers and a pointer that may be null, for which zero is valid.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are to values that live through the call.
    if unsafe { libc::localtime_r(&(t as libc::time_t), &mut tm) }.is_null() {
        return None;
    }
    let n = |v: i32| u32::try_from(v).ok();
    Some(Time { year: i64::from(tm.tm_year) + 1900, month: n(tm.tm_mon)? + 1, day: n(tm.tm_mday)?, hour: n(tm.tm_hour)?, minute: n(tm.tm_min)?, second: n(tm.tm_sec)? })
}
#[cfg(windows)]
pub fn local(t: i64) -> Option<Time> {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx};
    // Windows counts tenths of microseconds since 1601.
    let ticks = u64::try_from(t.checked_add(11_644_473_600)?.checked_mul(10_000_000)?).ok()?;
    let f = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    // SAFETY: only numbers, for which zero is valid.
    let (mut utc, mut here): (SYSTEMTIME, SYSTEMTIME) = unsafe { std::mem::zeroed() };
    // SAFETY: the pointers are to values that live through the calls; null means the zone of the computer.
    if unsafe { FileTimeToSystemTime(&f, &mut utc) == 0 || SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &mut here) == 0 } {
        return None;
    }
    Some(Time { year: here.wYear.into(), month: here.wMonth.into(), day: here.wDay.into(), hour: here.wHour.into(), minute: here.wMinute.into(), second: here.wSecond.into() })
}
/// A date as servers write it: `2026-12-30T09:05:00.123+01:00`, or with `Z` at the end
pub fn parse(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let n = |from: usize, len: usize| {
        let d = b.get(from..from + len)?;
        d.iter().all(u8::is_ascii_digit).then(|| d.iter().fold(0, |n, c| n * 10 + u32::from(c - b'0')))
    };
    let is = |i: usize, c: &[u8]| b.get(i).is_some_and(|x| c.contains(x));
    if !(is(4, b"-") && is(7, b"-") && is(10, &[b'T', b't', b' ']) && is(13, b":") && is(16, b":")) {
        return None;
    }
    let t = Time { year: n(0, 4)?.into(), month: n(5, 2)?, day: n(8, 2)?, hour: n(11, 2)?, minute: n(14, 2)?, second: n(17, 2)? }.as_utc()?;
    let mut end = 19;
    if is(end, b".") {
        end += 1;
        let digits = b[end..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 {
            return None;
        }
        end += digits;
    }
    if is(end, &[b'Z', b'z']) {
        return (b.len() == end + 1).then_some(t);
    }
    let (h, m) = (n(end + 1, 2)?, n(end + 4, 2)?);
    let ok = is(end, b"+-") && is(end + 3, b":") && b.len() == end + 6 && h < 24 && m < 60;
    let away = i64::from(h * 3600 + m * 60);
    ok.then(|| if b[end] == b'-' { t + away } else { t - away })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calendar() {
        assert_eq!((days(1970, 1, 1), days(2000, 3, 1), days(1969, 12, 31), days(2026, 12, 30)), (0, 11017, -1, 20817));
        // Every day of 800 years follows the one before.
        let mut n = days(1600, 1, 1);
        for y in 1600..2400 {
            for m in 1..=12 {
                for d in 1..=month_length(y, m) {
                    assert_eq!(days(y, m, d), n);
                    n += 1;
                }
            }
        }
        let t = |month, day, hour| Time { year: 2026, month, day, hour, minute: 0, second: 0 }.stamp();
        assert!(t(2, 29, 0).is_none() && t(13, 1, 0).is_none() && t(0, 1, 0).is_none() && t(1, 0, 0).is_none() && t(1, 1, 24).is_none());
    }
    #[test]
    fn there_and_back() {
        // Every hour of two years, so also those at which clocks change
        let from = days(2025, 1, 1) * DAY;
        for t in (0..2 * 366 * 24).map(|h| from + h * 3600 + 59) {
            let l = local(t).unwrap();
            let back = l.stamp().unwrap();
            assert!(back <= t && local(back) == Some(l), "{t} {l:?} {back}");
        }
        assert!((now() - local(now()).unwrap().stamp().unwrap()).abs() < 7300);
        assert!(local(i64::MAX).is_none());
    }
    #[test]
    fn dates_of_servers() {
        assert_eq!(parse("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse("2026-12-30T09:05:07.123456789+01:00"), Some(1_798_617_907));
        assert_eq!(parse("2026-12-30T03:05:07-05:00"), Some(1_798_617_907));
        for s in ["", "2026-12-30", "2026-12-30T09:05:07", "2026-12-30T09:05:07.Z", "2026-13-30T09:05:07Z", "2026-02-30T09:05:07Z", "2026-12-30T09:05:07+0100", "2026-12-30T09:05:07Zz", "2026-12-30T09:05:07+01:0é", "+026-12-30T09:05:07Z", "2026-12-30T09:05:07é"] {
            assert_eq!(parse(s), None, "{s}");
        }
    }
    #[test]
    fn written() {
        assert_eq!(Time { year: 2026, month: 1, day: 2, hour: 3, minute: 4, second: 5 }.to_string(), "2026-01-02 03:04");
    }
}
