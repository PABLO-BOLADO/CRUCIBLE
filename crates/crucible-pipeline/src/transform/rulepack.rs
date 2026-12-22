//! The rulepack: ordered rules, sentinels, units and ranges (docs/13).
//!
//! A rulepack lives under the data root, encrypted (docs/13 §2.1); this module
//! reads the **decrypted directory** the engine hands it, which for the test
//! sets is `testdata/<set>/rulepack/`.
//!
//! * **Order** is ascending `priority`, ties broken by `id` in byte order
//!   (docs/13 §3.1): without it the rulepack is not deterministic.
//! * A rule's `detect` is a pattern of the dialect of docs/21 §0.4 (or a
//!   numeric test); `parse` says how the captured parts become a value.
//! * `sentinels.toml`, `units.toml` and `ranges.toml` are what the human
//!   declares; `enums.toml` may be empty because the mapping tables can come
//!   from a mapping template (docs/13 §11).
//! * `required.toml` lists the source columns a row must not leave empty and
//!   `subject_shapes.toml` the accepted shapes of the subject key, when the
//!   study declares them (both optional).

use super::regex_dialect::Pattern;
use super::text::Side;
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::{Hash, PlainHasher};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

/// What a rule detects.
#[derive(Debug, Clone)]
pub enum Detect {
    /// A pattern of the dialect, compiled once at load.
    Regex(Pattern),
    /// A numeric value (an Excel or SAS serial).
    Numeric,
}

/// The order of the parts a date rule captures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateOrder {
    /// Day, month, year.
    Dmy,
    /// Month, day, year.
    Mdy,
    /// Year, month, day.
    Ymd,
}

impl DateOrder {
    /// Parses the identifier.
    pub fn parse(text: &str) -> Option<DateOrder> {
        match text {
            "dmy" => Some(DateOrder::Dmy),
            "mdy" => Some(DateOrder::Mdy),
            "ymd" => Some(DateOrder::Ymd),
            _ => None,
        }
    }
}

/// A part of a date that may be unknown (docs/13 §3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatePart {
    /// The day.
    Day,
    /// The month.
    Month,
    /// The year.
    Year,
}

impl DatePart {
    /// Parses the identifier.
    pub fn parse(text: &str) -> Option<DatePart> {
        match text {
            "day" => Some(DatePart::Day),
            "month" => Some(DatePart::Month),
            "year" => Some(DatePart::Year),
            _ => None,
        }
    }
}

/// How a rule turns a matched value into a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parse {
    /// A calendar date from the captured parts.
    Date {
        /// Order of the captured groups.
        order: DateOrder,
        /// Identifier of the month-name table, when the month is a name.
        month_names: Option<String>,
        /// Tokens that mean "unknown" (docs/13 §3.2).
        unknown_tokens: Vec<String>,
        /// The parts that may be unknown.
        unknown_parts: Vec<DatePart>,
    },
    /// A SAS date: days since the epoch.
    SasDate {
        /// The epoch, `YYYY-MM-DD`.
        epoch: String,
    },
    /// A SAS datetime: seconds since the epoch, interpreted in a zone.
    SasDatetime {
        /// The epoch, `YYYY-MM-DDTHH:MM:SS`.
        epoch: String,
        /// `seconds`.
        unit: String,
        /// The zone, or `site`.
        zone: String,
    },
}

/// What a text rule does with a match (docs/13 §3, `ascii-hyphen`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replace {
    /// The replacement text.
    pub with: String,
    /// `each` or `none`.
    pub report: String,
}

/// The class of a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleClass {
    /// A date rule.
    Date,
    /// A timestamp rule.
    Timestamp,
    /// A text rule.
    Text,
    /// A number rule.
    Number,
}

impl RuleClass {
    /// Parses the identifier.
    pub fn parse(text: &str) -> Option<RuleClass> {
        match text {
            "date" => Some(RuleClass::Date),
            "timestamp" => Some(RuleClass::Timestamp),
            "text" => Some(RuleClass::Text),
            "number" => Some(RuleClass::Number),
            _ => None,
        }
    }
}

