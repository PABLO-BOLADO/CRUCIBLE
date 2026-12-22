//! A JSON Schema subset validator, implemented in house (docs/20).
//!
//! > In code, each schema lives as **JSON Schema** in `schemas/<name>.v<N>.json`,
//! > and both Rust and `verifier-py` validate against the same file
//! > (docs/20, preamble).
//!
//! The supported keywords are the ones the schemas of `schemas/` use. Anything
//! else in a schema file is an error, so a schema can never silently ignore a
//! constraint:
//!
//! | Keyword | Meaning |
//! | --- | --- |
//! | `$schema`, `$id`, `title`, `description` | annotations, ignored |
//! | `type` | `object`, `array`, `string`, `integer`, `number`, `boolean`, `null`, or a list |
//! | `const`, `enum` | exact value / one of a closed list |
//! | `required`, `properties`, `additionalProperties` | object shape |
//! | `items`, `minItems`, `maxItems` | array shape |
//! | `minimum`, `maximum`, `exclusiveMinimum` | integer bounds |
//! | `minLength`, `maxLength`, `pattern` | string bounds and a closed regex subset |
//! | `format` | `b3-digest`, `iso-date-time`, `cr1-key`, `prj-id`, `run-id`, `evt-id` |
//! | `oneOf`, `anyOf`, `allOf` | alternatives |
//! | `$ref` | local reference `#/$defs/<name>` or `#` (the root) |
//!
//! **Open point (IMPLEMENTATION_NOTES.md, Q-05).** docs/20 does not name a
//! JSON Schema dialect. This validator implements the subset above with
//! draft 2020-12 semantics for those keywords; a schema that uses another
//! keyword is rejected rather than partially applied.

use crate::error::{CrucibleError, ErrorCode, Result};
use serde_json::Value;

/// A compiled schema.
#[derive(Debug, Clone)]
pub struct Schema {
    /// `$id` of the schema, when it has one.
    pub id: Option<String>,
    root: Value,
    defs: Vec<(String, Value)>,
}

impl Schema {
    /// Compiles a schema document.
    pub fn compile(document: &Value) -> Result<Schema> {
        let object = document
            .as_object()
            .ok_or_else(|| CrucibleError::new(ErrorCode::SchemaViolation).with_address("schema"))?;
        check_keywords(object)?;
        let mut defs = Vec::new();
        if let Some(Value::Object(map)) = object.get("$defs") {
            for (name, value) in map {
                defs.push((name.clone(), value.clone()));
            }
        }
        // The root reference `#` resolves to the document itself.
        defs.push(("#".to_string(), document.clone()));
        Ok(Schema {
            id: object
                .get("$id")
                .and_then(Value::as_str)
                .map(str::to_string),
            root: document.clone(),
            defs,
        })
    }

    /// Parses and compiles a schema from JSON text.
    pub fn from_json(text: &str) -> Result<Schema> {
        let document: Value = serde_json::from_str(text)
            .map_err(|_| CrucibleError::new(ErrorCode::SchemaViolation).with_address("schema"))?;
        Schema::compile(&document)
    }

    /// Validates `instance`; `Ok(())` when it conforms.
    pub fn validate(&self, instance: &Value) -> Result<()> {
        validate_node(&self.root, instance, &self.defs, "")
    }

    /// The `schema` tag every CRUCIBLE document carries (docs/20 §0).
    pub fn schema_tag(&self) -> Option<&str> {
        self.root
            .get("properties")
            .and_then(|p| p.get("schema"))
            .and_then(|s| s.get("const"))
            .and_then(Value::as_str)
    }
}

/// One validation failure, without the instance's values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    /// JSON pointer of the offending node.
    pub pointer: String,
    /// Keyword that failed.
    pub keyword: &'static str,
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} at {}", self.keyword, self.pointer)
    }
}

const ANNOTATIONS: [&str; 4] = ["$schema", "$id", "title", "description"];

