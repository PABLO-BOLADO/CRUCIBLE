//! The **signed decisions** of a run (docs/07 §3, docs/11, H-249, H-250).
//!
//! A decision is not a value of A: it is a signed act of a named role that
//! tells the gates what to do with a cell, a row, a column or a pattern. The
//! host records them in the run directory (`decisions.json`); GATE 3 reads
//! them and transforms A with them; the evidence of the run keeps them.
//!
//! | Decision | What it changes |
//! | --- | --- |
//! | `did_not_occur` | a declared event instance that did not happen (docs/04 §2.17.3) |
//! | `load_dependencies` | the order of the loads: a dependent item group goes in a later load |
//! | `policy` | a date policy (`date-dmy` for one site) or a structural derivation (`assign_unscheduled`, docs/21 §0.7) |
//! | `amendment` | a pattern resolved in bulk (`ACCEPT`, `normalize_unit`) |
//! | `row_decision` | one row: `CORRECT` (signed values), `SKIP` (proven `NO_INFORMATION`), `LOAD_SUPPLEMENTAL` (whole into the supplemental form) or `SPONSOR_DECLINED` |
//! | `column_decision` | one column that is not carried, with its triage and its outcome |
//! | `sponsor_decision` | the external sign-off of the sponsor's data owner |
//!
//! **Nothing here is a value of A.** A correction carries the *target wire
//! value* of an item (docs/23 §4.1), never a source cell; the RAW cell of A
//! stays what the extract holds and the shadow columns keep its digest.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The schema of the decisions of a run.
pub const DECISIONS_SCHEMA: &str = "crucible.decisions.v1";

/// One declared event that did not occur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DidNotOccur {
    /// The site.
    pub site: String,
    /// The subject.
    pub subject: String,
    /// The event.
    pub event: String,
    /// The reason, from codelist `DNOREASON`.
    pub dno_reason: String,
    /// Why the run declares it.
    #[serde(default)]
    pub basis: String,
}

/// The item groups a load dependency moves to a later load.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dependent {
    /// The source dataset.
    #[serde(default)]
    pub source: String,
    /// The union tag of the pair.
    #[serde(default)]
    pub union_tag: Option<String>,
    /// The form.
    pub form: String,
    /// The item group.
    #[serde(default)]
    pub item_group: Option<String>,
    /// Only item groups that hold `item` with `value` depend on the parent
    /// (C_massive: the `CREAT` central-lab group, `LBTESTCD = CREAT`). Absent:
    /// every item group of the form depends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// The value the item must hold, with `item`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Only item groups whose event group is **post-baseline** depend on the
    /// parent: this names the baseline event group, and every group the design
    /// orders **at or before** it is not held (its parent event already exists,
    /// and nothing of the casebook precedes the baseline). C_massive's `BL`:
    /// the screening and baseline `CREAT` groups are not held, only the ones
    /// collected afterwards (docs/23 §2.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude_event_group: Option<String>,
}

/// What a dependent item group depends on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependsOn {
    /// The form it depends on.
    pub form: String,
    /// Same subject.
    #[serde(default)]
    pub same_subject: bool,
    /// Same event.
    #[serde(default)]
    pub same_event: bool,
}

/// One declared load dependency.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadDependency {
    /// The identifier.
    pub id: String,
    /// What is moved to the later load.
    pub dependent: Dependent,
    /// What it depends on.
    pub depends_on: DependsOn,
    /// The effect, in words.
    #[serde(default)]
    pub effect: String,
}

/// One load of a run's **load plan** (docs/10 §0.3.5, docs/23 §2.3): the form
/// files it carries, whether it carries the events, the side streams and the
/// destination inject, and whether it is the **corrective** load of a child
/// run. C_massive needs three loads for `run_2` (L1 events + DM + VS, L2
/// LB + AE + CM, L3 queries + attributes) and one corrective load for `run_3`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadSpec {
    /// The name of the load (`L1`…).
    pub name: String,
    /// The forms it writes; `None` writes no form file (the side-stream load).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forms: Option<Vec<String>>,
    /// Whether it carries `events.csv`.
    #[serde(default)]
    pub events: bool,
    /// Whether it carries `queries.csv`.
    #[serde(default)]
    pub queries: bool,
    /// Whether it carries `attributes.csv`.
    #[serde(default)]
    pub attributes: bool,
    /// The destination inject file, when the load carries one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inject: Option<String>,
    /// `true` for the corrective load of a child run: it sends only the rows
    /// the parent could not load, and holds nothing.
    #[serde(default)]
    pub corrective: bool,
}

