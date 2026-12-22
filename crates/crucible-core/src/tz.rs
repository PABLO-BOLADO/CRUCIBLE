//! The pinned time-zone database (docs/21 §0.4.2, H-211; H-258).
//!
//! `parse_timestamp` interprets a value without an offset in a named IANA
//! zone, and `zone = site` resolves the zone of the row's site from the
//! study's site table. Both need the same database in the transformer,
//! Auditor 2 and `verifier-py`, so the rules are **written out here** instead
//! of read from the host: no implementation may depend on the tzdata of the
//! machine it runs on.
//!
//! # What the table is, and what it is not
//!
//! The table is a **declared excerpt** of the IANA database, version
//! [`TZDB_VERSION`], expressed as rules (not as a dump of transitions):
//!
//! * zones with no daylight saving at all (fixed offset);
//! * the **United States** rule in force since 2007 (second Sunday of March
//!   02:00 standard time → first Sunday of November 02:00 daylight time);
//! * the **European Union** rule in force since 2002 (last Sunday of March
//!   01:00 UTC → last Sunday of October 01:00 UTC);
//! * zones that abolished daylight saving recently, as fixed offsets from the
//!   year the abolition took effect.
//!
//! * the **Chile** rule since 2019 (first Sunday of September 00:00
//!   standard → -03:00; first Sunday of April 00:00 daylight → -04:00);
//! * the **Israel** rule since 2014 (Friday on or after 26 March 02:00
//!   standard → +03:00; last Sunday of October 02:00 daylight → +02:00);
//! * the **New Zealand** rule since 2007 (last Sunday of September 02:00
//!   standard → +13:00; first Sunday of April 03:00 daylight → +12:00).
//!
//! A zone that is **not** in the table, and a local time **before** the first
//! year a rule covers, are refused ([`ZoneError::Unknown`],
//! [`ZoneError::BeforeRules`]); nothing is approximated silently.
//!
//! The database is a **declared shared blind spot** (H-138): no auditor
//! detects an error in it, and the report says so (docs/20 §6).

use crate::timefmt::{civil_from_days, days_from_civil};

/// The version of the IANA time-zone database these rules were written from
/// (docs/21 §0.4.2). It is pinned in the extract manifest and in the report.
pub const TZDB_VERSION: &str = "2025b";

/// Why a local time has no offset in a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneError {
    /// The zone is not in the pinned table.
    Unknown,
    /// The local time is before the first year the pinned rule covers.
    BeforeRules,
    /// The local time does not exist: a clock change skipped it.
    Gap,
    /// The local time happens twice: a clock change repeated it.
    Fold,
}

/// What to do with a local time that does not exist (docs/21 §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnGap {
    /// `ERROR` (`AMBIGUOUS_FORMAT`), the default.
    Error,
    /// Move the time forward by the length of the gap.
    ShiftForward,
}

/// What to do with a local time that happens twice (docs/21 §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnFold {
    /// `ERROR` (`AMBIGUOUS_FORMAT`), the default.
    Error,
    /// The first of the two instants.
    Earlier,
    /// The second of the two instants.
    Later,
}

/// The daylight-saving rule of a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// No daylight saving: the offset never changes.
    Fixed,
    /// United States, 2007 onwards.
    UnitedStates,
    /// European Union, 2002 onwards.
    EuropeanUnion,
    /// Chile, 2019 onwards.
    Chile,
    /// Israel, 2014 onwards.
    Israel,
    /// New Zealand, 2007 onwards.
    NewZealand,
}

/// One zone of the pinned table.
#[derive(Debug, Clone, Copy)]
struct Zone {
    name: &'static str,
    /// Standard offset, in minutes east of UTC.
    std_min: i16,
    /// Daylight offset, in minutes east of UTC (`== std_min` when fixed).
    dst_min: i16,
    rule: Rule,
    /// First year the rule is valid; an earlier local time is refused.
    since: i32,
}

