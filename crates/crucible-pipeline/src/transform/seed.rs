//! The rulepack seed: `crucible.rulepack_seed.v1`, the compact form a mapping
//! template may carry next to it instead of a rulepack directory (docs/13 §2).
//!
//! A seed holds a list of date rules, a list of sentinels and a set of exact
//! unit conversions. The loader writes them out as the rulepack directory the
//! regular reader consumes, so the two forms cannot drift: the seed is
//! **expanded**, never interpreted twice.
//!
//! Nothing is invented: a date rule of the seed becomes one rule file, a
//! sentinel becomes an entry of `sentinels.toml`, and a unit conversion becomes
//! one `[[unit]]` entry of `units.toml`.

use std::fmt::Write as _;
use std::path::Path;

use crucible_core::error::{CrucibleError, ErrorCode, Result};

/// The schema tag of a seed.
pub const SCHEMA: &str = "crucible.rulepack_seed.v1";

/// One date rule of the seed.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct SeedDateRule {
    /// The rule identifier.
    pub id: String,
    /// The detection pattern, in the dialect of docs/21 §0.4.
    pub detect: String,
    /// `dmy` or `mdy`.
    pub order: String,
    /// The month names, when the pattern names months.
    #[serde(default)]
    pub months: Vec<String>,
    /// The tokens that stand for an unknown day, month or year.
    #[serde(default)]
    pub unknown_tokens: UnknownTokens,
}

/// The tokens that stand for an unknown part.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct UnknownTokens {
    /// Unknown day.
    #[serde(default)]
    pub day: Vec<String>,
    /// Unknown month.
    #[serde(default)]
    pub month: Vec<String>,
    /// Unknown year.
    #[serde(default)]
    pub year: Vec<String>,
}

/// One sentinel of the seed.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct SeedSentinel {
    /// The column, `"<object>.<column>"`.
    pub column: String,
    /// The values.
    pub values: Vec<String>,
    /// `null` or `empty`.
    pub to: String,
    /// The decision that approved it.
    #[serde(default)]
    pub policy: Option<String>,
}

/// One exact unit conversion of the seed.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct SeedUnit {
    /// The canonical code.
    pub canonical: String,
    /// The scale of the result.
    pub scale: u8,
    /// `HALF_EVEN` or `HALF_UP`.
    pub rounding: String,
    /// The source code to the exact factor.
    pub from: std::collections::BTreeMap<String, String>,
}

/// The seed document.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Seed {
    /// The schema tag; a seed with another tag is refused.
    #[serde(default)]
    pub schema: String,
    /// The source profile.
    #[serde(default)]
    pub profile: String,
    /// The date rules.
    #[serde(default)]
    pub date_rules: Vec<SeedDateRule>,
    /// The sentinels.
    #[serde(default)]
    pub sentinels: Vec<SeedSentinel>,
    /// The exact unit conversions, by analyte.
    #[serde(default)]
    pub units: std::collections::BTreeMap<String, SeedUnit>,
}

