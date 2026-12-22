//! The view models of the screens the engine can answer today (docs/10).
//!
//! **They carry no cell value.** A view model is built from the `result` of a
//! method; when a method may return values, the screen asks for them with
//! `READ_PHI` and the view model is built from the digests and the addresses
//! (U10, U17).
//!
//! **Tolerant by design.** A key the engine does not send is `None`, not an
//! error: the interface is a client of a host that may be a version behind.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::client::UiError;

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

fn list(value: &Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The Connection screen (§3): who the host is and who the caller is.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SessionView {
    /// Version of the engine host.
    pub engine_version: Option<String>,
    /// Unicode version of the host (docs/02 §A.5b).
    pub unicode_version: Option<String>,
    /// The SID the host read from the pipe.
    pub actor_sid: Option<String>,
    /// The name of the actor.
    pub actor_name: Option<String>,
    /// The roles of the actor.
    pub roles: Vec<String>,
    /// The capabilities of the actor.
    pub capabilities: Vec<String>,
    /// `signed` or `dev_unsigned`; a `dev_unsigned` report is not deliverable.
    pub signature_profile: Option<String>,
}

impl SessionView {
    /// Builds the view from the `result` of `session.hello`.
    pub fn from_result(result: &Value) -> SessionView {
        let actor = result.get("actor").cloned().unwrap_or(Value::Null);
        SessionView {
            engine_version: text(result, "engine_version"),
            unicode_version: text(result, "unicode_version"),
            actor_sid: text(&actor, "sid"),
            actor_name: text(&actor, "name"),
            roles: list(result, "roles"),
            capabilities: list(result, "capabilities"),
            signature_profile: text(result, "signature_profile"),
        }
    }

    /// `true` when the host runs without a code-signing certificate.
    pub fn is_dev_unsigned(&self) -> bool {
        self.signature_profile.as_deref() == Some("dev_unsigned")
    }

    /// `true` when the actor holds a capability.
    pub fn has(&self, capability: &str) -> bool {
        self.capabilities.iter().any(|held| held == capability)
    }
}

/// One project, as the list and the header show it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProjectView {
    /// The project.
    pub project_id: Option<String>,
    /// What it loads into.
    pub target_application: Option<String>,
    /// The sink every run loads through.
    pub sink: Option<String>,
    /// The source profile of the study.
    pub source_profile: Option<String>,
    /// The state of the study in the portfolio (docs/24 §2).
    pub study_state: Option<String>,
}

impl ProjectView {
    /// Builds the view from the `result` of `project.get` or an item of
    /// `project.list`.
    pub fn from_result(result: &Value) -> ProjectView {
        ProjectView {
            project_id: text(result, "project_id"),
            target_application: text(result, "target_application"),
            sink: text(result, "sink"),
            source_profile: text(result, "source_profile"),
            study_state: text(result, "study_state"),
        }
    }
}

/// One run, as the run list and the board show it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RunView {
    /// The run.
    pub run_id: Option<String>,
    /// `ACTIVE`, `CLOSED`, `SUPERSEDED` or `ABANDONED`.
    pub state: Option<String>,
    /// The extract it was created on.
    pub extract_hash: Option<String>,
    /// The run it corrects, when it is a child run.
    pub parent_run: Option<String>,
    /// `full` or `delta`.
    pub scope: Option<String>,
}

impl RunView {
    /// Builds the view from an item of `run.list`.
    pub fn from_result(result: &Value) -> RunView {
        RunView {
            run_id: text(result, "run_id"),
            state: text(result, "state"),
            extract_hash: text(result, "extract_hash"),
            parent_run: text(result, "parent_run"),
            scope: text(result, "scope"),
        }
    }
}

/// The runs of `run.list`, in the order the host returned them.
pub fn runs_from_result(result: &Value) -> Result<Vec<RunView>, UiError> {
    let items = result
        .get("runs")
        .and_then(Value::as_array)
        .ok_or_else(|| UiError::Protocol("run.list carries no runs".to_string()))?;
    Ok(items.iter().map(RunView::from_result).collect())
}

/// The projects of a listing, in the order the host returned them.
pub fn projects_from_result(result: &Value) -> Result<Vec<ProjectView>, UiError> {
    let items = result
        .get("projects")
        .and_then(Value::as_array)
        .ok_or_else(|| UiError::Protocol("the listing carries no projects".to_string()))?;
    Ok(items.iter().map(ProjectView::from_result).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_session_view_reads_what_the_host_answers() {
        let result = json!({
            "engine_version": "0.1.0",
            "unicode_version": "15.1.0",
            "actor": {"sid": "S-1-5-21-1-1001", "name": "DOM\\jbolado"},
            "roles": ["Operator"],
            "capabilities": ["RUN", "EXTRACT"],
            "signature_profile": "dev_unsigned",
        });
        let view = SessionView::from_result(&result);
        assert_eq!(view.engine_version.as_deref(), Some("0.1.0"));
        assert_eq!(view.actor_name.as_deref(), Some("DOM\\jbolado"));
        assert_eq!(view.roles, vec!["Operator"]);
        assert!(view.has("RUN"));
        assert!(!view.has("APPROVE_CLOSE"));
        assert!(view.is_dev_unsigned());
    }

    #[test]
    fn a_missing_key_is_absent_and_not_an_error() {
        let view = SessionView::from_result(&json!({}));
        assert_eq!(view, SessionView::default());
        assert!(!view.is_dev_unsigned());
        assert!(!view.has("RUN"));
    }

    #[test]
    fn the_run_list_is_read_in_order() {
        let result = json!({"runs": [
            {"run_id": "run_1", "state": "SUPERSEDED", "extract_hash": "b3:e", "scope": "full"},
            {"run_id": "run_2", "state": "CLOSED", "parent_run": "run_1", "scope": "delta"},
        ]});
        let runs = runs_from_result(&result).unwrap();
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].state.as_deref(), Some("SUPERSEDED"));
        assert_eq!(runs[1].parent_run.as_deref(), Some("run_1"));
        assert_eq!(runs[1].scope.as_deref(), Some("delta"));
    }

    #[test]
    fn a_listing_without_its_key_is_a_protocol_error() {
        let err = runs_from_result(&json!({"items": []})).unwrap_err();
        assert!(matches!(err, UiError::Protocol(_)));
        let err = projects_from_result(&json!({})).unwrap_err();
        assert!(matches!(err, UiError::Protocol(_)));
    }

    #[test]
    fn a_view_model_carries_no_cell_value() {
        // The fields of the view models are ids, states and digests: a value
        // that the host sent in a result never becomes a field.
        let result = json!({
            "runs": [{"run_id": "run_1", "state": "ACTIVE", "extract_hash": "b3:e",
                      "cells": [{"address": "DM!A1", "value": "72.4"}]}]
        });
        let runs = runs_from_result(&result).unwrap();
        let text = format!("{runs:?}");
        assert!(!text.contains("72.4"), "{text}");
    }
}