/// The pinned table. Offsets are minutes east of UTC.
const ZONES: &[Zone] = &[
    Zone {
        name: "UTC",
        std_min: 0,
        dst_min: 0,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Z",
        std_min: 0,
        dst_min: 0,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Etc/UTC",
        std_min: 0,
        dst_min: 0,
        rule: Rule::Fixed,
        since: 1,
    },
    // United States and Canada (2007 rule).
    Zone {
        name: "America/New_York",
        std_min: -300,
        dst_min: -240,
        rule: Rule::UnitedStates,
        since: 2007,
    },
    Zone {
        name: "America/Toronto",
        std_min: -300,
        dst_min: -240,
        rule: Rule::UnitedStates,
        since: 2007,
    },
    Zone {
        name: "America/Detroit",
        std_min: -300,
        dst_min: -240,
        rule: Rule::UnitedStates,
        since: 2007,
    },
    Zone {
        name: "America/Chicago",
        std_min: -360,
        dst_min: -300,
        rule: Rule::UnitedStates,
        since: 2007,
    },
    Zone {
        name: "America/Winnipeg",
        std_min: -360,
        dst_min: -300,
        rule: Rule::UnitedStates,
        since: 2007,
    },
    Zone {
        name: "America/Denver",
        std_min: -420,
        dst_min: -360,
        rule: Rule::UnitedStates,
        since: 2007,
    },
    Zone {
        name: "America/Edmonton",
        std_min: -420,
        dst_min: -360,
        rule: Rule::UnitedStates,
        since: 2007,
    },
    Zone {
        name: "America/Los_Angeles",
        std_min: -480,
        dst_min: -420,
        rule: Rule::UnitedStates,
        since: 2007,
    },
    Zone {
        name: "America/Vancouver",
        std_min: -480,
        dst_min: -420,
        rule: Rule::UnitedStates,
        since: 2007,
    },
    Zone {
        name: "America/Anchorage",
        std_min: -540,
        dst_min: -480,
        rule: Rule::UnitedStates,
        since: 2007,
    },
    // No daylight saving.
    Zone {
        name: "America/Phoenix",
        std_min: -420,
        dst_min: -420,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Pacific/Honolulu",
        std_min: -600,
        dst_min: -600,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "America/Puerto_Rico",
        std_min: -240,
        dst_min: -240,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "America/Bogota",
        std_min: -300,
        dst_min: -300,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "America/Lima",
        std_min: -300,
        dst_min: -300,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "America/Santiago",
        std_min: -240,
        dst_min: -180,
        rule: Rule::Chile,
        since: 2019,
    },
    // Abolished daylight saving: fixed from the year of the abolition.
    Zone {
        name: "America/Mexico_City",
        std_min: -360,
        dst_min: -360,
        rule: Rule::Fixed,
        since: 2023,
    },
    Zone {
        name: "America/Sao_Paulo",
        std_min: -180,
        dst_min: -180,
        rule: Rule::Fixed,
        since: 2019,
    },
    Zone {
        name: "America/Argentina/Buenos_Aires",
        std_min: -180,
        dst_min: -180,
        rule: Rule::Fixed,
        since: 2010,
    },
    // European Union (2002 rule).
    Zone {
        name: "Europe/London",
        std_min: 0,
        dst_min: 60,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Dublin",
        std_min: 0,
        dst_min: 60,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Lisbon",
        std_min: 0,
        dst_min: 60,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Madrid",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Paris",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Berlin",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Amsterdam",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Brussels",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Vienna",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Prague",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Rome",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Warsaw",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Stockholm",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Budapest",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Copenhagen",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Oslo",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Zurich",
        std_min: 60,
        dst_min: 120,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Athens",
        std_min: 120,
        dst_min: 180,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Helsinki",
        std_min: 120,
        dst_min: 180,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Bucharest",
        std_min: 120,
        dst_min: 180,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    Zone {
        name: "Europe/Kyiv",
        std_min: 120,
        dst_min: 180,
        rule: Rule::EuropeanUnion,
        since: 2002,
    },
    // Abolished daylight saving: fixed from the year of the abolition.
    Zone {
        name: "Europe/Istanbul",
        std_min: 180,
        dst_min: 180,
        rule: Rule::Fixed,
        since: 2017,
    },
    Zone {
        name: "Europe/Moscow",
        std_min: 180,
        dst_min: 180,
        rule: Rule::Fixed,
        since: 2015,
    },
    // Africa, Asia and Oceania without daylight saving.
    Zone {
        name: "Africa/Casablanca",
        std_min: 60,
        dst_min: 60,
        rule: Rule::Fixed,
        since: 2019,
    },
    Zone {
        name: "Africa/Lagos",
        std_min: 60,
        dst_min: 60,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Africa/Johannesburg",
        std_min: 120,
        dst_min: 120,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Africa/Nairobi",
        std_min: 180,
        dst_min: 180,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Asia/Jerusalem",
        std_min: 120,
        dst_min: 180,
        rule: Rule::Israel,
        since: 2014,
    },
    Zone {
        name: "Asia/Riyadh",
        std_min: 180,
        dst_min: 180,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Asia/Dubai",
        std_min: 240,
        dst_min: 240,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Asia/Karachi",
        std_min: 300,
        dst_min: 300,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Asia/Kolkata",
        std_min: 330,
        dst_min: 330,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Asia/Calcutta",
        std_min: 330,
        dst_min: 330,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Asia/Kathmandu",
        std_min: 345,
        dst_min: 345,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Asia/Bangkok",
        std_min: 420,
        dst_min: 420,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Asia/Jakarta",
        std_min: 420,
        dst_min: 420,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Asia/Shanghai",
        std_min: 480,
        dst_min: 480,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Asia/Hong_Kong",
        std_min: 480,
        dst_min: 480,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Asia/Singapore",
        std_min: 480,
        dst_min: 480,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Australia/Perth",
        std_min: 480,
        dst_min: 480,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Asia/Tokyo",
        std_min: 540,
        dst_min: 540,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Asia/Seoul",
        std_min: 540,
        dst_min: 540,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Australia/Brisbane",
        std_min: 600,
        dst_min: 600,
        rule: Rule::Fixed,
        since: 1,
    },
    Zone {
        name: "Pacific/Auckland",
        std_min: 720,
        dst_min: 780,
        rule: Rule::NewZealand,
        since: 2007,
    },
];

/// The zone of the table, or `None`.
fn zone_of(name: &str) -> Option<&'static Zone> {
    ZONES.iter().find(|zone| zone.name == name)
}

