//! Records the answers of the host's **read-only** methods for finished runs,
//! as the file the interface replays when it is opened with no engine host
//! (`ui/crucible-ui/ui/recording/recording.js`).
//!
//! Every answer in the file is what `Host::dispatch` returned: the recorder
//! builds none of them. The only transformation is the scrubbing of absolute
//! paths of the machine that ran it, which say nothing about the run.
//!
//! ```text
//! CRUCIBLE_RECORD_ROOTS  data roots of finished runs, separated by `;`
//! CRUCIBLE_RECORD_OUT    the file to write
//! ```
//!
//! It is `#[ignore]`d because it needs those runs on disk; the end-to-end
//! tests of `test_run_from_host.rs` leave them under the temporary directory.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use common::*;
use crucible_engine::host::Host;
use crucible_engine::rpc::{Request, Response};
use serde_json::{json, Value};

/// The answer of a read-only method, or `None` when the host refuses it (a
/// document that was not written, for example).
fn ask(host: &Host, method: &str, params: &Value) -> Option<Value> {
    let response: Response = host.dispatch(&actor(), &Request::new(1, method, params.clone()));
    match (response.error, response.result) {
        (None, Some(result)) => Some(result),
        _ => None,
    }
}

/// The key the interface looks an answer up by: the method and the canonical
/// form of its parameters (`ui/js/transport.js`).
fn key(method: &str, params: &Value) -> String {
    let canonical =
        crucible_core::jcs::jcs_string(params).expect("the parameters are canonical JSON");
    format!("{method}|{canonical}")
}

/// Both spellings of a path that can appear inside a document.
fn spellings(path: &Path) -> Vec<String> {
    let native = path.to_string_lossy().to_string();
    let native = native.trim_start_matches(r"\\?\").to_string();
    let forward = native.replace('\\', "/");
    let mut out = vec![native, forward];
    out.dedup();
    out
}

/// Replaces the absolute paths of this machine in every string of a document.
fn scrub(value: &mut Value, replacements: &[(String, &str)]) {
    match value {
        Value::String(text) => {
            for (from, to) in replacements {
                if from.is_empty() {
                    continue;
                }
                if text.contains(from.as_str()) {
                    *text = text.replace(from.as_str(), to);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                scrub(item, replacements);
            }
        }
        Value::Object(map) => {
            for (_, item) in map.iter_mut() {
                scrub(item, replacements);
            }
        }
        _ => {}
    }
}

fn record_root(root: &Path, answers: &mut BTreeMap<String, Value>, projects: &mut Vec<Value>) {
    let host = host(root, TestProbes::default());
    let mut replacements: Vec<(String, &str)> = Vec::new();
    for spelling in spellings(root) {
        replacements.push((spelling, "<data root>"));
    }
    // The repository root as the tests spell it (`…\crates\crucible-engine\..\..`)
    // reaches the documents too, so it is replaced before its canonical form.
    for spelling in spellings(&repo_root()) {
        replacements.push((spelling, "<repository>"));
    }
    if let Ok(repository) = repo_root().canonicalize() {
        for spelling in spellings(&repository) {
            replacements.push((spelling, "<repository>"));
        }
    }
    for spelling in spellings(&std::env::temp_dir()) {
        replacements.push((spelling.trim_end_matches(['\\', '/']).to_string(), "<temp>"));
    }
    if let Some(home) = std::env::var_os("USERPROFILE") {
        for spelling in spellings(Path::new(&home)) {
            replacements.push((spelling, "<home>"));
        }
    }
    let keep = |method: &str, params: Value, answers: &mut BTreeMap<String, Value>| {
        let mut answer = ask(&host, method, &params)?;
        scrub(&mut answer, &replacements);
        answers.insert(key(method, &params), answer.clone());
        Some(answer)
    };

    if !answers.contains_key(&key("session.hello", &json!({}))) {
        keep("session.hello", json!({}), answers);
    }
    let listed =
        keep("project.list", json!({}), answers).expect("project.list answers on a data root");
    let names = crucible_engine::evidence::names();
    for project in listed["projects"].as_array().cloned().unwrap_or_default() {
        let project_id = project["project_id"]
            .as_str()
            .expect("a listed project has its id")
            .to_string();
        projects.push(project);
        keep("project.get", json!({ "project_id": project_id }), answers);
        keep("audit.events", json!({ "project_id": project_id }), answers);
        // A document of the project answers without a run; the others are
        // asked once per run.
        let mut of_the_run: Vec<&str> = Vec::new();
        for name in &names {
            let answered = keep(
                "evidence.get",
                json!({ "project_id": project_id, "name": name }),
                answers,
            );
            if answered.is_none() {
                of_the_run.push(name);
            }
        }
        let runs = keep("run.list", json!({ "project_id": project_id }), answers)
            .expect("run.list answers for a listed project");
        for run in runs["runs"].as_array().cloned().unwrap_or_default() {
            let run_id = run["run_id"]
                .as_str()
                .expect("a run has its id")
                .to_string();
            keep(
                "run.state",
                json!({ "project_id": project_id, "run_id": run_id }),
                answers,
            );
            for name in &of_the_run {
                keep(
                    "evidence.get",
                    json!({ "project_id": project_id, "run_id": run_id, "name": name }),
                    answers,
                );
            }
        }
    }
}

#[test]
#[ignore = "needs finished runs on disk: CRUCIBLE_RECORD_ROOTS and CRUCIBLE_RECORD_OUT"]
fn record_the_read_only_answers_of_finished_runs() {
    let roots = std::env::var("CRUCIBLE_RECORD_ROOTS")
        .expect("CRUCIBLE_RECORD_ROOTS names the data roots, separated by ;");
    let out = PathBuf::from(
        std::env::var("CRUCIBLE_RECORD_OUT").expect("CRUCIBLE_RECORD_OUT names the file to write"),
    );
    let mut answers: BTreeMap<String, Value> = BTreeMap::new();
    let mut projects: Vec<Value> = Vec::new();
    for root in roots.split(';').filter(|root| !root.trim().is_empty()) {
        let root = PathBuf::from(root.trim());
        assert!(
            root.join("projects").is_dir(),
            "{} is not a data root with projects",
            root.display()
        );
        record_root(&root, &mut answers, &mut projects);
    }
    assert!(
        !projects.is_empty(),
        "no project was found in the data roots"
    );
    // The interface shows one list of studies: the projects of every root.
    answers.insert(
        key("project.list", &json!({})),
        json!({ "projects": projects }),
    );
    let recording = json!({
        "schema": "crucible.ui.recording.v1",
        "note": "Recorded from the engine host by crates/crucible-engine/tests/record_ui.rs. \
                 Absolute paths of the recording machine are replaced by placeholders; \
                 nothing else is changed.",
        "answers": answers,
    });
    let body = serde_json::to_string(&recording).expect("the recording serialises");
    for marker in [r":\\Users\\", ":/Users/"] {
        assert!(
            !body.contains(marker),
            "the recording still holds an absolute path of this machine ({marker})"
        );
    }
    let text = format!("window.CRUCIBLE_RECORDING = {};\n", body);
    std::fs::write(&out, text).expect("the recording is written");
    println!(
        "recorded {} answers of {} projects into {}",
        recording["answers"].as_object().map_or(0, |map| map.len()),
        projects.len(),
        out.display()
    );
}