/// The load plan of a run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadPlan {
    /// The loads, in order.
    #[serde(default)]
    pub loads: Vec<LoadSpec>,
}

impl LoadPlan {
    /// `true` when one of the loads is the corrective load of a child run.
    pub fn corrective(&self) -> bool {
        self.loads.iter().any(|load| load.corrective)
    }
}

/// The scope of a policy or an amendment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    /// The source dataset.
    #[serde(default)]
    pub dataset: Option<String>,
    /// The source column.
    #[serde(default)]
    pub column: Option<String>,
    /// The columns.
    #[serde(default)]
    pub columns: Vec<String>,
    /// The site.
    #[serde(default)]
    pub site: Option<String>,
    /// The sites, when the policy names several.
    #[serde(default)]
    pub sites: Vec<String>,
}

/// The `event_date` of `assign_unscheduled`: one INTERP input for every pair
/// (a single name) or one per dataset (a map).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EventDateSpec {
    /// `dataset -> the column that gives the event date`.
    Map(BTreeMap<String, String>),
    /// The one input every pair uses; a qualified name is accepted.
    Single(String),
}

impl EventDateSpec {
    /// The input that applies to a dataset, if any.
    pub fn of(&self, dataset: &str) -> Option<&str> {
        match self {
            EventDateSpec::Map(map) => map.get(dataset).map(String::as_str),
            EventDateSpec::Single(name) => Some(name.as_str()),
        }
    }

    /// Every input the policy names.
    pub fn names(&self) -> Vec<&str> {
        match self {
            EventDateSpec::Map(map) => map.values().map(String::as_str).collect(),
            EventDateSpec::Single(name) => vec![name.as_str()],
        }
    }
}

/// The rule that declares the events that did not occur: the scheduled events
/// of the design that have no instance for the subject (docs/04 §2.17.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DidNotOccurRule {
    /// What the rule covers, in words.
    #[serde(default)]
    pub scope: String,
    /// The reason by situation: `after_dropout` and `otherwise`.
    #[serde(default)]
    pub reason: BTreeMap<String, String>,
}

impl DidNotOccurRule {
    /// The reason of an event that comes after the subject's last visit.
    pub fn after_dropout(&self) -> &str {
        self.reason
            .get("after_dropout")
            .map(String::as_str)
            .unwrap_or("MISSED")
    }

    /// The reason of any other event.
    pub fn otherwise(&self) -> &str {
        self.reason
            .get("otherwise")
            .map(String::as_str)
            .unwrap_or("MISSED")
    }
}

/// The parameters of `assign_unscheduled` (docs/21 §0.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unscheduled {
    /// Always `assign_unscheduled`.
    pub op: String,
    /// The unscheduled event group of the design.
    pub event_group: String,
    /// The event of that group.
    pub event: String,
    /// `event_missing`, the only value.
    #[serde(default)]
    pub applies_to: String,
    /// The ordered INTERP inputs that make one instance.
    #[serde(default)]
    pub group_by: Vec<String>,
    /// The INTERP input that gives the event date of the instance.
    #[serde(default)]
    pub event_date: Option<EventDateSpec>,
}

/// One policy in force.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    /// The identifier.
    pub id: String,
    /// `date_policy` or `CHANGE_OPS`.
    pub kind: String,
    /// The pattern it decides.
    #[serde(default)]
    pub pattern: Option<String>,
    /// Its scope.
    #[serde(default)]
    pub scope: Option<Scope>,
    /// The rule of a date policy (`date-dmy`, `date-mdy`).
    #[serde(default)]
    pub rule: Option<String>,
    /// The structural derivation of a `CHANGE_OPS` policy.
    #[serde(default)]
    pub operation: Option<Unscheduled>,
    /// The role that decided it.
    #[serde(default)]
    pub role: Option<String>,
    /// The identity that decided it.
    #[serde(default)]
    pub identity: Option<String>,
}