/// Is `name` a zone of the pinned table?
pub fn is_known(name: &str) -> bool {
    zone_of(name).is_some()
}

/// The names of the pinned table, in table order.
pub fn known_zones() -> impl Iterator<Item = &'static str> {
    ZONES.iter().map(|zone| zone.name)
}

/// Day of the week of a day count, `0 = Sunday`.
fn weekday(days: i64) -> i64 {
    // 1970-01-01 (day 0) was a Thursday.
    (days + 4).rem_euclid(7)
}

/// The day-of-month of the `n`-th Sunday of a month (`n = 1` is the first).
fn nth_sunday(year: i64, month: u32, n: u32) -> u32 {
    let first = days_from_civil(year, month, 1);
    let offset = (0 - weekday(first)).rem_euclid(7);
    let day = 1 + offset + 7 * i64::from(n - 1);
    u32::try_from(day).unwrap_or(1)
}

/// The day-of-month of the last Sunday of a month.
fn last_sunday(year: i64, month: u32) -> u32 {
    let next = if month == 12 {
        days_from_civil(year + 1, 1, 1)
    } else {
        days_from_civil(year, month + 1, 1)
    };
    let last = next - 1;
    let day_count = last - weekday(last);
    civil_from_days(day_count).2
}

/// The day-of-month of the first Sunday of a month.
fn first_sunday(year: i64, month: u32) -> u32 {
    nth_sunday(year, month, 1)
}

/// The day-of-month of the first Saturday of a month.
fn first_saturday(year: i64, month: u32) -> u32 {
    let first = days_from_civil(year, month, 1);
    let offset = (6 - weekday(first)).rem_euclid(7);
    (1 + offset) as u32
}

/// The day-of-month of the first Friday on or after `day`.
fn friday_on_or_after(year: i64, month: u32, day: u32) -> u32 {
    let weekday_of = weekday(days_from_civil(year, month, day));
    // 0 = Sunday, 5 = Friday.
    let offset = (5 - weekday_of).rem_euclid(7);
    day + offset as u32
}

