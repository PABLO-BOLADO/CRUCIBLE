//! Text helpers: the whitespace set of docs/21 §0.3, `trim` and the canonical
//! `cast → text` forms of §3.1.

use super::decimal::decimal_text;
use crucible_core::canonical::{nfc, Value, NAIVE_OFFSET};
use crucible_core::timefmt::civil_from_days;

/// Which edge `trim` removes (docs/21 §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// Both edges.
    Both,
    /// The left edge.
    Left,
    /// The right edge.
    Right,
}

impl Side {
    /// The identifier used in the plan.
    pub const fn as_str(self) -> &'static str {
        match self {
            Side::Both => "both",
            Side::Left => "left",
            Side::Right => "right",
        }
    }

    /// Parses the identifier.
    pub fn parse(text: &str) -> Option<Side> {
        match text {
            "both" => Some(Side::Both),
            "left" => Some(Side::Left),
            "right" => Some(Side::Right),
            _ => None,
        }
    }
}

/// `true` for the 25 code points of the Unicode `White_Space` property pinned
/// by the engine (docs/21 §0.3). The list is embedded, never delegated to a
/// library's `isspace`.
pub fn is_whitespace(ch: char) -> bool {
    crucible_core::canonical::WHITE_SPACE.contains(&ch)
}

/// `true` when every code point of `text` is whitespace and there is at least
/// one.
pub fn is_whitespace_only(text: &str) -> bool {
    !text.is_empty() && text.chars().all(is_whitespace)
}

/// Removes the whitespace code points of one or both edges.
pub fn trim(text: &str, side: Side) -> &str {
    let start = match side {
        Side::Left | Side::Both => text
            .char_indices()
            .find(|(_, ch)| !is_whitespace(*ch))
            .map(|(index, _)| index)
            .unwrap_or(text.len()),
        Side::Right => 0,
    };
    let end = match side {
        Side::Right | Side::Both => text
            .char_indices()
            .rev()
            .find(|(_, ch)| !is_whitespace(*ch))
            .map(|(index, ch)| index + ch.len_utf8())
            .unwrap_or(start),
        Side::Left => text.len(),
    };
    &text[start..end.max(start)]
}

/// Why a value has no text form (docs/21 §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoText {
    /// `NULL` is propagated (docs/21 §0.1).
    Null,
    /// `EMPTY` is propagated by `cast → text`; `concat` counts it as `""`.
    Empty,
    /// `SENTINEL` is propagated.
    Sentinel,
    /// `ERROR` is propagated.
    Error,
    /// `BINARY` and `REFERENCE` are not converted: the plan does not compile.
    NotConvertible,
}

/// The canonical text of a value (docs/21 §3.1).
pub fn text_of(value: &Value) -> Result<String, NoText> {
    match value {
        Value::Null => Err(NoText::Null),
        Value::Empty => Err(NoText::Empty),
        Value::Sentinel => Err(NoText::Sentinel),
        Value::Error => Err(NoText::Error),
        Value::Whitespace(text) => Ok(text.clone()),
        Value::Text(text) => Ok(nfc(text)),
        Value::Integer(v) => Ok(v.to_string()),
        Value::Decimal { scale, value } => Ok(decimal_text(*scale, *value)),
        Value::Date(days) => Ok(date_text(*days)),
        Value::Instant {
            secs,
            nanos,
            offset_min,
        } => Ok(instant_text(*secs, *nanos, *offset_min)),
        Value::Boolean(v) => Ok(if *v {
            "true".to_string()
        } else {
            "false".to_string()
        }),
        Value::List(items) => {
            // A JSON array in JCS form, in the list's canonical order.
            let mut normalized: Vec<String> = items.iter().map(|item| nfc(item)).collect();
            normalized.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            normalized.dedup();
            let quoted: Vec<String> = normalized
                .iter()
                .map(|item| format!("\"{}\"", escape_json(item)))
                .collect();
            Ok(format!("[{}]", quoted.join(",")))
        }
        Value::Binary(_) | Value::Reference { .. } => Err(NoText::NotConvertible),
    }
}

/// `YYYY-MM-DD`, four-digit year (docs/21 §3.1).
pub fn date_text(days: i32) -> String {
    let (year, month, day) = civil_from_days(i64::from(days));
    format!("{year:04}-{month:02}-{day:02}")
}