/// One cell a decision names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellRef {
    /// The source dataset.
    pub dataset: String,
    /// The row of the XPT file, **1-based** (the first data row is 1).
    pub xpt_row: u64,
    /// The source column, or `*` for the whole row.
    #[serde(default)]
    pub column: Option<String>,
}

/// One amendment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Amendment {
    /// The identifier.
    pub id: String,
    /// `ACCEPT` or `normalize_unit`.
    #[serde(default)]
    pub action: Option<String>,
    /// The kind, when the amendment is an operation.
    #[serde(default)]
    pub kind: Option<String>,
    /// The pattern it resolves.
    #[serde(default)]
    pub pattern: Option<String>,
    /// The cells it accepts, or the number of cells of an operation.
    #[serde(default)]
    pub cells: serde_json::Value,
    /// Its scope, for an operation.
    #[serde(default)]
    pub scope: Option<Scope>,
    /// The profile before.
    #[serde(default)]
    pub profile_before: Option<String>,
    /// The profile after.
    #[serde(default)]
    pub profile_after: Option<String>,
}

/// What a row decision does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RowAction {
    /// The row is migrated with the signed values.
    Correct,
    /// The row carries no information: it is not sent (only with a proof).
    Skip,
    /// The row is loaded whole into the supplemental form of its dataset
    /// (docs/23 §3.7, H-266).
    LoadSupplemental,
    /// The sponsor declined it in an external signed decision.
    SponsorDeclined,
    /// The row is quarantined for now.
    Quarantine,
    /// A quarantined row is released.
    ReleaseQuarantine,
}

impl RowAction {
    /// The textual form.
    pub fn as_str(self) -> &'static str {
        match self {
            RowAction::Correct => "CORRECT",
            RowAction::Skip => "SKIP",
            RowAction::LoadSupplemental => "LOAD_SUPPLEMENTAL",
            RowAction::SponsorDeclined => "SPONSOR_DECLINED",
            RowAction::Quarantine => "QUARANTINE",
            RowAction::ReleaseQuarantine => "RELEASE_QUARANTINE",
        }
    }
}

/// One row decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowDecision {
    /// The source dataset.
    pub dataset: String,
    /// The row of the XPT file, **1-based**.
    pub xpt_row: u64,
    /// The destination form the decision is about, when the dataset feeds
    /// several and the row is decided in one of them only (docs/11 §3.1: "in
    /// the pair that feeds that object"). Absent: the row, in every form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    /// What the decision does.
    pub action: RowAction,
    /// The signed values: an item, a source column or a component of the
    /// structural key (`event`, `subject`, `site`, `event_date`).
    #[serde(default)]
    pub value: BTreeMap<String, String>,
    /// The cells the decision names.
    #[serde(default)]
    pub cells: Vec<CellRef>,
    /// The reason code of the defect it decides.
    #[serde(default)]
    pub reason_code: Option<String>,
    /// The record the decision names, when the source has one.
    #[serde(default)]
    pub record_id: Option<String>,
    /// The subject it names.
    #[serde(default)]
    pub subject: Option<String>,
    /// The external sign-off of the sponsor, for `SPONSOR_DECLINED`.
    #[serde(default)]
    pub sponsor_signoff: Option<String>,
    /// The reference of a `LOAD_SUPPLEMENTAL` decision (the sponsor's
    /// sign-off or another signed reference), when it is not `sponsor_signoff`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// The proof of a `SKIP`.
    #[serde(default)]
    pub proof: Option<serde_json::Value>,
}