fn check_keywords(object: &serde_json::Map<String, Value>) -> Result<()> {
    for key in object.keys() {
        let known = ANNOTATIONS.contains(&key.as_str())
            || matches!(
                key.as_str(),
                "type"
                    | "const"
                    | "enum"
                    | "required"
                    | "properties"
                    | "additionalProperties"
                    | "items"
                    | "minItems"
                    | "maxItems"
                    | "minimum"
                    | "maximum"
                    | "exclusiveMinimum"
                    | "minLength"
                    | "maxLength"
                    | "pattern"
                    | "format"
                    | "oneOf"
                    | "anyOf"
                    | "allOf"
                    | "$ref"
                    | "$defs"
            );
        if !known {
            return Err(CrucibleError::new(ErrorCode::SchemaViolation)
                .with_address(format!("schema keyword {key}")));
        }
    }
    // Recurse into the sub-schemas that can hold keywords.
    if let Some(Value::Object(properties)) = object.get("properties") {
        for (name, sub) in properties {
            if let Value::Object(map) = sub {
                check_keywords(map)
                    .map_err(|_| with_address("schema keyword in property ", name))?;
            }
        }
    }
    if let Some(Value::Object(map)) = object.get("items") {
        check_keywords(map)?;
    }
    for key in ["oneOf", "anyOf", "allOf"] {
        if let Some(Value::Array(list)) = object.get(key) {
            for sub in list {
                if let Value::Object(map) = sub {
                    check_keywords(map)?;
                }
            }
        }
    }
    if let Some(Value::Object(defs)) = object.get("$defs") {
        for (name, sub) in defs {
            if let Value::Object(map) = sub {
                check_keywords(map).map_err(|_| with_address("schema keyword in $defs.", name))?;
            }
        }
    }
    Ok(())
}

fn with_address(prefix: &str, name: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("{prefix}{name}"))
}

fn fail(pointer: &str, keyword: &'static str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("{keyword} at {pointer}"))
}

fn resolve<'a>(reference: &str, defs: &'a [(String, Value)]) -> Result<&'a Value> {
    let name = if reference == "#" {
        "#"
    } else {
        reference.strip_prefix("#/$defs/").ok_or_else(|| {
            CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("$ref {reference}"))
        })?
    };
    defs.iter()
        .find(|(candidate, _)| candidate == name)
        .map(|(_, value)| value)
        .ok_or_else(|| {
            CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("$ref {reference}"))
        })
}