/// One rule of the rulepack (docs/13 §3).
#[derive(Debug, Clone)]
pub struct Rule {
    /// Stable identifier.
    pub id: String,
    /// Version of the rule.
    pub version: u32,
    /// Class of the rule.
    pub class: RuleClass,
    /// Lower is tried first.
    pub priority: i64,
    /// What the rule detects.
    pub detect: Detect,
    /// How a match becomes a value, when the rule parses.
    pub parse: Option<Parse>,
    /// The rules this one conflicts with (docs/13 §3.1).
    pub conflicts_with: Vec<String>,
    /// What a text rule replaces.
    pub replace: Option<Replace>,
    /// The locale the rule depends on.
    pub locale: Option<String>,
    /// `true` when the result depends only on the shape (docs/04 §1.5.1).
    pub shape_total: bool,
}

/// The approved sentinel lists (docs/13 §4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sentinels {
    /// The global list.
    pub global: Vec<String>,
    /// Proposed values that are not approved yet.
    pub global_pending: Vec<String>,
    /// Per column, `"<object>.<column>"`.
    pub per_column: BTreeMap<String, Vec<String>>,
}

impl Sentinels {
    /// The approved sentinels of a column: its own list when it has one, the
    /// global list otherwise.
    pub fn of(&self, column: &str) -> &[String] {
        self.per_column
            .get(column)
            .map(Vec::as_slice)
            .unwrap_or(&self.global)
    }
}

/// One exact unit conversion (docs/13 §5.1).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct UnitEntry {
    /// The canonical unit.
    pub canonical: String,
    /// The unit as the source writes it.
    pub from: String,
    /// The analyte the conversion applies to.
    pub analyte: String,
    /// The factor as an exact decimal text, never a float.
    pub factor: String,
    /// Scale of the result.
    pub scale: u8,
    /// Rounding of the result.
    pub rounding: String,
}

/// One soft range declared by the human (docs/13 §5).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RangeEntry {
    /// `"<object>.<column>"`.
    pub column: String,
    /// Lower bound, as an exact decimal or ISO date text.
    pub min: Option<String>,
    /// Upper bound, as an exact decimal or ISO date text.
    pub max: Option<String>,
    /// The unit of the bounds.
    pub unit: Option<String>,
    /// What a violation does (`PATTERN`).
    pub on_violation: String,
    /// Optional condition on other source columns of the same row
    /// (`{ "LBTESTCD" = "LBXSGL" }`): the range applies only when every named
    /// column has the given RAW text.
    #[serde(default)]
    pub when: std::collections::BTreeMap<String, String>,
}

/// A rulepack, loaded and ordered.
#[derive(Debug, Clone, Default)]
pub struct Rulepack {
    /// Name of the rulepack.
    pub name: String,
    /// Version of the rulepack.
    pub version: u32,
    /// The rules, ordered by `(priority, id)`.
    pub rules: Vec<Rule>,
    /// The approved sentinels.
    pub sentinels: Sentinels,
    /// The exact unit conversions.
    pub units: Vec<UnitEntry>,
    /// The declared ranges.
    pub ranges: Vec<RangeEntry>,
    /// The enum tables of `enums.toml`; the mapping template may add more.
    pub enums: BTreeMap<String, BTreeMap<String, String>>,
    /// Required source columns declared in `required.toml`.
    pub required: Vec<String>,
    /// Accepted shapes of the subject key declared in `subject_shapes.toml`
    /// (every digit replaced by `#`). Empty: the dominant shape of the pair
    /// decides (the default rule of `gate3/transform.rs`).
    pub subject_shapes: Vec<String>,
}

impl Rulepack {
    /// The rule of an id.
    pub fn rule(&self, id: &str) -> Option<&Rule> {
        self.rules.iter().find(|rule| rule.id == id)
    }

    /// The unit entry of `(from, analyte)`.
    pub fn unit(&self, from: &str, analyte: &str) -> Option<&UnitEntry> {
        self.units
            .iter()
            .find(|entry| entry.from == from && entry.analyte == analyte)
    }

