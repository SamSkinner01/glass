//! `std.time` (STDLIB.md), with a virtual clock for `glass test` (PROMPT.md §4.9).
//!
//! Under `glass run` the [`Clock`] is real. Under `glass test` it is **frozen** at a
//! configurable instant (default [`DEFAULT_TEST_TIME_MS`], 2026-01-01T00:00:00.000Z) and only
//! moves when the program sleeps: `sleep(ms)` advances it by `ms` and returns at once, so
//! tests that wait are fast and deterministic, and `elapsed_ms` after `sleep(100)` is
//! exactly 100.
//!
//! In real mode, [`Clock::sleep`] blocks the calling OS thread. The VM only calls it when no
//! other task could run; otherwise it parks the sleeping task on its timer heap.

use std::sync::atomic::{AtomicI64, Ordering};

/// The frozen test clock's default start: 2026-01-01T00:00:00.000Z.
pub const DEFAULT_TEST_TIME_MS: i64 = 1_767_225_600_000;

/// A point on the monotonic clock (`time.Instant`), in nanoseconds since an arbitrary origin.
/// Only differences are meaningful.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Instant {
    pub nanos: i64,
}

#[derive(Debug)]
enum Mode {
    Real { origin: std::time::Instant },
    Virtual { now_ms: AtomicI64 },
}

/// The clock behind the `clock` effect. Thread-safe.
#[derive(Debug)]
pub struct Clock {
    mode: Mode,
}

impl Clock {
    /// The system clock.
    pub fn real() -> Clock {
        Clock { mode: Mode::Real { origin: std::time::Instant::now() } }
    }

    /// A virtual clock frozen at `unix_ms`, which moves only through `sleep` and
    /// [`Clock::advance`].
    pub fn frozen(unix_ms: i64) -> Clock {
        Clock { mode: Mode::Virtual { now_ms: AtomicI64::new(unix_ms) } }
    }

    pub fn is_virtual(&self) -> bool {
        matches!(self.mode, Mode::Virtual { .. })
    }

    /// `time.unix_ms()`: milliseconds since 1970-01-01T00:00:00Z.
    pub fn unix_ms(&self) -> i64 {
        match &self.mode {
            Mode::Real { .. } => match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
                Ok(d) => d.as_millis() as i64,
                Err(e) => -(e.duration().as_millis() as i64),
            },
            Mode::Virtual { now_ms } => now_ms.load(Ordering::SeqCst),
        }
    }

    /// `time.now()`.
    pub fn now(&self) -> Instant {
        match &self.mode {
            Mode::Real { origin } => Instant { nanos: origin.elapsed().as_nanos() as i64 },
            Mode::Virtual { now_ms } => Instant { nanos: now_ms.load(Ordering::SeqCst).saturating_mul(1_000_000) },
        }
    }

    /// `instant.elapsed_ms()`: whole milliseconds since `since`.
    pub fn elapsed_ms(&self, since: Instant) -> i64 {
        (self.now().nanos - since.nanos) / 1_000_000
    }

    /// `time.sleep(ms)`. Zero or negative durations return at once.
    pub fn sleep(&self, ms: i64) {
        if ms <= 0 {
            return;
        }
        match &self.mode {
            Mode::Real { .. } => std::thread::sleep(std::time::Duration::from_millis(ms as u64)),
            Mode::Virtual { .. } => self.advance(ms),
        }
    }

    /// Moves a virtual clock forward by `ms` (no effect on a real clock).
    pub fn advance(&self, ms: i64) {
        if let Mode::Virtual { now_ms } = &self.mode {
            let _ = now_ms.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |t| Some(t.saturating_add(ms.max(0))));
        }
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date for days since 1970-01-01.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        _ => 28,
    }
}

const MS_PER_DAY: i64 = 86_400_000;