fn validate_node(
    schema: &Value,
    instance: &Value,
    defs: &[(String, Value)],
    pointer: &str,
) -> Result<()> {
    let object = match schema {
        Value::Object(map) => map,
        // A schema that is not an object accepts everything; the compile step
        // has already rejected such documents at the root.
        _ => return Ok(()),
    };

    if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
        let target = resolve(reference, defs)?;
        validate_node(target, instance, defs, pointer)?;
    }

    if let Some(expected) = object.get("type") {
        if !type_matches(expected, instance) {
            return Err(fail(pointer, "type"));
        }
    }

    if let Some(expected) = object.get("const") {
        if instance != expected {
            return Err(fail(pointer, "const"));
        }
    }

    if let Some(Value::Array(list)) = object.get("enum") {
        if !list.iter().any(|candidate| candidate == instance) {
            return Err(fail(pointer, "enum"));
        }
    }

    match instance {
        Value::Object(map) => {
            if let Some(Value::Array(required)) = object.get("required") {
                for name in required {
                    let name = name.as_str().unwrap_or_default();
                    if !map.contains_key(name) {
                        return Err(fail(&format!("{pointer}/{name}"), "required"));
                    }
                }
            }
            let properties = object.get("properties").and_then(Value::as_object);
            match object.get("additionalProperties") {
                Some(Value::Bool(false)) => {
                    if let Some(properties) = properties {
                        for key in map.keys() {
                            if !properties.contains_key(key) {
                                return Err(fail(
                                    &format!("{pointer}/{key}"),
                                    "additionalProperties",
                                ));
                            }
                        }
                    }
                }
                Some(schema @ Value::Object(_)) => {
                    // Every property that `properties` does not declare must
                    // validate against the schema given here.
                    for (key, value) in map {
                        let declared = properties.is_some_and(|p| p.contains_key(key));
                        if !declared {
                            validate_node(schema, value, defs, &format!("{pointer}/{key}"))?;
                        }
                    }
                }
                _ => {}
            }
            if let Some(properties) = properties {
                for (name, sub) in properties {
                    if let Some(value) = map.get(name) {
                        validate_node(sub, value, defs, &format!("{pointer}/{name}"))?;
                    }
                }
            }
        }
        Value::Array(items) => {
            if let Some(min) = object.get("minItems").and_then(Value::as_u64) {
                if (items.len() as u64) < min {
                    return Err(fail(pointer, "minItems"));
                }
            }
            if let Some(max) = object.get("maxItems").and_then(Value::as_u64) {
                if (items.len() as u64) > max {
                    return Err(fail(pointer, "maxItems"));
                }
            }
            if let Some(sub) = object.get("items") {
                for (index, item) in items.iter().enumerate() {
                    validate_node(sub, item, defs, &format!("{pointer}/{index}"))?;
                }
            }
        }
        Value::String(text) => {
            if let Some(min) = object.get("minLength").and_then(Value::as_u64) {
                if (text.chars().count() as u64) < min {
                    return Err(fail(pointer, "minLength"));
                }
            }
            if let Some(max) = object.get("maxLength").and_then(Value::as_u64) {
                if (text.chars().count() as u64) > max {
                    return Err(fail(pointer, "maxLength"));
                }
            }
            if let Some(pattern) = object.get("pattern").and_then(Value::as_str) {
                if !pattern_matches(pattern, text) {
                    return Err(fail(pointer, "pattern"));
                }
            }
            if let Some(format) = object.get("format").and_then(Value::as_str) {
                if !format_matches(format, text) {
                    return Err(fail(pointer, "format"));
                }
            }
        }
        Value::Number(number) => {
            if let Some(value) = number.as_i64() {
                if let Some(min) = object.get("minimum").and_then(Value::as_i64) {
                    if value < min {
                        return Err(fail(pointer, "minimum"));
                    }
                }
                if let Some(max) = object.get("maximum").and_then(Value::as_i64) {
                    if value > max {
                        return Err(fail(pointer, "maximum"));
                    }
                }
                if let Some(min) = object.get("exclusiveMinimum").and_then(Value::as_i64) {
                    if value <= min {
                        return Err(fail(pointer, "exclusiveMinimum"));
                    }
                }
            }
        }
        _ => {}
    }

    if let Some(Value::Array(list)) = object.get("allOf") {
        for sub in list {
            validate_node(sub, instance, defs, pointer)?;
        }
    }
    if let Some(Value::Array(list)) = object.get("anyOf") {
        let mut any = false;
        for sub in list {
            if validate_node(sub, instance, defs, pointer).is_ok() {
                any = true;
                break;
            }
        }
        if !any {
            return Err(fail(pointer, "anyOf"));
        }
    }
    if let Some(Value::Array(list)) = object.get("oneOf") {
        let mut matches = 0;
        for sub in list {
            if validate_node(sub, instance, defs, pointer).is_ok() {
                matches += 1;
            }
        }
        if matches != 1 {
            return Err(fail(pointer, "oneOf"));
        }
    }

    Ok(())
}

fn type_matches(expected: &Value, instance: &Value) -> bool {
    match expected {
        Value::String(name) => single_type_matches(name, instance),
        Value::Array(list) => list
            .iter()
            .filter_map(Value::as_str)
            .any(|name| single_type_matches(name, instance)),
        _ => false,
    }
}