impl RowDecision {
    /// The **delivery index** of the row in the source file: the XPT row
    /// minus one (docs/02 §B.11 `read_seq`).
    ///
    /// A decision addresses a row of the **source file**, which is not the
    /// `row_ordinal` of the extract: the extract orders the rows of an object
    /// by its declared key (IMPLEMENTATION_NOTES.md D-190).
    pub fn read_seq(&self) -> u64 {
        self.xpt_row.saturating_sub(1)
    }

    /// `true` when the decision keeps the row out of B in a normal pair
    /// (`SKIP`, `SPONSOR_DECLINED` or `LOAD_SUPPLEMENTAL`, which sends the row
    /// to its dataset's supplemental form instead).
    pub fn is_not_sent(&self) -> bool {
        matches!(
            self.action,
            RowAction::Skip | RowAction::SponsorDeclined | RowAction::LoadSupplemental
        )
    }

    /// The reference of a `LOAD_SUPPLEMENTAL` decision: `reference` or the
    /// sponsor's sign-off.
    pub fn supplemental_reference(&self) -> Option<&str> {
        self.reference
            .as_deref()
            .or(self.sponsor_signoff.as_deref())
            .map(str::trim)
            .filter(|text| !text.is_empty())
    }

    /// The `SUPPREASON` text of a `LOAD_SUPPLEMENTAL` decision: its mandatory
    /// reason code and its reference. `None` when the decision is incomplete.
    pub fn supplemental_reason(&self) -> Option<String> {
        if self.action != RowAction::LoadSupplemental {
            return None;
        }
        let reason = self.reason_code.as_deref()?.trim();
        let reference = self.supplemental_reference()?;
        if reason.is_empty() {
            return None;
        }
        Some(format!("{reason} ({reference})"))
    }
}

/// One column decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnDecision {
    /// The source dataset.
    pub dataset: String,
    /// The source column.
    #[serde(default)]
    pub column: Option<String>,
    /// The reason code.
    #[serde(default)]
    pub reason_code: Option<String>,
    /// The triage class.
    #[serde(default)]
    pub triage: Option<String>,
    /// What the source outcome is.
    #[serde(default)]
    pub source_outcome: Option<String>,
    /// What the decision does.
    #[serde(default)]
    pub action: Option<String>,
    /// The design change that carries it.
    #[serde(default)]
    pub design_change: Option<String>,
    /// The external sign-off.
    #[serde(default)]
    pub sponsor_signoff: Option<String>,
}

impl ColumnDecision {
    /// `true` when the decision drops the source column as `NO_INFORMATION`
    /// (`action = "NO_INFORMATION"`, the outcome of `crucible column` of
    /// docs/11 §3.2).
    pub fn actions_no_information(&self) -> bool {
        matches!(self.action.as_deref(), Some("NO_INFORMATION"))
    }
}

/// One external decision of the sponsor's data owner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SponsorDecision {
    /// The identifier.
    pub id: String,
    /// The decision.
    pub decision: String,
    /// What it decides.
    #[serde(default)]
    pub subject_of_decision: Option<String>,
    /// The design change it signs.
    #[serde(default)]
    pub design_change: Option<String>,
    /// What the rows end as.
    #[serde(default)]
    pub rows_outcome: Option<String>,
}

/// Every decision of a run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decisions {
    /// The schema tag.
    #[serde(default = "schema")]
    pub schema: String,
    /// The declared events that did not occur.
    #[serde(default)]
    pub did_not_occur: Vec<DidNotOccur>,
    /// The rule that declares them, when the plan declares a rule and not a
    /// list (the scheduled events of the design with no instance).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub did_not_occur_rule: Option<DidNotOccurRule>,
    /// The declared load dependencies.
    #[serde(default)]
    pub load_dependencies: Vec<LoadDependency>,
    /// The load plan of the run, when it loads in several packages (docs/10
    /// §0.3.5). Absent: one load of the whole package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load_plan: Option<LoadPlan>,
    /// The status map of the legacy queries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_status_map: Option<serde_json::Value>,
    /// The policies in force.
    #[serde(default)]
    pub policies: Vec<Policy>,
    /// The amendments.
    #[serde(default)]
    pub amendments: Vec<Amendment>,
    /// The row decisions.
    #[serde(default)]
    pub row_decisions: Vec<RowDecision>,
    /// The column decisions.
    #[serde(default)]
    pub column_decisions: Vec<ColumnDecision>,
    /// The external decisions of the sponsor.
    #[serde(default)]
    pub sponsor_decisions: Vec<SponsorDecision>,
}