    /// Loads a rulepack directory: `manifest.json`, the rule files it lists and
    /// the four declared files.
    pub fn load(directory: &Path) -> Result<Rulepack> {
        let text = std::fs::read_to_string(directory.join("manifest.json")).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("rulepack: manifest.json")
        })?;
        let manifest: Manifest = serde_json::from_str(&text).map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation).with_address("rulepack: manifest.json")
        })?;
        let mut rules = Vec::new();
        for entry in &manifest.rules {
            let rule_text = std::fs::read_to_string(directory.join(&entry.file)).map_err(|_| {
                CrucibleError::new(ErrorCode::Io).with_address("rulepack: a rule file")
            })?;
            let declared: RuleFile = toml::from_str(&rule_text).map_err(|_| {
                CrucibleError::new(ErrorCode::SchemaViolation).with_address("rulepack: a rule")
            })?;
            rules.push(declared.into_rule()?);
        }
        rules.sort_by(|left, right| {
            left.priority
                .cmp(&right.priority)
                .then_with(|| left.id.as_bytes().cmp(right.id.as_bytes()))
        });

        let sentinels = read_optional(directory, "sentinels.toml")?
            .map(|text| parse_sentinels(&text))
            .transpose()?
            .unwrap_or_default();
        let units = read_optional(directory, "units.toml")?
            .map(|text| parse_units(&text))
            .transpose()?
            .unwrap_or_default();
        let ranges = read_optional(directory, "ranges.toml")?
            .map(|text| parse_ranges(&text))
            .transpose()?
            .unwrap_or_default();
        let enums = read_optional(directory, "enums.toml")?
            .map(|text| parse_enums(&text))
            .transpose()?
            .unwrap_or_default();
        let required = read_optional(directory, "required.toml")?
            .map(|text| parse_required(&text))
            .transpose()?
            .unwrap_or_default();
        let subject_shapes = read_optional(directory, "subject_shapes.toml")?
            .map(|text| parse_subject_shapes(&text))
            .transpose()?
            .unwrap_or_default();

        Ok(Rulepack {
            name: manifest.name,
            version: manifest.version,
            rules,
            sentinels,
            units,
            ranges,
            enums,
            required,
            subject_shapes,
        })
    }

    /// `rulepack_hash`: BLAKE3 over the content of the files `load` reads
    /// (docs/20 §2, `inputs.rulepack_hash`).
    ///
    /// The digest covers `manifest.json`, every rule file it lists **in manifest
    /// order** and the four declared files, each as `length-prefixed name ‖
    /// presence ‖ length-prefixed bytes`. A file that is not there is part of
    /// the digest as an absent entry, so an empty `enums.toml` and no
    /// `enums.toml` are different rulepacks. The hash is the hash of what the
    /// run loaded, never a label.
    pub fn content_hash(directory: &Path) -> Result<Hash> {
        let text = std::fs::read_to_string(directory.join("manifest.json")).map_err(|_| {
            CrucibleError::new(ErrorCode::Io).with_address("rulepack: manifest.json")
        })?;
        let manifest: Manifest = serde_json::from_str(&text).map_err(|_| {
            CrucibleError::new(ErrorCode::SchemaViolation).with_address("rulepack: manifest.json")
        })?;
        let mut hasher = PlainHasher::new();
        feed_file(&mut hasher, "manifest.json", Some(text.as_bytes()));
        for entry in &manifest.rules {
            let bytes = std::fs::read(directory.join(&entry.file)).map_err(|_| {
                CrucibleError::new(ErrorCode::Io).with_address("rulepack: a rule file")
            })?;
            feed_file(&mut hasher, &entry.file, Some(&bytes));
        }
        for name in ["sentinels.toml", "units.toml", "ranges.toml", "enums.toml"] {
            let bytes = std::fs::read(directory.join(name)).ok();
            feed_file(&mut hasher, name, bytes.as_deref());
        }
        if let Ok(bytes) = std::fs::read(directory.join("required.toml")) {
            feed_file(&mut hasher, "required.toml", Some(&bytes));
        }
        if let Ok(bytes) = std::fs::read(directory.join("subject_shapes.toml")) {
            feed_file(&mut hasher, "subject_shapes.toml", Some(&bytes));
        }
        Ok(hasher.finish())
    }
}