fn single_type_matches(name: &str, instance: &Value) -> bool {
    match (name, instance) {
        ("object", Value::Object(_)) => true,
        ("array", Value::Array(_)) => true,
        ("string", Value::String(_)) => true,
        ("boolean", Value::Bool(_)) => true,
        ("null", Value::Null) => true,
        ("integer", Value::Number(n)) => n.is_i64() || n.is_u64(),
        ("number", Value::Number(_)) => true,
        _ => false,
    }
}

/// The closed regex subset of the schemas: literal characters, `.`, character
/// classes with ranges, `|`, groups and the quantifiers `? * + {n} {n,m}`.
/// Backreferences, lookaround and lazy quantifiers are not supported and make
/// the pattern fail to compile.
fn pattern_matches(pattern: &str, text: &str) -> bool {
    match Pattern::compile(pattern) {
        Some(compiled) => compiled.matches(text),
        None => false,
    }
}

/// The closed `format` set of the schemas (docs/20 §0, §0.2, docs/04 §5.3).
fn format_matches(format: &str, text: &str) -> bool {
    match format {
        "b3-digest" => crate::hash::Hash::from_b3(text).is_ok(),
        "cr1-key" => {
            text.len() == 36
                && text.starts_with("cr1-")
                && text
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        }
        "prj-id" => crate::ids::validate_project_id(text).is_ok(),
        "run-id" => crate::ids::validate_run_id(text).is_ok(),
        "evt-id" => {
            text.starts_with("evt_")
                && crate::taxonomy::ChainName::parse(
                    text.trim_start_matches("evt_")
                        .split('-')
                        .next()
                        .unwrap_or_default(),
                )
                .is_some()
        }
        "iso-date-time" => {
            // YYYY-MM-DDTHH:MM:SSZ, the report format of docs/20 §6.1.
            let bytes = text.as_bytes();
            bytes.len() == 20
                && bytes[4] == b'-'
                && bytes[7] == b'-'
                && bytes[10] == b'T'
                && bytes[13] == b':'
                && bytes[16] == b':'
                && bytes[19] == b'Z'
                && bytes
                    .iter()
                    .enumerate()
                    .all(|(i, b)| matches!(i, 4 | 7 | 10 | 13 | 16 | 19) || b.is_ascii_digit())
        }
        _ => false,
    }
}

/// A compiled pattern of the closed regex subset.
struct Pattern {
    alternatives: Vec<Vec<Term>>,
}

enum Term {
    Literal(char),
    Any,
    Class {
        negated: bool,
        ranges: Vec<(char, char)>,
    },
    Group(Vec<Vec<Term>>),
    Repeat {
        term: Box<Term>,
        min: u32,
        max: Option<u32>,
    },
    /// `^`: start of the whole value (docs/21 §0.4).
    Start,
    /// `$`: end of the whole value (docs/21 §0.4).
    End,
}

impl Pattern {
    fn compile(pattern: &str) -> Option<Pattern> {
        let chars: Vec<char> = pattern.chars().collect();
        let mut index = 0;
        let alternatives = parse_alternatives(&chars, &mut index, false)?;
        if index != chars.len() {
            return None;
        }
        Some(Pattern { alternatives })
    }

    fn matches(&self, text: &str) -> bool {
        let chars: Vec<char> = text.chars().collect();
        self.alternatives
            .iter()
            .any(|terms| match_terms(terms, &chars, 0, &mut |_| true))
    }
}

fn parse_alternatives(chars: &[char], index: &mut usize, in_group: bool) -> Option<Vec<Vec<Term>>> {
    let mut alternatives = Vec::new();
    let mut current = Vec::new();
    while *index < chars.len() {
        match chars[*index] {
            ')' if in_group => break,
            '|' => {
                *index += 1;
                alternatives.push(std::mem::take(&mut current));
            }
            c => {
                let term = parse_term(chars, index)?;
                current.push(term);
                let _ = c;
            }
        }
    }
    alternatives.push(current);
    Some(alternatives)
}

