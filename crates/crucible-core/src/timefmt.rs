//! Time formatting for **event metadata only**.
//!
//! The clock is never serialized in a data artifact: time lives only in audit
//! events, as the integer `ts_unix_ms` (docs/02 Part C, docs/20 §0). This
//! module converts that integer to ISO 8601 in UTC for reports and screens
//! (docs/20 §6.1). It reads no clock itself.
//!
//! The civil-from-days algorithm is the standard one (Howard Hinnant's
//! `civil_from_days`), implemented here so that the workspace needs no date
//! library in Phase 0.

use std::time::{SystemTime, UNIX_EPOCH};

/// Current wall-clock time in milliseconds since the Unix epoch.
///
/// Only audit events may call this (docs/02 Part C, H-22).
pub fn now_unix_ms() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(delta) => delta.as_millis() as i64,
        Err(err) => -(err.duration().as_millis() as i64),
    }
}

/// Formats `ts_unix_ms` as ISO 8601 in UTC: `2026-12-07T10:14:03Z`.
///
/// Milliseconds are not printed: the report format of docs/20 §6.1 shows
/// seconds.
pub fn iso8601_utc(ts_unix_ms: i64) -> String {
    let (days, millis_of_day) = {
        let day = 86_400_000_i64;
        let d = ts_unix_ms.div_euclid(day);
        let r = ts_unix_ms.rem_euclid(day);
        (d, r)
    };
    let (year, month, day) = civil_from_days(days);
    let seconds_of_day = millis_of_day / 1000;
    let hour = seconds_of_day / 3600;
    let minute = (seconds_of_day % 3600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Days since 1970-01-01 for a civil date (proleptic Gregorian).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Civil date for a number of days since 1970-01-01 (proleptic Gregorian).
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

/// `true` when the text is a day of the calendar, `yyyy-MM-dd`.
pub fn is_calendar_date(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    let digits = |part: &str, width: usize| {
        part.len() == width && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    if parts.len() != 3 || !digits(parts[0], 4) || !digits(parts[1], 2) || !digits(parts[2], 2) {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        parts[0].parse::<i64>(),
        parts[1].parse::<u32>(),
        parts[2].parse::<u32>(),
    ) else {
        return false;
    };
    year >= 1
        && (1..=12).contains(&month)
        && day >= 1
        && civil_from_days(days_from_civil(year, month, day)) == (year, month, day)
}

/// `true` when the text is an instant in UTC: `yyyy-MM-ddTHH:mm:ssZ`, with an
/// optional fraction of up to nine digits.
pub fn is_utc_instant(text: &str) -> bool {
    let Some((date, time)) = text.strip_suffix('Z').and_then(|body| body.split_once('T')) else {
        return false;
    };
    let (clock, fraction) = match time.split_once('.') {
        Some((clock, fraction)) => (clock, Some(fraction)),
        None => (time, None),
    };
    let parts: Vec<&str> = clock.split(':').collect();
    let below = |part: &str, limit: u8| {
        part.len() == 2
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && part.parse::<u8>().is_ok_and(|number| number < limit)
    };
    is_calendar_date(date)
        && parts.len() == 3
        && below(parts[0], 24)
        && below(parts[1], 60)
        && below(parts[2], 60)
        && fraction.is_none_or(|digits| {
            (1..=9).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_and_known_instants() {
        assert_eq!(iso8601_utc(0), "1970-01-01T00:00:00Z");
        // 2026-12-07T10:14:03Z
        let days = days_from_civil(2026, 12, 7);
        let ts = days * 86_400_000 + (10 * 3600 + 14 * 60 + 3) * 1000;
        assert_eq!(iso8601_utc(ts), "2026-12-07T10:14:03Z");
    }

    #[test]
    fn civil_round_trips() {
        for (y, m, d) in [
            (1970, 1, 1),
            (1987, 3, 14),
            (2000, 2, 29),
            (2026, 12, 7),
            (9999, 12, 31),
        ] {
            let days = days_from_civil(y, m, d);
            assert_eq!(civil_from_days(days), (y, m, d), "{y}-{m}-{d}");
        }
        // The canonical vector of docs/02 §A.8: 1987-03-14 is 6281 days.
        assert_eq!(days_from_civil(1987, 3, 14), 6281);
    }

    #[test]
    fn negative_instants_are_handled() {
        // 1969-12-31T23:59:59Z
        assert_eq!(iso8601_utc(-1000), "1969-12-31T23:59:59Z");
    }

    #[test]
    fn a_date_and_an_instant_must_exist() {
        for text in ["2024-02-29", "2025-12-31", "0001-01-01"] {
            assert!(is_calendar_date(text), "{text}");
        }
        for text in [
            "2025-02-31",
            "2025-02-29",
            "2025-13-01",
            "2025-1-01",
            "2025-01-00",
        ] {
            assert!(!is_calendar_date(text), "{text}");
        }
        for text in ["2025-03-14T09:30:00Z", "2025-03-14T23:59:59.999Z"] {
            assert!(is_utc_instant(text), "{text}");
        }
        for text in [
            "2025-13-99T99:99Z",
            "2025-03-14T24:00:00Z",
            "2025-03-14T09:30:00",
            "2025-03-14T09:30Z",
            "2025-03-14T09:30:00.Z",
            "TZ",
        ] {
            assert!(!is_utc_instant(text), "{text}");
        }
    }
}