fn schema() -> String {
    DECISIONS_SCHEMA.to_string()
}

impl Decisions {
    /// The digest of the decisions that change B or how it is loaded: all of
    /// them but the ones on a column that is not carried and the decisions of
    /// the sponsor, which sign-off 2 reads and the transformation does not.
    pub fn applied_digest(&self) -> crucible_core::error::Result<String> {
        let applied = Decisions {
            column_decisions: Vec::new(),
            sponsor_decisions: Vec::new(),
            ..self.clone()
        };
        crucible_core::jcs::to_value(&applied)
            .ok()
            .and_then(|value| crucible_core::jcs::jcs(&value).ok())
            .map(|bytes| crucible_core::hash::Hash::of(&bytes).to_b3())
            .ok_or_else(|| {
                crucible_core::error::CrucibleError::new(
                    crucible_core::error::ErrorCode::InvariantBroken,
                )
                .with_address("decisions: the decisions are not JCS")
            })
    }

    /// The decision on a whole row of a dataset, by the **delivery index** of
    /// the row in the source (`read_seq`). One that names a form is not one.
    pub fn row_at(&self, dataset: &str, read_seq: u64) -> Option<&RowDecision> {
        self.row_decisions.iter().find(|decision| {
            decision.form.is_none()
                && decision.dataset == dataset
                && decision.read_seq() == read_seq
        })
    }

    /// The decision on a row in one form: the one that names the form, or the
    /// one on the whole row.
    pub fn row_in_form(&self, dataset: &str, form: &str, read_seq: u64) -> Option<&RowDecision> {
        self.row_decisions
            .iter()
            .find(|decision| {
                decision.form.as_deref() == Some(form)
                    && decision.dataset == dataset
                    && decision.read_seq() == read_seq
            })
            .or_else(|| self.row_at(dataset, read_seq))
    }

    /// The rule a date policy declares for a dataset, a column and a site.
    pub fn date_rule(&self, dataset: &str, column: &str, site: &str) -> Option<&str> {
        self.policies
            .iter()
            .filter(|policy| policy.kind == "date_policy")
            .filter_map(|policy| {
                let scope = policy.scope.as_ref()?;
                if scope.dataset.as_deref() != Some(dataset)
                    || scope.column.as_deref() != Some(column)
                {
                    return None;
                }
                if scope.site.as_deref() != Some(site) && !scope.sites.iter().any(|s| s == site) {
                    return None;
                }
                policy.rule.as_deref()
            })
            .next()
    }

    /// The `assign_unscheduled` policy in force.
    pub fn unscheduled(&self) -> Option<&Unscheduled> {
        self.policies
            .iter()
            .filter(|policy| policy.kind == "CHANGE_OPS")
            .filter_map(|policy| policy.operation.as_ref())
            .find(|operation| operation.op == "assign_unscheduled")
    }

    /// Is the dataset's pair moved to a later load by a dependency?
    pub fn depends_on(&self, dataset: &str) -> Option<&LoadDependency> {
        self.load_dependencies
            .iter()
            .find(|dependency| dependency.dependent.source == dataset)
    }

    /// Is the row decided as not sent?
    pub fn not_sent_at(&self, dataset: &str, read_seq: u64) -> Option<&RowDecision> {
        self.row_at(dataset, read_seq)
            .filter(|decision| decision.is_not_sent())
    }