fn parse_term(chars: &[char], index: &mut usize) -> Option<Term> {
    let atom = parse_atom(chars, index)?;
    if *index >= chars.len() {
        return Some(atom);
    }
    let (min, max) = match chars[*index] {
        '?' => {
            *index += 1;
            (0, Some(1))
        }
        '*' => {
            *index += 1;
            (0, None)
        }
        '+' => {
            *index += 1;
            (1, None)
        }
        '{' => {
            let close = chars[*index..].iter().position(|c| *c == '}')? + *index;
            let body: String = chars[*index + 1..close].iter().collect();
            *index = close + 1;
            if let Some((low, high)) = body.split_once(',') {
                let low = low.parse().ok()?;
                if high.is_empty() {
                    (low, None)
                } else {
                    (low, Some(high.parse().ok()?))
                }
            } else {
                let n = body.parse().ok()?;
                (n, Some(n))
            }
        }
        _ => return Some(atom),
    };
    Some(Term::Repeat {
        term: Box::new(atom),
        min,
        max,
    })
}

fn parse_atom(chars: &[char], index: &mut usize) -> Option<Term> {
    let c = *chars.get(*index)?;
    *index += 1;
    match c {
        '.' => Some(Term::Any),
        '^' => Some(Term::Start),
        '$' => Some(Term::End),
        '\\' => {
            let escaped = *chars.get(*index)?;
            *index += 1;
            Some(Term::Literal(escaped))
        }
        '(' => {
            if chars.get(*index) == Some(&'?') {
                // Only the non-capturing group is supported.
                if chars.get(*index + 1) != Some(&':') {
                    return None;
                }
                *index += 2;
            }
            let alternatives = parse_alternatives(chars, index, true)?;
            if chars.get(*index) != Some(&')') {
                return None;
            }
            *index += 1;
            Some(Term::Group(alternatives))
        }
        '[' => {
            let mut negated = false;
            if chars.get(*index) == Some(&'^') {
                negated = true;
                *index += 1;
            }
            let mut ranges = Vec::new();
            while *index < chars.len() && chars[*index] != ']' {
                let low = chars[*index];
                *index += 1;
                if chars.get(*index) == Some(&'-')
                    && chars.get(*index + 1).is_some_and(|c| *c != ']')
                {
                    let high = chars[*index + 1];
                    *index += 2;
                    ranges.push((low, high));
                } else {
                    ranges.push((low, low));
                }
            }
            if chars.get(*index) != Some(&']') {
                return None;
            }
            *index += 1;
            Some(Term::Class { negated, ranges })
        }
        ')' | '|' | ']' => None,
        other => Some(Term::Literal(other)),
    }
}

fn match_terms(
    terms: &[Term],
    chars: &[char],
    position: usize,
    next: &mut dyn FnMut(usize) -> bool,
) -> bool {
    match terms.split_first() {
        None => next(position),
        Some((term, rest)) => match_single(term, rest, chars, position, next),
    }
}

fn match_single(
    term: &Term,
    rest: &[Term],
    chars: &[char],
    position: usize,
    next: &mut dyn FnMut(usize) -> bool,
) -> bool {
    match term {
        Term::Literal(expected) => {
            chars.get(position) == Some(expected) && match_terms(rest, chars, position + 1, next)
        }
        Term::Any => {
            position < chars.len()
                && chars[position] != '\n'
                && match_terms(rest, chars, position + 1, next)
        }
        Term::Start => position == 0 && match_terms(rest, chars, position, next),
        Term::End => position == chars.len() && match_terms(rest, chars, position, next),
        Term::Class { negated, ranges } => {
            let Some(c) = chars.get(position) else {
                return false;
            };
            let inside = ranges.iter().any(|(low, high)| c >= low && c <= high);
            inside != *negated && match_terms(rest, chars, position + 1, next)
        }
        Term::Group(alternatives) => alternatives.iter().any(|inner| {
            let mut chained = |end: usize| match_terms(rest, chars, end, next);
            match_terms(inner, chars, position, &mut chained)
        }),
        Term::Repeat { term, min, max } => {
            repeat_match(term, 0, *min, *max, rest, chars, position, next)
        }
    }
}