/// Reads a seed and writes it out as a rulepack directory.
///
/// The directory is created under `directory`; the caller owns it. The digest
/// fields of the manifest are left out: the seed is the source of truth and the
/// files it writes are derived, so a digest over them would only have to be
/// recomputed on every expansion.
pub fn expand(seed_path: &Path, directory: &Path) -> Result<()> {
    let text = std::fs::read_to_string(seed_path)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("rulepack seed: the file"))?;
    let seed: Seed = serde_json::from_str(&text).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("rulepack seed: the document")
    })?;
    if !seed.schema.is_empty() && !seed.schema.starts_with(SCHEMA) {
        return Err(CrucibleError::new(ErrorCode::SchemaViolation)
            .with_address("rulepack seed: the schema tag"));
    }
    std::fs::create_dir_all(directory.join("rules")).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("rulepack seed: the rules directory")
    })?;

    // 1. One file per date rule, in seed order; the priority grows with the
    //    position so that the reader's sort is stable and total.
    let mut manifest_rules = String::new();
    for (index, rule) in seed.date_rules.iter().enumerate() {
        let file = format!("rules/{:03}-{}.toml", index + 1, rule.id);
        let unknown_parts = unknown_parts_of(&rule.unknown_tokens);
        let mut out = String::new();
        let _ = writeln!(out, "id             = {:?}", rule.id);
        let _ = writeln!(out, "version        = 1");
        let _ = writeln!(out, "class          = \"date\"");
        let _ = writeln!(out, "priority       = {}", 100 + index as i64);
        let _ = writeln!(
            out,
            "detect         = {{ kind = \"regex\", pattern = {} }}",
            toml_string(&capturable_pattern(&rule.detect))
        );
        let month_names = if rule.months.is_empty() {
            String::new()
        } else {
            "en-upper-3".to_string()
        };
        let mut parse = format!("kind = \"date\", order = {:?}", rule.order);
        if !month_names.is_empty() {
            let _ = write!(parse, ", month_names = {:?}", month_names);
        }
        let mut tokens: Vec<String> = Vec::new();
        tokens.extend(rule.unknown_tokens.day.iter().cloned());
        tokens.extend(rule.unknown_tokens.month.iter().cloned());
        tokens.extend(rule.unknown_tokens.year.iter().cloned());
        if !tokens.is_empty() {
            let list: Vec<String> = tokens.iter().map(|token| toml_string(token)).collect();
            let _ = write!(parse, ", unknown_tokens = [{}]", list.join(", "));
            let parts: Vec<String> = unknown_parts.iter().map(|part| toml_string(part)).collect();
            let _ = write!(parse, ", unknown_parts = [{}]", parts.join(", "));
        }
        let _ = writeln!(out, "parse          = {{ {parse} }}");
        let _ = writeln!(out, "shape_total    = true");
        std::fs::write(directory.join(&file), out).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("rulepack seed: a rule file")
        })?;
        let _ = writeln!(
            manifest_rules,
            "    {{ \"id\": {}, \"file\": {} }},",
            json_string(&rule.id),
            json_string(&file)
        );
    }

    // 2. The manifest. The trailing comma of the last rule is dropped.
    let rules = manifest_rules.trim_end().trim_end_matches(',').to_string();
    let mut manifest = String::from("{\n");
    let _ = writeln!(manifest, "  \"name\": {},", json_string(&seed.profile));
    let _ = writeln!(manifest, "  \"version\": 1,");
    let _ = writeln!(manifest, "  \"rules\": [");
    let _ = writeln!(manifest, "{rules}");
    let _ = writeln!(manifest, "  ]");
    let _ = writeln!(manifest, "}}");
    std::fs::write(directory.join("manifest.json"), manifest).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("rulepack seed: manifest.json")
    })?;

    // 3. The sentinels: a per-column list, and `to` is carried as a comment
    //    because the reader only needs the values.
    let mut sentinels =
        String::from("[global]\nvalues = []\n\n[global_pending]\nvalues = []\n\n[per_column]\n");
    for sentinel in &seed.sentinels {
        let values: Vec<String> = sentinel
            .values
            .iter()
            .map(|value| toml_string(value))
            .collect();
        let _ = writeln!(
            sentinels,
            "{} = [{}]   # to = {} policy = {}",
            toml_string(&sentinel.column),
            values.join(", "),
            sentinel.to,
            sentinel.policy.clone().unwrap_or_default()
        );
    }
    std::fs::write(directory.join("sentinels.toml"), sentinels).map_err(|_| {
        CrucibleError::new(ErrorCode::Io).with_address("rulepack seed: sentinels.toml")
    })?;

    // 4. The units: one `[[unit]]` entry per (analyte, source code).
    let mut units = String::from("# Expanded from a rulepack seed; factors are exact decimals.\n");
    for (analyte, unit) in &seed.units {
        for (from, factor) in &unit.from {
            let _ = writeln!(units, "[[unit]]");
            let _ = writeln!(units, "canonical = {}", toml_string(&unit.canonical));
            let _ = writeln!(units, "from      = {}", toml_string(from));
            let _ = writeln!(units, "analyte   = {}", toml_string(analyte));
            let _ = writeln!(units, "factor    = {}", toml_string(factor));
            let _ = writeln!(units, "scale     = {}", unit.scale);
            let _ = writeln!(units, "rounding  = {}", toml_string(&unit.rounding));
            let _ = writeln!(units);
        }
    }
    std::fs::write(directory.join("units.toml"), units)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("rulepack seed: units.toml"))?;
    // 5. The human-declared ranges may live in a `ranges.toml` next to the
    //    seed (docs/13 §5): copy it as the expanded rulepack's ranges.
    if let Some(parent) = seed_path.parent() {
        let ranges = parent.join("ranges.toml");
        if ranges.is_file() {
            let bytes = std::fs::read(&ranges).map_err(|_| {
                CrucibleError::new(ErrorCode::Io).with_address("rulepack seed: ranges.toml")
            })?;
            std::fs::write(directory.join("ranges.toml"), bytes).map_err(|_| {
                CrucibleError::new(ErrorCode::Io).with_address("rulepack seed: ranges.toml")
            })?;
        }
        let required = parent.join("required.toml");
        if required.is_file() {
            let bytes = std::fs::read(&required).map_err(|_| {
                CrucibleError::new(ErrorCode::Io).with_address("rulepack seed: required.toml")
            })?;
            std::fs::write(directory.join("required.toml"), bytes).map_err(|_| {
                CrucibleError::new(ErrorCode::Io).with_address("rulepack seed: required.toml")
            })?;
        }
    }
    Ok(())
}