/// The two transitions of a year, as UTC seconds: daylight saving starts at
/// the first and ends at the second.
fn transitions(zone: &Zone, year: i64) -> (i64, i64) {
    match zone.rule {
        Rule::Fixed => (i64::MAX, i64::MIN),
        Rule::UnitedStates => {
            let start_day = nth_sunday(year, 3, 2);
            let end_day = nth_sunday(year, 11, 1);
            let start_local = days_from_civil(year, 3, start_day) * 86_400 + 2 * 3_600;
            let end_local = days_from_civil(year, 11, end_day) * 86_400 + 2 * 3_600;
            (
                start_local - i64::from(zone.std_min) * 60,
                end_local - i64::from(zone.dst_min) * 60,
            )
        }
        Rule::EuropeanUnion => {
            let start_day = last_sunday(year, 3);
            let end_day = last_sunday(year, 10);
            (
                days_from_civil(year, 3, start_day) * 86_400 + 3_600,
                days_from_civil(year, 10, end_day) * 86_400 + 3_600,
            )
        }
        Rule::Chile => {
            // Sunday after the first Saturday of September at 00:00 standard,
            // and after the first Saturday of April at 00:00 daylight
            // (tzdata: Sat>=1 24:00 wall).
            let start_day = first_saturday(year, 9) + 1;
            let end_day = first_saturday(year, 4) + 1;
            let start_local = days_from_civil(year, 9, start_day) * 86_400;
            let end_local = days_from_civil(year, 4, end_day) * 86_400;
            (
                start_local - i64::from(zone.std_min) * 60,
                end_local - i64::from(zone.dst_min) * 60,
            )
        }
        Rule::Israel => {
            // Friday on or after 26 March at 02:00 standard; last Sunday of
            // October at 02:00 daylight.
            let start_day = friday_on_or_after(year, 3, 26);
            let end_day = last_sunday(year, 10);
            let start_local = days_from_civil(year, 3, start_day) * 86_400 + 2 * 3_600;
            let end_local = days_from_civil(year, 10, end_day) * 86_400 + 2 * 3_600;
            (
                start_local - i64::from(zone.std_min) * 60,
                end_local - i64::from(zone.dst_min) * 60,
            )
        }
        Rule::NewZealand => {
            // Last Sunday of September at 02:00 standard; first Sunday of
            // April at 03:00 daylight.
            let start_day = last_sunday(year, 9);
            let end_day = first_sunday(year, 4);
            let start_local = days_from_civil(year, 9, start_day) * 86_400 + 2 * 3_600;
            let end_local = days_from_civil(year, 4, end_day) * 86_400 + 3 * 3_600;
            (
                start_local - i64::from(zone.std_min) * 60,
                end_local - i64::from(zone.dst_min) * 60,
            )
        }
    }
}

/// The offset in force at a UTC instant, in minutes east of UTC.
pub fn offset_at_utc(name: &str, utc_secs: i64) -> Result<i16, ZoneError> {
    let zone = zone_of(name).ok_or(ZoneError::Unknown)?;
    let year = civil_from_days(utc_secs.div_euclid(86_400)).0;
    if year < i64::from(zone.since) {
        return Err(ZoneError::BeforeRules);
    }
    match zone.rule {
        Rule::Fixed => Ok(zone.std_min),
        _ => {
            let (start, end) = transitions(zone, year);
            // Southern-hemisphere rules run from September to April across the
            // year boundary of the UTC date: January-April is the tail of the
            // rule that started the previous September.
            let daylight = if matches!(zone.rule, Rule::Chile | Rule::NewZealand) {
                utc_secs >= start || utc_secs < end
            } else {
                utc_secs >= start && utc_secs < end
            };
            if daylight {
                Ok(zone.dst_min)
            } else {
                Ok(zone.std_min)
            }
        }
    }
}