/// Greedy repetition with full backtracking: every end position of one more
/// repetition is tried, longest first, then the continuation is attempted with
/// fewer repetitions.
#[allow(clippy::too_many_arguments)]
fn repeat_match(
    term: &Term,
    done: u32,
    min: u32,
    max: Option<u32>,
    rest: &[Term],
    chars: &[char],
    position: usize,
    next: &mut dyn FnMut(usize) -> bool,
) -> bool {
    if max.is_none_or(|limit| done < limit) {
        let inner: &[Term] = std::slice::from_ref(term);
        let mut ends: Vec<usize> = Vec::new();
        let mut collect = |end: usize| {
            if end > position && !ends.contains(&end) {
                ends.push(end);
            }
            false
        };
        let _ = match_terms(inner, chars, position, &mut collect);
        ends.sort_unstable_by(|a, b| b.cmp(a));
        for end in ends {
            if repeat_match(term, done + 1, min, max, rest, chars, end, next) {
                return true;
            }
        }
    }
    if done >= min {
        return match_terms(rest, chars, position, next);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Schema {
        Schema::compile(&json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$id": "https://crucible.invalid/schemas/event.v1.json",
            "title": "Test",
            "type": "object",
            "required": ["schema", "seq", "kind"],
            "additionalProperties": false,
            "properties": {
                "schema": { "type": "string", "const": "crucible.event.v1" },
                "seq": { "type": "integer", "minimum": 1 },
                "kind": { "type": "string", "enum": ["A", "B"] },
                "prev": { "type": "string", "format": "b3-digest" },
                "project_id": { "type": "string", "format": "prj-id" },
                "actor": {
                    "type": ["object", "null"],
                    "required": ["sid"],
                    "properties": { "sid": { "type": "string", "minLength": 1 } }
                },
                "data": {
                    "type": "object",
                    "additionalProperties": { "type": ["string", "integer", "boolean", "null"] }
                },
                "caused_by": { "type": "array", "items": { "type": "string" }, "maxItems": 3 },
                "note": { "type": "string", "pattern": "^evt_[a-z]+-[0-9]+$" }
            }
        }))
        .unwrap()
    }

    #[test]
    fn a_valid_document_passes() {
        let instance = json!({
            "schema": "crucible.event.v1",
            "seq": 1,
            "kind": "A",
            "prev": "b3:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "project_id": "prj_xp-301",
            "actor": { "sid": "S-1-5-21-1" },
            "data": { "rows": 3, "ok": true, "x": null },
            "caused_by": ["evt_coord-1"],
            "note": "evt_coord-12"
        });
        assert!(schema().validate(&instance).is_ok());
    }

    #[test]
    fn a_wrong_const_fails() {
        let instance = json!({ "schema": "crucible.event.v2", "seq": 1, "kind": "A" });
        assert!(schema().validate(&instance).is_err());
    }

    #[test]
    fn a_missing_required_property_fails() {
        let instance = json!({ "schema": "crucible.event.v1", "kind": "A" });
        let err = schema().validate(&instance).unwrap_err();
        assert_eq!(err.code, ErrorCode::SchemaViolation);
    }

    #[test]
    fn an_unknown_property_fails_when_additional_properties_is_false() {
        let instance = json!({ "schema": "crucible.event.v1", "seq": 1, "kind": "A", "nope": 1 });
        assert!(schema().validate(&instance).is_err());
    }

    #[test]
    fn a_value_outside_the_enum_fails() {
        let instance = json!({ "schema": "crucible.event.v1", "seq": 1, "kind": "C" });
        assert!(schema().validate(&instance).is_err());
    }

    #[test]
    fn integer_bounds_are_enforced() {
        let instance = json!({ "schema": "crucible.event.v1", "seq": 0, "kind": "A" });
        assert!(schema().validate(&instance).is_err());
    }

    #[test]
    fn a_float_is_not_an_integer() {
        let instance = json!({ "schema": "crucible.event.v1", "seq": 1.5, "kind": "A" });
        assert!(schema().validate(&instance).is_err());
    }

    #[test]
    fn formats_are_checked() {
        let base = |prev: &str| json!({ "schema": "crucible.event.v1", "seq": 1, "kind": "A", "prev": prev });
        assert!(schema()
            .validate(&base("b3:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"))
            .is_ok());
        assert!(schema().validate(&base("sha256:abc")).is_err());
        assert!(schema().validate(&base("b3:not-base64")).is_err());
    }

    #[test]
    fn arrays_respect_items_and_bounds() {
        let instance = json!({
            "schema": "crucible.event.v1", "seq": 1, "kind": "A",
            "caused_by": ["a", "b", "c", "d"]
        });
        assert!(schema().validate(&instance).is_err());
        let instance = json!({
            "schema": "crucible.event.v1", "seq": 1, "kind": "A",
            "caused_by": [1]
        });
        assert!(schema().validate(&instance).is_err());
    }

    #[test]
    fn patterns_of_the_closed_subset_work() {
        let instance = json!({
            "schema": "crucible.event.v1", "seq": 1, "kind": "A", "note": "evt_coord-12"
        });
        assert!(schema().validate(&instance).is_ok());
        let instance = json!({
            "schema": "crucible.event.v1", "seq": 1, "kind": "A", "note": "evt_coord-"
        });
        assert!(schema().validate(&instance).is_err());
    }

    #[test]
    fn an_unknown_keyword_is_rejected_at_compile_time() {
        let document = json!({ "type": "object", "patternProperties": {} });
        assert!(Schema::compile(&document).is_err());
    }

    #[test]
    fn local_refs_resolve() {
        let document = json!({
            "type": "object",
            "$defs": { "digest": { "type": "string", "format": "b3-digest" } },
            "properties": { "prev": { "$ref": "#/$defs/digest" } }
        });
        let compiled = Schema::compile(&document).unwrap();
        assert!(compiled
            .validate(&json!({ "prev": "b3:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA" }))
            .is_ok());
        assert!(compiled.validate(&json!({ "prev": "nope" })).is_err());
    }

    #[test]
    fn the_root_reference_resolves() {
        let document = json!({
            "type": "object",
            "required": ["op"],
            "additionalProperties": false,
            "properties": {
                "op": { "type": "string" },
                "key_ops": { "type": "array", "items": { "$ref": "#" } }
            }
        });
        let compiled = Schema::compile(&document).unwrap();
        assert!(compiled
            .validate(&json!({ "op": "resolve_ref", "key_ops": [{ "op": "trim" }] }))
            .is_ok());
        assert!(compiled
            .validate(&json!({ "op": "resolve_ref", "key_ops": [{ "side": "both" }] }))
            .is_err());
    }

    #[test]
    fn one_of_requires_exactly_one_match() {
        let document = json!({
            "oneOf": [
                { "type": "string" },
                { "type": "integer" }
            ]
        });
        let compiled = Schema::compile(&document).unwrap();
        assert!(compiled.validate(&json!("a")).is_ok());
        assert!(compiled.validate(&json!(1)).is_ok());
        assert!(compiled.validate(&json!(true)).is_err());
    }

    #[test]
    fn the_schema_tag_is_exposed() {
        assert_eq!(schema().schema_tag(), Some("crucible.event.v1"));
    }
}