/// One file of a rulepack into its content digest: `length-prefixed name ‖
/// presence ‖ length-prefixed bytes` (an absent file is a distinct entry).
fn feed_file(hasher: &mut PlainHasher, name: &str, bytes: Option<&[u8]>) {
    hasher.update(&(name.len() as u64).to_be_bytes());
    hasher.update(name.as_bytes());
    match bytes {
        Some(bytes) => {
            hasher.update(&[1u8]);
            hasher.update(&(bytes.len() as u64).to_be_bytes());
            hasher.update(bytes);
        }
        None => hasher.update(&[0u8]),
    }
}

#[derive(Debug, Deserialize)]
struct Manifest {
    name: String,
    version: u32,
    #[serde(default)]
    rules: Vec<ManifestRule>,
}

#[derive(Debug, Deserialize)]
struct ManifestRule {
    #[allow(dead_code)]
    id: String,
    file: String,
}

#[derive(Debug, Deserialize)]
struct RuleFile {
    id: String,
    version: u32,
    class: String,
    priority: i64,
    detect: DetectFile,
    #[serde(default)]
    parse: Option<ParseFile>,
    #[serde(default)]
    ambiguity: Option<AmbiguityFile>,
    #[serde(default)]
    replace: Option<ReplaceFile>,
    #[serde(default)]
    locale: Option<String>,
    #[serde(default)]
    shape_total: bool,
}