/// The number of capture groups of a pattern of the dialect of docs/21 section
/// 0.4: an unescaped `(` that does not open a `(?:`, `(?=` or `(?<!` group.
fn capture_groups(pattern: &str) -> usize {
    let bytes: Vec<char> = pattern.chars().collect();
    let mut count = 0;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == '\\' {
            index += 2;
            continue;
        }
        if bytes[index] == '(' {
            if bytes.get(index + 1) == Some(&'?') {
                index += 2;
                continue;
            }
            count += 1;
        }
        index += 1;
    }
    count
}

/// The detection pattern of a seed rule, with the year **capturable**.
///
/// A seed's `detect` is a detection pattern: it may leave the year outside a
/// capture group (`^(\\d{2}|UN) (JAN|…) \\d{4}$`). A date rule reads its three
/// parts from three capture groups in the order of `order`, so the expander
/// wraps a trailing bare year token. A pattern that does not end in a bare
/// `\\d{4}` and does not already carry three groups is left alone: the rule then
/// reports `PLAN_INADEQUATE` on the first value, which is visible, instead of
/// being guessed at.
fn capturable_pattern(pattern: &str) -> String {
    if capture_groups(pattern) >= 3 {
        return pattern.to_string();
    }
    let suffix = "\\d{4}$";
    match pattern.strip_suffix(suffix) {
        Some(prefix) => format!("{prefix}(\\d{{4}})$"),
        None => pattern.to_string(),
    }
}

/// The parts a rule may leave unknown, in the order docs/13 writes them.
fn unknown_parts_of(tokens: &UnknownTokens) -> Vec<&'static str> {
    let mut out = Vec::new();
    if !tokens.day.is_empty() {
        out.push("day");
    }
    if !tokens.month.is_empty() {
        out.push("month");
    }
    if !tokens.year.is_empty() {
        out.push("year");
    }
    out
}

/// A TOML basic string.
fn toml_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// A JSON string.
fn json_string(text: &str) -> String {
    toml_string(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_expands_to_a_rulepack_the_reader_accepts() {
        let seed = std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/A_control/template/rulepack_seed.json"
        ));
        let directory = std::env::temp_dir().join("crucible-rulepack-seed-test");
        let _ = std::fs::remove_dir_all(&directory);
        expand(seed, &directory).expect("the seed expands");
        let rulepack = crate::transform::rulepack::Rulepack::load(&directory)
            .expect("the expanded rulepack loads");
        let rule = rulepack
            .rule("date-dd-mon-yyyy-un")
            .expect("the rule is there");
        assert_eq!(rule.id, "date-dd-mon-yyyy-un");
        // The sentinel of the seed is a per-column list of the reader.
        assert_eq!(
            rulepack.sentinels.of("LB.LBORRESU"),
            &["NO UNITS".to_string()][..]
        );
    }

    #[test]
    fn a_bare_year_token_becomes_a_capture_group() {
        let seed = "^(0[1-9]|[12][0-9]|3[01]|UN) (JAN|UNK) \\d{4}$";
        assert_eq!(capture_groups(seed), 2);
        assert_eq!(
            capturable_pattern(seed),
            "^(0[1-9]|[12][0-9]|3[01]|UN) (JAN|UNK) (\\d{4})$"
        );
        assert_eq!(capture_groups(&capturable_pattern(seed)), 3);
        // A pattern that already captures the year is left alone.
        let full = "^(0[1-9]|UN) (JAN|UNK) (\\d{4})$";
        assert_eq!(capturable_pattern(full), full);
    }

    #[test]
    fn an_unknown_schema_tag_is_refused() {
        let directory = std::env::temp_dir().join("crucible-rulepack-seed-bad");
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("the directory");
        let seed = directory.join("seed.json");
        std::fs::write(
            &seed,
            r#"{"schema": "something.else.v1", "date_rules": [], "sentinels": [], "units": {}}"#,
        )
        .expect("written");
        let error = expand(&seed, &directory.join("out")).expect_err("the tag is wrong");
        assert_eq!(error.code, ErrorCode::SchemaViolation);
    }
}