/// The instant and the offset of a **local** wall-clock time in a zone.
///
/// `local_secs` is seconds since 1970-01-01T00:00:00 **of the local clock**,
/// as a naive timestamp. The result is `(utc_secs, offset_min)`.
pub fn resolve_local(
    name: &str,
    local_secs: i64,
    on_gap: OnGap,
    on_fold: OnFold,
) -> Result<(i64, i16), ZoneError> {
    let zone = zone_of(name).ok_or(ZoneError::Unknown)?;
    let year = civil_from_days(local_secs.div_euclid(86_400)).0;
    if year < i64::from(zone.since) {
        return Err(ZoneError::BeforeRules);
    }
    if zone.rule == Rule::Fixed {
        let offset = zone.std_min;
        return Ok((local_secs - i64::from(offset) * 60, offset));
    }
    // Every offset the zone can have, most eastern first.
    let mut candidates: Vec<(i64, i16)> = Vec::with_capacity(2);
    for offset in [zone.dst_min, zone.std_min] {
        let utc = local_secs - i64::from(offset) * 60;
        if offset_at_utc(name, utc)? == offset {
            candidates.push((utc, offset));
        }
    }
    candidates.sort();
    candidates.dedup();
    match candidates.len() {
        1 => Ok(candidates[0]),
        0 => match on_gap {
            OnGap::Error => Err(ZoneError::Gap),
            OnGap::ShiftForward => {
                // Move the time forward by the length of the gap; the shifted
                // time is an ordinary local time of the daylight period.
                let shifted = local_secs + i64::from(zone.dst_min - zone.std_min) * 60;
                resolve_local(name, shifted, OnGap::Error, OnFold::Error)
            }
        },
        _ => match on_fold {
            OnFold::Error => Err(ZoneError::Fold),
            OnFold::Earlier => Ok(candidates[0]),
            OnFold::Later => Ok(candidates[candidates.len() - 1]),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(year: i64, month: u32, day: u32, hour: i64, minute: i64) -> i64 {
        days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60
    }

    #[test]
    fn the_table_is_sorted_and_unique() {
        let mut names: Vec<&str> = ZONES.iter().map(|zone| zone.name).collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count, "a zone is listed twice");
    }

    #[test]
    fn utc_is_the_identity() {
        let (utc, offset) =
            resolve_local("UTC", 1_700_000_000, OnGap::Error, OnFold::Error).unwrap();
        assert_eq!((utc, offset), (1_700_000_000, 0));
        assert!(is_known("Z"));
        assert!(!is_known("Mars/Olympus"));
    }

    #[test]
    fn new_york_switches_on_the_second_sunday_of_march() {
        // 2024-03-10 02:00 EST → 03:00 EDT.
        let before = local(2024, 3, 10, 1, 59);
        let (utc, offset) =
            resolve_local("America/New_York", before, OnGap::Error, OnFold::Error).unwrap();
        assert_eq!(offset, -300);
        assert_eq!(utc, before + 300 * 60);
        let after = local(2024, 3, 10, 3, 0);
        let (utc, offset) =
            resolve_local("America/New_York", after, OnGap::Error, OnFold::Error).unwrap();
        assert_eq!(offset, -240);
        assert_eq!(utc, after + 240 * 60);
    }

    #[test]
    fn a_skipped_local_time_is_a_gap() {
        // 2024-03-10 02:30 does not exist in New York.
        let skipped = local(2024, 3, 10, 2, 30);
        assert_eq!(
            resolve_local("America/New_York", skipped, OnGap::Error, OnFold::Error),
            Err(ZoneError::Gap)
        );
        let (utc, offset) = resolve_local(
            "America/New_York",
            skipped,
            OnGap::ShiftForward,
            OnFold::Error,
        )
        .unwrap();
        assert_eq!(offset, -240);
        assert_eq!(utc, local(2024, 3, 10, 3, 30) + 240 * 60);
    }

    #[test]
    fn a_repeated_local_time_is_a_fold() {
        // 2024-11-03 01:30 happens twice in New York.
        let repeated = local(2024, 11, 3, 1, 30);
        assert_eq!(
            resolve_local("America/New_York", repeated, OnGap::Error, OnFold::Error),
            Err(ZoneError::Fold)
        );
        let (earlier, _) =
            resolve_local("America/New_York", repeated, OnGap::Error, OnFold::Earlier).unwrap();
        let (later, _) =
            resolve_local("America/New_York", repeated, OnGap::Error, OnFold::Later).unwrap();
        assert_eq!(later - earlier, 3_600);
        assert_eq!(earlier, repeated + 240 * 60);
    }

    #[test]
    fn madrid_switches_on_the_last_sunday_of_march_at_0100_utc() {
        // 2024-03-31 01:00 UTC → 03:00 CEST.
        let before = local(2024, 3, 31, 1, 59);
        let (_, offset) =
            resolve_local("Europe/Madrid", before, OnGap::Error, OnFold::Error).unwrap();
        assert_eq!(offset, 60);
        let after = local(2024, 3, 31, 3, 0);
        let (_, offset) =
            resolve_local("Europe/Madrid", after, OnGap::Error, OnFold::Error).unwrap();
        assert_eq!(offset, 120);
    }

    #[test]
    fn a_local_time_before_the_rule_is_refused() {
        let old = local(2005, 7, 1, 12, 0);
        assert_eq!(
            resolve_local("America/New_York", old, OnGap::Error, OnFold::Error),
            Err(ZoneError::BeforeRules)
        );
        // A fixed zone has no first year.
        assert!(resolve_local("Asia/Tokyo", old, OnGap::Error, OnFold::Error).is_ok());
    }
}