#[derive(Debug, Deserialize)]
struct DetectFile {
    kind: String,
    #[serde(default)]
    pattern: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ParseFile {
    kind: String,
    #[serde(default)]
    order: Option<String>,
    #[serde(default)]
    month_names: Option<String>,
    /// `month` is the spelling the generated rulepacks use for `month_names`
    /// (IMPLEMENTATION_NOTES.md D-88).
    #[serde(default)]
    month: Option<String>,
    #[serde(default)]
    unknown_tokens: Vec<String>,
    #[serde(default)]
    unknown_parts: Vec<String>,
    #[serde(default)]
    epoch: Option<String>,
    #[serde(default)]
    unit: Option<String>,
    #[serde(default)]
    zone: Option<String>,
    /// `parse = { kind = "replace", to = "-" }` is the spelling the generated
    /// rulepacks use for the `replace` table of docs/13 §3 (D-88).
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    report: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AmbiguityFile {
    #[serde(default)]
    conflicts_with: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ReplaceFile {
    with: String,
    #[serde(default)]
    report: String,
}

impl RuleFile {
    fn into_rule(self) -> Result<Rule> {
        let address = |what: &str| {
            CrucibleError::new(ErrorCode::SchemaViolation)
                .with_address(format!("rulepack: rule {}: {what}", self.id))
        };
        let class = RuleClass::parse(&self.class).ok_or_else(|| address("unknown class"))?;
        let detect = match self.detect.kind.as_str() {
            "regex" => {
                let pattern = self
                    .detect
                    .pattern
                    .as_deref()
                    .ok_or_else(|| address("detect.pattern is missing"))?;
                Detect::Regex(Pattern::compile_detect(pattern).map_err(|err| {
                    CrucibleError::new(ErrorCode::SchemaViolation)
                        .with_address(format!("rulepack: rule {}: {err}", self.id))
                })?)
            }
            // `sas_numeric` is the spelling the generated rulepacks use for a
            // detector that accepts a SAS numeric with the declared formats
            // (IMPLEMENTATION_NOTES.md D-88). The formats are declared and
            // never guessed: an empty list means "any numeric".
            "numeric" | "sas_numeric" => Detect::Numeric,
            _ => return Err(address("detect.kind is neither regex nor numeric")),
        };
        // A text rule may declare its replacement through `parse = { kind =
        // "replace", to = ... }` instead of the `replace` table.
        let replace_from_parse = self.parse.as_ref().and_then(|parse| {
            if parse.kind == "replace" {
                parse.to.clone().map(|with| Replace {
                    with,
                    report: parse.report.clone().unwrap_or_else(|| "each".to_string()),
                })
            } else {
                None
            }
        });
        let parse = match self.parse {
            None => None,
            Some(parse) => match parse.kind.as_str() {
                "replace" => None,
                "date" => Some(Parse::Date {
                    order: DateOrder::parse(parse.order.as_deref().unwrap_or(""))
                        .ok_or_else(|| address("parse.order is not dmy, mdy or ymd"))?,
                    month_names: parse.month_names.or(parse.month),
                    unknown_tokens: parse.unknown_tokens,
                    unknown_parts: parse
                        .unknown_parts
                        .iter()
                        .filter_map(|part| DatePart::parse(part))
                        .collect(),
                }),
                "sas_date" => Some(Parse::SasDate {
                    epoch: parse
                        .epoch
                        .ok_or_else(|| address("parse.epoch is missing"))?,
                }),
                "sas_datetime" => Some(Parse::SasDatetime {
                    epoch: parse
                        .epoch
                        .ok_or_else(|| address("parse.epoch is missing"))?,
                    unit: parse.unit.unwrap_or_else(|| "seconds".to_string()),
                    zone: parse.zone.unwrap_or_else(|| "site".to_string()),
                }),
                _ => return Err(address("parse.kind is not date, sas_date or sas_datetime")),
            },
        };
        Ok(Rule {
            id: self.id,
            version: self.version,
            class,
            priority: self.priority,
            detect,
            parse,
            conflicts_with: self
                .ambiguity
                .map(|ambiguity| ambiguity.conflicts_with)
                .unwrap_or_default(),
            replace: self
                .replace
                .map(|replace| Replace {
                    with: replace.with,
                    report: replace.report,
                })
                .or(replace_from_parse),
            locale: self.locale,
            shape_total: self.shape_total,
        })
    }
}

fn read_optional(directory: &Path, name: &str) -> Result<Option<String>> {
    let path = directory.join(name);
    if !path.exists() {
        return Ok(None);
    }
    std::fs::read_to_string(&path)
        .map(Some)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address(format!("rulepack: {name}")))
}

fn parse_sentinels(text: &str) -> Result<Sentinels> {
    #[derive(Debug, Deserialize)]
    struct File {
        #[serde(default)]
        global: Values,
        #[serde(default)]
        global_pending: Values,
        #[serde(default)]
        per_column: BTreeMap<String, Vec<String>>,
    }
    #[derive(Debug, Default, Deserialize)]
    struct Values {
        #[serde(default)]
        values: Vec<String>,
    }
    let file: File = toml::from_str(text).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("rulepack: sentinels.toml")
    })?;
    Ok(Sentinels {
        global: file.global.values,
        global_pending: file.global_pending.values,
        per_column: file.per_column,
    })
}

fn parse_units(text: &str) -> Result<Vec<UnitEntry>> {
    #[derive(Debug, Deserialize)]
    struct File {
        #[serde(default)]
        unit: Vec<UnitEntry>,
    }
    let file: File = toml::from_str(text).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("rulepack: units.toml")
    })?;
    Ok(file.unit)
}

fn parse_ranges(text: &str) -> Result<Vec<RangeEntry>> {
    #[derive(Debug, Deserialize)]
    struct File {
        #[serde(default)]
        range: Vec<RangeEntry>,
    }
    let file: File = toml::from_str(text).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("rulepack: ranges.toml")
    })?;
    Ok(file.range)
}

fn parse_required(text: &str) -> Result<Vec<String>> {
    #[derive(Debug, Deserialize)]
    struct File {
        #[serde(default)]
        columns: Vec<String>,
    }
    let file: File = toml::from_str(text).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("rulepack: required.toml")
    })?;
    Ok(file.columns)
}

fn parse_subject_shapes(text: &str) -> Result<Vec<String>> {
    #[derive(Debug, Deserialize)]
    struct File {
        #[serde(default)]
        shapes: Vec<String>,
    }
    let file: File = toml::from_str(text).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("rulepack: subject_shapes.toml")
    })?;
    Ok(file.shapes)
}

