//! `tests/vectors/tz.jsonl` must match the pinned time-zone rules
//! (docs/21 §0.4.2, §5; H-211, H-258).
//!
//! The vectors are the arbiter between the transformer, Auditor 2 and
//! `verifier-py`: the three implementations embed the same rules, never the
//! tzdata of the machine they run on.

use crucible_core::timefmt::{civil_from_days, days_from_civil};
use crucible_core::tz::{resolve_local, OnFold, OnGap, ZoneError, TZDB_VERSION};
use serde_json::Value as Json;

fn vectors_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("vectors")
}

fn read_lines(name: &str) -> Vec<Json> {
    let path = vectors_dir().join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("read {}", path.display()));
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .collect()
}

/// Seconds of a naive local `YYYY-MM-DDTHH:MM:SS`.
fn local_secs(text: &str) -> i64 {
    let (date, time) = text.split_once('T').expect("a local timestamp");
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next().unwrap().parse().unwrap();
    let month: u32 = date_parts.next().unwrap().parse().unwrap();
    let day: u32 = date_parts.next().unwrap().parse().unwrap();
    assert!(date_parts.next().is_none());
    let mut time_parts = time.split(':');
    let hour: i64 = time_parts.next().unwrap().parse().unwrap();
    let minute: i64 = time_parts.next().unwrap().parse().unwrap();
    let second: i64 = time_parts.next().unwrap().parse().unwrap();
    assert!(time_parts.next().is_none());
    days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second
}

/// `YYYY-MM-DDTHH:MM:SSZ` of an instant.
fn utc_text(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        (rest % 3_600) / 60,
        rest % 60
    )
}

fn policy_gap(name: &str) -> OnGap {
    match name {
        "error" => OnGap::Error,
        "shift_forward" => OnGap::ShiftForward,
        other => panic!("unknown on_gap {other}"),
    }
}

fn policy_fold(name: &str) -> OnFold {
    match name {
        "error" => OnFold::Error,
        "earlier" => OnFold::Earlier,
        "later" => OnFold::Later,
        other => panic!("unknown on_fold {other}"),
    }
}

fn error_name(error: ZoneError) -> &'static str {
    match error {
        ZoneError::Unknown => "unknown",
        ZoneError::BeforeRules => "before_rules",
        ZoneError::Gap => "gap",
        ZoneError::Fold => "fold",
    }
}

#[test]
fn every_pinned_zone_vector_matches() {
    let vectors = read_lines("tz.jsonl");
    assert!(!vectors.is_empty(), "tz.jsonl must hold the pinned vectors");
    for vector in vectors {
        let zone = vector["zone"].as_str().expect("zone");
        let local = local_secs(vector["local"].as_str().expect("local"));
        let on_gap = policy_gap(vector["on_gap"].as_str().expect("on_gap"));
        let on_fold = policy_fold(vector["on_fold"].as_str().expect("on_fold"));
        match resolve_local(zone, local, on_gap, on_fold) {
            Ok((secs, offset)) => {
                assert_eq!(
                    vector["error"].as_str(),
                    None,
                    "vector {vector} expects an error"
                );
                assert_eq!(
                    utc_text(secs),
                    vector["utc"].as_str().expect("utc"),
                    "utc of {vector}"
                );
                assert_eq!(
                    i64::from(offset),
                    vector["offset_min"].as_i64().expect("offset_min"),
                    "offset of {vector}"
                );
            }
            Err(error) => {
                assert_eq!(
                    Some(error_name(error)),
                    vector["error"].as_str(),
                    "error of {vector}"
                );
            }
        }
    }
}

#[test]
fn the_pinned_version_is_declared() {
    assert_eq!(TZDB_VERSION, "2025b");
    assert!(crucible_core::tz::is_known("Europe/Madrid"));
    assert!(!crucible_core::tz::is_known("Mars/Olympus"));
    assert!(crucible_core::tz::known_zones().count() > 40);
}