/// `time.format_iso(unix_ms)`: UTC with milliseconds, `"2026-12-01T09:30:00.000Z"`. Years
/// outside 0000–9999 use the expanded form with a sign and at least six digits
/// (`"+010000-01-01T00:00:00.000Z"`), as JavaScript does.
pub fn format_iso(unix_ms: i64) -> String {
    let days = unix_ms.div_euclid(MS_PER_DAY);
    let ms_of_day = unix_ms.rem_euclid(MS_PER_DAY);
    let (y, m, d) = civil_from_days(days);
    let (h, rest) = (ms_of_day / 3_600_000, ms_of_day % 3_600_000);
    let (min, rest) = (rest / 60_000, rest % 60_000);
    let (s, ms) = (rest / 1000, rest % 1000);
    let year = if (0..=9999).contains(&y) { format!("{y:04}") } else { format!("{y:+07}") };
    format!("{year}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}.{ms:03}Z")
}

/// `time.parse_iso(text)`: an ISO 8601 / RFC 3339 timestamp to unix milliseconds.
///
/// Accepts `YYYY-MM-DD`, optionally followed by `T` (or `t` or a space) and `HH:MM`,
/// `HH:MM:SS` or `HH:MM:SS.fraction` (1 to 9 digits, truncated to milliseconds), then an
/// optional `Z`, `z`, `+HH:MM`, `-HH:MM` or `±HHMM`. Without an offset the time is UTC (not
/// local time: results don't depend on the machine). Expanded years (`+010000`) are
/// accepted. `None` for anything else, including invalid dates and leap seconds.
pub fn parse_iso(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    let mut i = 0;
    let num = |i: &mut usize, n: usize| -> Option<i64> {
        let digits = b.get(*i..*i + n)?;
        if !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        *i += n;
        Some(digits.iter().fold(0i64, |acc, &c| acc * 10 + (c - b'0') as i64))
    };
    let expect = |i: &mut usize, c: u8| -> Option<()> {
        (b.get(*i) == Some(&c)).then(|| *i += 1)
    };
    let year = match b.first()? {
        s @ (b'+' | b'-') => {
            i += 1;
            let start = i;
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            if i - start < 6 || i - start > 12 {
                return None;
            }
            let y: i64 = text[start..i].parse().ok()?;
            if *s == b'-' {
                -y
            } else {
                y
            }
        }
        _ => num(&mut i, 4)?,
    };
    expect(&mut i, b'-')?;
    let month = num(&mut i, 2)?;
    expect(&mut i, b'-')?;
    let day = num(&mut i, 2)?;
    if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return None;
    }
    let mut ms_of_day = 0i64;
    let mut offset_min = 0i64;
    if i < b.len() {
        if !matches!(b[i], b'T' | b't' | b' ') {
            return None;
        }
        i += 1;
        let h = num(&mut i, 2)?;
        expect(&mut i, b':')?;
        let mi = num(&mut i, 2)?;
        let mut s = 0;
        let mut ms = 0;
        if b.get(i) == Some(&b':') {
            i += 1;
            s = num(&mut i, 2)?;
            if matches!(b.get(i), Some(b'.' | b',')) {
                i += 1;
                let start = i;
                while b.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                let frac = &text[start..i];
                if frac.is_empty() || frac.len() > 9 {
                    return None;
                }
                let padded = format!("{:0<3}", &frac[..frac.len().min(3)]);
                ms = padded.parse::<i64>().ok()?;
            }
        }
        if h > 23 || mi > 59 || s > 59 {
            return None;
        }
        ms_of_day = ((h * 60 + mi) * 60 + s) * 1000 + ms;
        match b.get(i) {
            None => {}
            Some(b'Z' | b'z') => i += 1,
            Some(&sign @ (b'+' | b'-')) => {
                i += 1;
                let oh = num(&mut i, 2)?;
                if b.get(i) == Some(&b':') {
                    i += 1;
                }
                let om = num(&mut i, 2)?;
                if oh > 23 || om > 59 {
                    return None;
                }
                offset_min = (oh * 60 + om) * if sign == b'+' { 1 } else { -1 };
            }
            Some(_) => return None,
        }
        if i != b.len() {
            return None;
        }
    }
    days_from_civil(year, month, day)
        .checked_mul(MS_PER_DAY)?
        .checked_add(ms_of_day)?
        .checked_sub(offset_min * 60_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_known_instants() {
        assert_eq!(format_iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(format_iso(DEFAULT_TEST_TIME_MS), "2026-01-01T00:00:00.000Z");
        assert_eq!(format_iso(1_796_117_400_000), "2026-12-01T09:30:00.000Z");
        assert_eq!(format_iso(-1), "1969-12-31T23:59:59.999Z");
        assert_eq!(format_iso(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(format_iso(253_402_300_800_000), "+010000-01-01T00:00:00.000Z");
        assert_eq!(format_iso(-62_167_219_200_001), "-000001-12-31T23:59:59.999Z");
    }

    #[test]
    fn parse_round_trips_and_offsets() {
        for ms in [0, 1, -1, 951_782_400_123, 1_796_117_400_000, 253_402_300_800_000, -62_167_219_200_001] {
            assert_eq!(parse_iso(&format_iso(ms)), Some(ms), "{}", format_iso(ms));
        }
        assert_eq!(parse_iso("2026-12-01T09:30:00Z"), Some(1_796_117_400_000));
        assert_eq!(parse_iso("2026-12-01T10:30:00+01:00"), Some(1_796_117_400_000));
        assert_eq!(parse_iso("2026-12-01T04:30:00-0500"), Some(1_796_117_400_000));
        assert_eq!(parse_iso("2026-12-01 09:30"), Some(1_796_117_400_000));
        assert_eq!(parse_iso("2026-12-01t09:30:00z"), Some(1_796_117_400_000));
        assert_eq!(parse_iso("2026-12-01"), Some(1_796_083_200_000));
        assert_eq!(parse_iso("2026-12-01T09:30:00.5Z"), Some(1_796_117_400_500));
        assert_eq!(parse_iso("2026-12-01T09:30:00.123456789Z"), Some(1_796_117_400_123));
    }

    #[test]
    fn parse_rejects_invalid() {
        for bad in [
            "",
            "2026",
            "2026-13-01",
            "2026-02-29",
            "2026-04-31",
            "2026-00-10",
            "2026-12-01T24:00",
            "2026-12-01T09:60",
            "2026-12-01T09:30:60Z",
            "2026-12-01T09:30:00.Z",
            "2026-12-01T09:30:00.1234567890Z",
            "2026-12-01T09:30:00+25:00",
            "2026-12-01T09:30:00 junk",
            "26-12-01",
            "2026/12/01",
            " 2026-12-01",
            "2026-12-01T",
            "+2026-01-01",
        ] {
            assert_eq!(parse_iso(bad), None, "{bad:?}");
        }
        assert!(parse_iso("2024-02-29").is_some());
        assert!(parse_iso("2000-02-29").is_some());
        assert!(parse_iso("1900-02-29").is_none());
    }

    #[test]
    fn virtual_clock_moves_only_on_sleep() {
        let c = Clock::frozen(DEFAULT_TEST_TIME_MS);
        assert!(c.is_virtual());
        let start = c.now();
        assert_eq!(c.unix_ms(), DEFAULT_TEST_TIME_MS);
        assert_eq!(c.elapsed_ms(start), 0);
        c.sleep(250);
        assert_eq!(c.elapsed_ms(start), 250);
        assert_eq!(c.unix_ms(), DEFAULT_TEST_TIME_MS + 250);
        c.sleep(-5);
        assert_eq!(c.elapsed_ms(start), 250);
    }

    #[test]
    fn real_clock_moves() {
        let c = Clock::real();
        let start = c.now();
        c.sleep(5);
        assert!(c.elapsed_ms(start) >= 5);
        assert!(c.unix_ms() > DEFAULT_TEST_TIME_MS - 365 * MS_PER_DAY);
    }
}