    /// The `LOAD_SUPPLEMENTAL` decision of a row, whichever form it names.
    /// A normal pair treats the row as not sent when this is `Some`.
    pub fn load_supplemental_at(&self, dataset: &str, read_seq: u64) -> Option<&RowDecision> {
        self.row_decisions.iter().find(|decision| {
            decision.action == RowAction::LoadSupplemental
                && decision.dataset == dataset
                && decision.read_seq() == read_seq
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decisions() -> Decisions {
        serde_json::from_str(
            r#"{
              "did_not_occur": [{"site":"001","subject":"S1","event":"WK24","dno_reason":"MISSED"}],
              "load_dependencies": [{"id":"DEP","dependent":{"source":"LB","form":"LB"},
                                     "depends_on":{"form":"VS","same_subject":true,"same_event":true}}],
              "policies": [
                {"id":"POL-1","kind":"date_policy","scope":{"dataset":"LBLOC","column":"LBDAT","site":"002"},"rule":"date-dmy"},
                {"id":"POL-2","kind":"CHANGE_OPS","pattern":"HIERARCHY_INCOMPLETE",
                 "operation":{"op":"assign_unscheduled","event_group":"UNS","event":"UNS",
                              "applies_to":"event_missing","group_by":["SUBJID","EVENTOID"],
                              "event_date":{"SV":"SVSTDAT","LBLOC":"LBDAT"}}}
              ],
              "row_decisions": [
                {"dataset":"DM","xpt_row":50,"action":"CORRECT","value":{"SEX":"F"}},
                {"dataset":"VS","xpt_row":86,"action":"SKIP"}
              ]
            }"#,
        )
        .expect("the decisions parse")
    }

    #[test]
    fn a_row_is_found_by_its_delivery_index() {
        let decisions = decisions();
        // `xpt_row` is 1-based; the delivery index of the source is 0-based.
        assert_eq!(
            decisions.row_at("DM", 49).map(|d| d.action),
            Some(RowAction::Correct)
        );
        assert!(decisions.row_at("DM", 50).is_none());
        assert!(decisions.not_sent_at("VS", 85).is_some());
        assert!(decisions.not_sent_at("DM", 49).is_none());
    }

    #[test]
    fn a_date_policy_is_read_per_site() {
        let decisions = decisions();
        assert_eq!(
            decisions.date_rule("LBLOC", "LBDAT", "002"),
            Some("date-dmy")
        );
        assert_eq!(decisions.date_rule("LBLOC", "LBDAT", "003"), None);
    }

    #[test]
    fn a_policy_may_name_several_sites_and_one_event_date() {
        let decisions: Decisions = serde_json::from_str(
            r#"{"policies":[{"id":"P","kind":"date_policy",
                 "scope":{"dataset":"LBLOC","column":"LBDAT","sites":["024","026"]},"rule":"date-dmy"},
                {"id":"U","kind":"CHANGE_OPS","operation":{"op":"assign_unscheduled","event_group":"UNS",
                 "event":"UNS","applies_to":"event_missing","group_by":["LBLOC.EVENTOID"],
                 "event_date":"LBLOC.LBDAT"}}],
                "did_not_occur_rule":{"scope":"scheduled events",
                 "reason":{"after_dropout":"DISC","otherwise":"MISSED"}}}"#,
        )
        .expect("the decisions parse");
        assert_eq!(
            decisions.date_rule("LBLOC", "LBDAT", "026"),
            Some("date-dmy")
        );
        assert_eq!(decisions.date_rule("LBLOC", "LBDAT", "027"), None);
        let policy = decisions.unscheduled().expect("the policy");
        assert_eq!(
            policy.event_date.as_ref().and_then(|date| date.of("LBLOC")),
            Some("LBLOC.LBDAT")
        );
        let rule = decisions.did_not_occur_rule.as_ref().expect("the rule");
        assert_eq!(rule.after_dropout(), "DISC");
        assert_eq!(rule.otherwise(), "MISSED");
    }

    #[test]
    fn the_unscheduled_policy_and_the_dependency_are_found() {
        let decisions = decisions();
        let policy = decisions.unscheduled().expect("the policy");
        assert_eq!(policy.event_group, "UNS");
        assert_eq!(policy.group_by, vec!["SUBJID", "EVENTOID"]);
        assert_eq!(
            decisions
                .depends_on("LB")
                .map(|d| d.depends_on.form.as_str()),
            Some("VS")
        );
        assert!(decisions.depends_on("VS").is_none());
    }
}
