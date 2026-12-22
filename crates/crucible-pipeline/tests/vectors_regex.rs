//! The regular-expression dialect vectors (docs/21 §0.4.1).
//!
//! > *"`tests/vectors/regex.jsonl` with `(pattern, input, matches?, groups)`,
//! > consumed by all three implementations. It includes non-ASCII digits
//! > (`٣`), a final `\n`, `\r`, letters with diacritics, and groups that do
//! > not participate."*
//!
//! Every line is compiled with the dialect parser (a pattern outside the
//! subset must be refused with the reason the line pins) and matched against
//! its input. The name of the test contains `vector` so that the vectors step
//! of `cargo xtask ci` runs it (docs/15 §2.2 step 4).

use crucible_pipeline::transform::regex_dialect::Pattern;
use serde_json::Value as Json;
use std::path::{Path, PathBuf};

fn vectors_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tests")
        .join("vectors")
        .join("regex.jsonl")
}

fn read_vectors() -> Vec<Json> {
    let path = vectors_path();
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} must exist", path.display()));
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("a vector line must be JSON"))
        .collect()
}

fn captures(vector: &Json) -> Vec<Option<String>> {
    vector["groups"]
        .as_array()
        .expect("a groups array")
        .iter()
        .map(|value| value.as_str().map(str::to_string))
        .collect()
}

#[test]
fn regex_vectors_are_reproduced() {
    let vectors = read_vectors();
    assert!(vectors.len() >= 25, "the vector file must not shrink");
    let mut refused = 0;
    for vector in &vectors {
        let pattern_text = vector["pattern"].as_str().expect("a pattern");
        if let Some(reason) = vector.get("refused").and_then(Json::as_str) {
            let error = Pattern::compile(pattern_text)
                .expect_err("a pattern outside the subset must be refused");
            assert_eq!(error.what, reason, "{pattern_text}");
            refused += 1;
            continue;
        }
        let mode = vector.get("mode").and_then(Json::as_str).unwrap_or("whole");
        let pattern = match mode {
            "contains" => Pattern::compile_detect(pattern_text),
            _ => Pattern::compile(pattern_text),
        }
        .unwrap_or_else(|err| panic!("{pattern_text} must compile: {err}"));
        let input = vector["input"].as_str().expect("an input");
        let expected = vector["matches"].as_bool().expect("a verdict");
        assert_eq!(
            pattern.is_match(input),
            expected,
            "{pattern_text} on {input:?}"
        );
        if expected && !vector["groups"].as_array().expect("groups").is_empty() {
            let found = pattern
                .full_match(input)
                .unwrap_or_else(|| panic!("{pattern_text} must match {input:?}"));
            assert_eq!(found, captures(vector), "{pattern_text} on {input:?}");
        }
    }
    assert!(
        refused >= 5,
        "the refused patterns are part of the contract"
    );
}

#[test]
fn the_vectors_cover_what_docs_21_requires() {
    let vectors = read_vectors();
    let inputs: Vec<&str> = vectors
        .iter()
        .filter_map(|vector| vector.get("input").and_then(Json::as_str))
        .collect();
    // A non-ASCII digit, a final newline, a carriage return, a letter with a
    // diacritic and a group that does not participate.
    assert!(inputs.iter().any(|input| input.contains('\u{0663}')));
    assert!(inputs.iter().any(|input| input.ends_with('\n')));
    assert!(inputs.iter().any(|input| input.contains('\r')));
    assert!(inputs.iter().any(|input| input.contains('\u{00e9}')));
    assert!(vectors.iter().any(|vector| vector["groups"]
        .as_array()
        .is_some_and(|groups| groups.iter().any(Json::is_null))));
}