fn parse_enums(text: &str) -> Result<BTreeMap<String, BTreeMap<String, String>>> {
    #[derive(Debug, Deserialize)]
    struct File {
        #[serde(default)]
        table: BTreeMap<String, BTreeMap<String, String>>,
    }
    let file: File = toml::from_str(text).map_err(|_| {
        CrucibleError::new(ErrorCode::SchemaViolation).with_address("rulepack: enums.toml")
    })?;
    Ok(file.table)
}

/// The side `trim` removes, for the operations that declare it.
pub fn side_of(text: &str) -> Option<Side> {
    Side::parse(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b_poor() -> Rulepack {
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("testdata")
            .join("B_poor")
            .join("rulepack");
        Rulepack::load(&directory).expect("the B_poor rulepack loads")
    }

    #[test]
    fn the_b_poor_rulepack_loads_in_priority_then_id_order() {
        let rulepack = b_poor();
        assert_eq!(rulepack.name, "b_poor");
        assert_eq!(rulepack.version, 1);
        let ids: Vec<&str> = rulepack.rules.iter().map(|rule| rule.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "date-dd-mon-yyyy",
                "date-dd-mon-yyyy-un",
                "date-dmy",
                "date-mdy",
                "sas_datetime_1960",
                "ascii-hyphen",
            ]
        );
        // The SAS datetime rule detects a number and parses with a site zone.
        let sas = rulepack.rule("sas_datetime_1960").expect("the rule");
        assert!(matches!(sas.detect, Detect::Numeric));
        assert_eq!(sas.class, RuleClass::Timestamp);
        // The date rule with unknown parts declares its tokens.
        let un = rulepack.rule("date-dd-mon-yyyy-un").expect("the rule");
        match &un.parse {
            Some(Parse::Date {
                order,
                unknown_tokens,
                unknown_parts,
                month_names,
            }) => {
                assert_eq!(*order, DateOrder::Dmy);
                assert_eq!(unknown_tokens, &["UN".to_string(), "UNK".to_string()]);
                assert_eq!(*unknown_parts, vec![DatePart::Day, DatePart::Month]);
                assert_eq!(month_names.as_deref(), Some("en-upper-3"));
            }
            other => panic!("unexpected parse: {other:?}"),
        }
        // The text rule replaces and reports each occurrence.
        let hyphen = rulepack.rule("ascii-hyphen").expect("the rule");
        assert_eq!(hyphen.class, RuleClass::Text);
        assert_eq!(hyphen.replace.as_ref().map(|r| r.with.as_str()), Some("-"));
    }

    #[test]
    fn the_declared_sentinels_units_and_ranges_are_read() {
        let rulepack = b_poor();
        assert_eq!(
            rulepack.sentinels.of("LBLOC.LBORRES"),
            &["ND".to_string(), "-99".to_string()]
        );
        assert!(rulepack.sentinels.global.is_empty());
        let pounds = rulepack.unit("LB", "body_weight").expect("the entry");
        assert_eq!(pounds.canonical, "kg");
        assert_eq!(pounds.factor, "0.45359237");
        assert_eq!(pounds.scale, 1);
        assert!(rulepack.unit("mmol/L", "glucose").is_none());
        assert_eq!(rulepack.ranges.len(), 3);
        assert_eq!(rulepack.ranges[0].column, "VS.SYSBP");
        assert_eq!(rulepack.ranges[0].min.as_deref(), Some("60"));
    }

    #[test]
    fn a_rulepack_that_is_not_there_is_an_error() {
        let missing = std::env::temp_dir().join("crucible-rulepack-missing");
        assert!(Rulepack::load(&missing).is_err());
    }

    fn b_poor_directory() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("testdata")
            .join("B_poor")
            .join("rulepack")
    }

    /// Copies a directory tree, skipping one file by name when asked.
    fn copy_tree(from: &std::path::Path, to: &std::path::Path, skip: Option<&str>) {
        std::fs::create_dir_all(to).expect("the directory");
        for entry in std::fs::read_dir(from).expect("the directory") {
            let entry = entry.expect("an entry");
            let name = entry.file_name();
            if Some(name.to_string_lossy().as_ref()) == skip {
                continue;
            }
            let target = to.join(&name);
            if entry.file_type().expect("a type").is_dir() {
                copy_tree(&entry.path(), &target, None);
            } else {
                std::fs::copy(entry.path(), target).expect("a copy");
            }
        }
    }

    /// The content hash of a rulepack is the hash of its files, not a label:
    /// the same directory gives the same hash and a changed rule file gives
    /// another one (docs/20 §2, `inputs.rulepack_hash`).
    #[test]
    fn the_content_hash_of_a_rulepack_follows_its_files() {
        let directory = b_poor_directory();
        let first = Rulepack::content_hash(&directory).expect("the hash");
        let again = Rulepack::content_hash(&directory).expect("the hash");
        assert_eq!(first, again, "the same directory hashes the same");

        let copy = std::env::temp_dir().join("crucible-rulepack-hash-copy");
        let _ = std::fs::remove_dir_all(&copy);
        copy_tree(&directory, &copy, None);
        let same = Rulepack::content_hash(&copy).expect("the hash of the copy");
        assert_eq!(first, same, "a byte-for-byte copy hashes the same");

        // One rule file of the copy, changed by one line.
        let rules = copy.join("rules");
        let mut changed_file = None;
        for entry in std::fs::read_dir(&rules).expect("the rules") {
            let entry = entry.expect("an entry");
            if entry.file_name().to_string_lossy().ends_with(".toml") {
                changed_file = Some(entry.path());
                break;
            }
        }
        let rule = changed_file.expect("a rule file");
        let mut text = std::fs::read_to_string(&rule).expect("the rule");
        text.push_str("\n# changed\n");
        std::fs::write(&rule, text).expect("the rule is written");
        let changed = Rulepack::content_hash(&copy).expect("the hash of the copy");
        assert_ne!(first, changed, "a changed rule file changes the hash");
        let _ = std::fs::remove_dir_all(&copy);
    }

    /// A declared file that is not there is part of the hash: an empty
    /// `enums.toml` and no `enums.toml` are different rulepacks.
    #[test]
    fn an_absent_declared_file_is_part_of_the_content_hash() {
        let directory = b_poor_directory();
        let with = Rulepack::content_hash(&directory).expect("the hash");
        let copy = std::env::temp_dir().join("crucible-rulepack-hash-absent");
        let _ = std::fs::remove_dir_all(&copy);
        copy_tree(&directory, &copy, Some("enums.toml"));
        let without = Rulepack::content_hash(&copy).expect("the hash of the copy");
        assert_ne!(with, without, "an absent declared file changes the hash");
        let _ = std::fs::remove_dir_all(&copy);
    }

    #[test]
    fn the_subject_shapes_of_the_rulepack_are_read_and_counted_in_the_hash() {
        // The shapes of `subject_shapes.toml`: every digit as `#`; a rulepack
        // without the file declares none (the dominant shape rule then holds).
        assert_eq!(
            parse_subject_shapes("shapes = [\"IST-###-#####\", \"IST-##-#####\"]\n")
                .expect("the file parses"),
            vec!["IST-###-#####".to_string(), "IST-##-#####".to_string()]
        );
        assert!(parse_subject_shapes("shapes = []\n")
            .expect("an empty list parses")
            .is_empty());
        let directory = b_poor_directory();
        let without = Rulepack::content_hash(&directory).expect("the hash");
        let copy = std::env::temp_dir().join("crucible-rulepack-hash-shapes");
        let _ = std::fs::remove_dir_all(&copy);
        copy_tree(&directory, &copy, None);
        std::fs::write(copy.join("subject_shapes.toml"), "shapes = [\"P-###\"]\n")
            .expect("the declaration is written");
        let with = Rulepack::content_hash(&copy).expect("the hash of the copy");
        assert_ne!(with, without, "the declaration is part of the hash");
        let loaded = Rulepack::load(&copy).expect("the rulepack loads");
        assert_eq!(loaded.subject_shapes, vec!["P-###".to_string()]);
        let _ = std::fs::remove_dir_all(&copy);
    }
}
