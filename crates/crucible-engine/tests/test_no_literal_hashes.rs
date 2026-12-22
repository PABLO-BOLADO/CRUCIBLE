//! No literal hash in production code.
//!
//! A `Hash::of(b"...")` in the code a run executes is a **label presented as
//! evidence**: the artifact that carries it claims to identify a contract, a
//! policy set, a rulepack or a configuration and identifies a constant instead.
//! Every such hash was replaced by the hash of the real content (block 20b);
//! this test keeps them from coming back.
//!
//! Test code may use literals freely: a fixture is not evidence. The walk
//! therefore skips every `#[cfg(test)]` module of the production sources and
//! the `tests/` directories of the workspace.

use std::path::{Path, PathBuf};

/// The production sources of the workspace: `crates/*/src/**/*.rs`.
fn production_sources(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let crates = std::fs::read_dir(root.join("crates")).expect("the crates directory");
    for crate_entry in crates.flatten() {
        let src = crate_entry.path().join("src");
        if !src.is_dir() {
            continue;
        }
        walk(&src, &mut out);
    }
    out.sort();
    out
}

fn walk(directory: &Path, out: &mut Vec<PathBuf>) {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // A `tests` directory inside `src` holds test modules declared
            // with `#[cfg(test)] mod tests;`.
            if path.file_name().and_then(|name| name.to_str()) == Some("tests") {
                continue;
            }
            walk(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            if path.file_name().and_then(|name| name.to_str()) == Some("tests.rs") {
                continue;
            }
            out.push(path);
        }
    }
}

/// The lines of a file that are **not** inside a `#[cfg(test)]` module, with
/// their 1-based number.
fn production_lines(text: &str) -> Vec<(usize, &str)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < lines.len() {
        if lines[index].trim_start().starts_with("#[cfg(test)]") {
            // Skip the module that follows: count its braces, ignoring the
            // ones inside strings and line comments.
            let mut depth = 0i64;
            let mut started = false;
            let mut cursor = index + 1;
            while cursor < lines.len() {
                let mut in_string = false;
                let mut escaped = false;
                let mut in_comment = false;
                for ch in lines[cursor].chars() {
                    if in_comment {
                        continue;
                    }
                    if in_string {
                        if escaped {
                            escaped = false;
                        } else if ch == '\\' {
                            escaped = true;
                        } else if ch == '"' {
                            in_string = false;
                        }
                        continue;
                    }
                    match ch {
                        '/' => in_comment = true,
                        '"' => in_string = true,
                        '{' => {
                            depth += 1;
                            started = true;
                        }
                        '}' => depth -= 1,
                        _ => {}
                    }
                }
                if started && depth <= 0 {
                    break;
                }
                cursor += 1;
            }
            index = cursor + 1;
            continue;
        }
        out.push((index + 1, lines[index]));
        index += 1;
    }
    out
}

/// A literal hash in production code.
fn literal_hash(line: &str) -> Option<String> {
    for needle in ["Hash::of(b\"", "Hash::of(&b\""] {
        if let Some(start) = line.find(needle) {
            let rest = &line[start + needle.len()..];
            let end = rest.find('"')?;
            return Some(rest[..end].to_string());
        }
    }
    None
}

#[test]
fn no_production_code_hashes_a_literal() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let root = std::fs::canonicalize(&root).expect("the workspace root");
    let mut found: Vec<String> = Vec::new();
    let mut sources = 0;
    let mut lines_read = 0;
    for path in production_sources(&root) {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        sources += 1;
        for (number, line) in production_lines(&text) {
            lines_read += 1;
            if let Some(literal) = literal_hash(line) {
                found.push(format!(
                    "{}:{}: Hash::of(b\"{literal}\")",
                    path.strip_prefix(&root).unwrap_or(&path).display(),
                    number
                ));
            }
        }
    }
    assert!(
        sources > 20 && lines_read > 20_000,
        "the walk read {sources} files and {lines_read} lines: it is not looking at the workspace"
    );
    assert!(
        found.is_empty(),
        "a literal hash in production code is a label presented as evidence:\n{}",
        found.join("\n")
    );
}

/// The walk really reads production code and really skips test modules: a
/// literal in a test module is not reported, one outside it is.
#[test]
fn the_walk_separates_production_code_from_test_modules() {
    let text = r#"
fn production() {
    let a = Hash::of(b"label");
}

#[cfg(test)]
mod tests {
    fn fixture() {
        let b = Hash::of(b"fixture");
        let _ = "{ not a brace";
    }
}

fn more_production() {
    let c = Hash::of(&b"label");
}
"#;
    let lines = production_lines(text);
    let literals: Vec<String> = lines
        .iter()
        .filter_map(|(_, line)| literal_hash(line))
        .collect();
    assert_eq!(literals, vec!["label".to_string(), "label".to_string()]);
    assert!(lines.iter().all(|(_, line)| !line.contains("fixture")));
}