/// `YYYY-MM-DDTHH:MM:SS`, the fraction only when it is not zero and without
/// trailing zeros, `Z` when the offset is 0, `±HH:MM` otherwise, and nothing
/// when the instant has no zone (docs/21 §3.1).
pub fn instant_text(secs: i64, nanos: u32, offset_min: i16) -> String {
    let offset_seconds = if offset_min == NAIVE_OFFSET {
        0
    } else {
        i64::from(offset_min) * 60
    };
    let local = secs + offset_seconds;
    let days = local.div_euclid(86_400);
    let seconds_of_day = local.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3600;
    let minute = (seconds_of_day % 3600) / 60;
    let second = seconds_of_day % 60;
    let mut out = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}");
    if nanos != 0 {
        let fraction = format!("{nanos:09}");
        out.push('.');
        out.push_str(fraction.trim_end_matches('0'));
    }
    match offset_min {
        NAIVE_OFFSET => {}
        0 => out.push('Z'),
        other => {
            let sign = if other < 0 { '-' } else { '+' };
            let absolute = i32::from(other).abs();
            out.push(sign);
            out.push_str(&format!("{:02}:{:02}", absolute / 60, absolute % 60));
        }
    }
    out
}

/// The minimal JSON escaping of a string, as JCS requires.
fn escape_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if (other as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", other as u32)),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_is_the_pinned_list() {
        assert_eq!(crucible_core::canonical::WHITE_SPACE.len(), 25);
        assert!(is_whitespace('\u{00A0}'));
        assert!(is_whitespace('\u{3000}'));
        assert!(
            !is_whitespace('\u{200B}'),
            "zero width space is not White_Space"
        );
        assert!(is_whitespace_only(" \t\n"));
        assert!(!is_whitespace_only(""));
        assert!(!is_whitespace_only(" a "));
    }

    #[test]
    fn trim_removes_the_edges_only() {
        assert_eq!(trim("  a b  ", Side::Both), "a b");
        assert_eq!(trim("  a b  ", Side::Left), "a b  ");
        assert_eq!(trim("  a b  ", Side::Right), "  a b");
        assert_eq!(trim("\u{00A0}\u{3000}x", Side::Both), "x");
        assert_eq!(trim("   ", Side::Both), "");
        assert_eq!(trim("", Side::Both), "");
    }

    #[test]
    fn the_canonical_text_forms_of_docs_21_3_1() {
        assert_eq!(text_of(&Value::Integer(42)).unwrap(), "42");
        assert_eq!(text_of(&Value::Integer(-7)).unwrap(), "-7");
        assert_eq!(
            text_of(&Value::Decimal {
                scale: 2,
                value: 720
            })
            .unwrap(),
            "7.20"
        );
        assert_eq!(
            text_of(&Value::Decimal {
                scale: 2,
                value: -50
            })
            .unwrap(),
            "-0.50"
        );
        assert_eq!(
            text_of(&Value::Decimal { scale: 0, value: 5 }).unwrap(),
            "5"
        );
        // 1987-03-14 is 6281 days after the epoch; year 99 is 0099-01-02.
        assert_eq!(text_of(&Value::Date(6281)).unwrap(), "1987-03-14");
        let year_99 = crucible_core::timefmt::days_from_civil(99, 1, 2) as i32;
        assert_eq!(text_of(&Value::Date(year_99)).unwrap(), "0099-01-02");
        assert_eq!(text_of(&Value::Boolean(true)).unwrap(), "true");
        assert_eq!(text_of(&Value::Text("  ".into())).unwrap(), "  ");
        assert_eq!(text_of(&Value::Whitespace("  ".into())).unwrap(), "  ");
        assert_eq!(text_of(&Value::Empty), Err(NoText::Empty));
        assert_eq!(text_of(&Value::Null), Err(NoText::Null));
        assert_eq!(
            text_of(&Value::Binary(vec![1])),
            Err(NoText::NotConvertible)
        );
        assert_eq!(
            text_of(&Value::List(vec!["M".into(), "F".into(), "M".into()])).unwrap(),
            "[\"F\",\"M\"]"
        );
    }

    #[test]
    fn instants_print_the_documented_forms() {
        // 1987-03-14T08:30:00Z
        let secs = 6281 * 86_400 + 8 * 3600 + 30 * 60;
        assert_eq!(instant_text(secs, 0, 0), "1987-03-14T08:30:00Z");
        // A fraction without trailing zeros and an offset.
        assert_eq!(
            instant_text(secs, 500_000_000, 60),
            "1987-03-14T09:30:00.5+01:00"
        );
        // Zoneless: nothing after the seconds.
        assert_eq!(instant_text(secs, 0, NAIVE_OFFSET), "1987-03-14T08:30:00");
        // A negative offset.
        assert_eq!(instant_text(secs, 0, -300), "1987-03-14T03:30:00-05:00");
        // A nanosecond fraction keeps its significant digits only.
        assert_eq!(instant_text(secs, 1_000, 0), "1987-03-14T08:30:00.000001Z");
    }
}
