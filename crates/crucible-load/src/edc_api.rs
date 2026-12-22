//! `sink_edc_api`: the public Clinical Data API (docs/23 §5.2, H-223).
//!
//! **What this module is.** The shaping of the calls and the mapping of their
//! answers, with the public limits of the API and the value formats of
//! docs/23 §4.1. It builds requests and reads responses; it never opens a
//! socket — the egress broker sends them (docs/01 §6.3).
//!
//! **What it cannot do, and says so** (✅ CONFIRMED S1):
//!
//! * no original user or original date on the data endpoints;
//! * no rule deactivation: every submitted form runs the study rules;
//! * no sign, freeze or lock endpoints.
//!
//! **The upsert answers `SUCCESS:UPDATED` even when nothing changed**, so the
//! response can never give `LOADED_UNCHANGED`: GATE 5.5 decides it from the
//! ledger's digest (docs/20 §9.2.1), and a value that is already equal after
//! `readback_normalize` is not sent at all.
//!
//! **Time is a parameter.** The rate budget counts calls in a window that the
//! caller declares; nothing here reads a clock (D2).

use serde_json::{json, Value};

use crucible_core::error::{CrucibleError, ErrorCode, Result};

/// Subjects per `create subjects` call (S1).
pub const MAX_SUBJECTS_PER_CALL: usize = 100;
/// Events per `set event dates` or `mark did not occur` call (S1).
pub const MAX_EVENTS_PER_CALL: usize = 100;
/// Forms per `set form data` call (S1).
pub const MAX_FORMS_PER_CALL: usize = 25;
/// Items per form in a `set form data` call (S1).
pub const MAX_ITEMS_PER_FORM: usize = 100;
/// Item groups of a combination update (S1).
pub const MAX_COMBINATION_ITEM_GROUPS: usize = 100;
/// Items of a combination update (S1).
pub const MAX_COMBINATION_ITEMS: usize = 500;
/// Records per `retrieve` page (S1).
pub const MAX_RETRIEVE_PAGE: usize = 1000;
/// Calls per five-minute burst window (S1).
pub const BURST_CALLS: u64 = 2000;
/// Seconds of the burst window.
pub const BURST_WINDOW_SECONDS: u64 = 300;
/// Logins per minute (S1).
pub const LOGINS_PER_MINUTE: u64 = 20;

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation).with_address(format!("sink_edc_api: {what}"))
}

/// A value in the format the target accepts (docs/23 §4.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireValue {
    /// A codelist value: the **code**, never the label.
    Code(String),
    /// A number as canonical decimal text.
    Number(String),
    /// A number with its unit **code**.
    Unit {
        /// Canonical decimal text.
        value: String,
        /// The unit code of the item's unit codelist.
        unit: String,
    },
    /// A date, `yyyy-MM-dd`, with `UN` for an unknown day or month.
    Date(String),
    /// An instant, ISO 8601 in UTC with `Z`.
    DateTime(String),
    /// A time, `HH:mm`.
    Time(String),
    /// A checkbox: only `true` and `false`.
    Boolean(bool),
    /// UTF-8 text, with the ASCII hyphen-minus only.
    Text(String),
}

impl WireValue {
    /// Checks the format before the value is sent.
    pub fn check(&self) -> Result<()> {
        let hyphen = |text: &str| {
            if text
                .chars()
                .any(|c| c == '\u{2010}' || c == '\u{2011}' || c == '\u{2212}')
            {
                Err(refused(
                    "a Unicode hyphen is refused: only the ASCII hyphen-minus is accepted",
                ))
            } else {
                Ok(())
            }
        };
        let decimal = |text: &str| {
            let (sign, digits) = match text.strip_prefix('-') {
                Some(rest) => (true, rest),
                None => (false, text),
            };
            let _ = sign;
            let mut parts = digits.split('.');
            let integer = parts.next().unwrap_or("");
            let fraction = parts.next();
            if parts.next().is_some()
                || integer.is_empty()
                || !integer.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(refused("a number is canonical decimal text"));
            }
            if let Some(fraction) = fraction {
                if fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(refused("a number is canonical decimal text"));
                }
            }
            Ok(())
        };
        match self {
            WireValue::Code(code) => {
                if code.is_empty() {
                    return Err(refused("a code is not empty"));
                }
                hyphen(code)
            }
            WireValue::Number(text) => {
                hyphen(text)?;
                decimal(text)
            }
            WireValue::Unit { value, unit } => {
                if unit.is_empty() {
                    return Err(refused("a unit code is not empty"));
                }
                hyphen(value)?;
                hyphen(unit)?;
                decimal(value)
            }
            WireValue::Date(text) => {
                hyphen(text)?;
                let parts: Vec<&str> = text.split('-').collect();
                if parts.len() != 3
                    || parts[0].len() != 4
                    || !parts[0].bytes().all(|b| b.is_ascii_digit())
                {
                    return Err(refused("a date is yyyy-MM-dd, with UN for an unknown part"));
                }
                // `UN` for an unknown part; otherwise the part must be a real
                // month or day.
                for (part, max) in [(parts[1], 12u32), (parts[2], 31u32)] {
                    if part == "UN" {
                        continue;
                    }
                    let number = part
                        .parse::<u32>()
                        .ok()
                        .filter(|value| part.len() == 2 && *value >= 1 && *value <= max);
                    if number.is_none() {
                        return Err(refused("a date is yyyy-MM-dd, with UN for an unknown part"));
                    }
                }
                // The known parts name a day that exists: 2025-02-31 does not.
                let filled = match (parts[1], parts[2]) {
                    ("UN", "UN") => format!("{}-01-01", parts[0]),
                    ("UN", _) => return Err(refused("a known day needs a known month")),
                    (month, "UN") => format!("{}-{month}-01", parts[0]),
                    _ => text.clone(),
                };
                if !crucible_core::timefmt::is_calendar_date(&filled) {
                    return Err(refused("the date is not a day of the calendar"));
                }
                Ok(())
            }
            WireValue::DateTime(text) => {
                hyphen(text)?;
                if !crucible_core::timefmt::is_utc_instant(text) {
                    return Err(refused("an instant is ISO 8601 in UTC with Z"));
                }
                Ok(())
            }
            WireValue::Time(text) => {
                let parts: Vec<&str> = text.split(':').collect();
                if parts.len() != 2
                    || parts[0].len() != 2
                    || parts[1].len() != 2
                    || !parts
                        .iter()
                        .all(|part| part.bytes().all(|b| b.is_ascii_digit()))
                {
                    return Err(refused("a time is HH:mm"));
                }
                Ok(())
            }
            WireValue::Boolean(_) => Ok(()),
            WireValue::Text(text) => hyphen(text),
        }
    }

    /// The value as the API carries it.
    pub fn to_json(&self) -> Value {
        match self {
            WireValue::Code(code) => json!(code),
            WireValue::Number(text) => json!(text),
            WireValue::Unit { value, unit } => json!({ "value": value, "unit": unit }),
            WireValue::Date(text) => json!(text),
            WireValue::DateTime(text) => json!(text),
            WireValue::Time(text) => json!(text),
            WireValue::Boolean(value) => json!(value),
            WireValue::Text(text) => json!(text),
        }
    }
}

/// The position of a form in the casebook hierarchy (docs/23 §2.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormKey {
    /// Site number.
    pub site: String,
    /// Subject.
    pub subject: String,
    /// Event group.
    pub event_group: String,
    /// Sequence of the event group.
    pub event_group_seq: u32,
    /// Event.
    pub event: String,
    /// Form.
    pub form: String,
    /// Sequence of the form.
    pub form_seq: u32,
}

impl FormKey {
    /// The key as the API carries it.
    pub fn to_json(&self) -> Value {
        json!({
            "site": self.site,
            "subject": self.subject,
            "event_group": self.event_group,
            "event_group_seq": self.event_group_seq,
            "event": self.event,
            "form": self.form,
            "form_seq": self.form_seq,
        })
    }
}

/// One item of a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemValue {
    /// Item name.
    pub item: String,
    /// The value in the format of docs/23 §4.1.
    pub value: WireValue,
    /// `change_reason`, when the plan declares one.
    pub change_reason: Option<String>,
}

/// The data of one form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormData {
    /// Where the form is.
    pub key: FormKey,
    /// Its items.
    pub items: Vec<ItemValue>,
    /// `externally_owned`: declared by the plan, never the default (S1).
    pub externally_owned: bool,
}

/// One event date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventDate {
    /// Site number.
    pub site: String,
    /// Subject.
    pub subject: String,
    /// Event group.
    pub event_group: String,
    /// Sequence of the event group.
    pub event_group_seq: u32,
    /// Event.
    pub event: String,
    /// The date, `yyyy-MM-dd` with `UN` for an unknown part.
    pub date: String,
}

/// One call of the public API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    /// Creates subjects; it creates the first event group and event, not their
    /// dates.
    CreateSubjects {
        /// Site number.
        site: String,
        /// Subjects to create.
        subjects: Vec<String>,
    },
    /// Sets event dates.
    SetEventDates {
        /// The dates.
        events: Vec<EventDate>,
    },
    /// Marks events as did-not-occur.
    MarkDidNotOccur {
        /// The events, with their optional reason.
        events: Vec<(EventDate, Option<String>)>,
    },
    /// Sets form data.
    SetFormData {
        /// The forms.
        forms: Vec<FormData>,
    },
    /// Submits a form: the on-screen Complete, which **runs the study rules**.
    SubmitForm {
        /// Where the form is.
        key: FormKey,
    },
}

impl Call {
    /// The name of the call, for the audit chain.
    pub fn name(&self) -> &'static str {
        match self {
            Call::CreateSubjects { .. } => "create_subjects",
            Call::SetEventDates { .. } => "set_event_dates",
            Call::MarkDidNotOccur { .. } => "mark_did_not_occur",
            Call::SetFormData { .. } => "set_form_data",
            Call::SubmitForm { .. } => "submit_form",
        }
    }

    /// Checks the public limits and the value formats of the call.
    pub fn check(&self) -> Result<()> {
        match self {
            Call::CreateSubjects { subjects, .. } => {
                if subjects.is_empty() || subjects.len() > MAX_SUBJECTS_PER_CALL {
                    return Err(refused("create subjects takes 1 to 100 subjects"));
                }
                Ok(())
            }
            Call::SetEventDates { events } => {
                if events.is_empty() || events.len() > MAX_EVENTS_PER_CALL {
                    return Err(refused("set event dates takes 1 to 100 events"));
                }
                for event in events {
                    WireValue::Date(event.date.clone()).check()?;
                }
                Ok(())
            }
            Call::MarkDidNotOccur { events } => {
                if events.is_empty() || events.len() > MAX_EVENTS_PER_CALL {
                    return Err(refused("mark did not occur takes 1 to 100 events"));
                }
                Ok(())
            }
            Call::SetFormData { forms } => {
                if forms.is_empty() || forms.len() > MAX_FORMS_PER_CALL {
                    return Err(refused("set form data takes 1 to 25 forms"));
                }
                for form in forms {
                    if form.items.is_empty() || form.items.len() > MAX_ITEMS_PER_FORM {
                        return Err(refused("a form of set form data takes 1 to 100 items"));
                    }
                    for item in &form.items {
                        item.value.check()?;
                    }
                }
                Ok(())
            }
            Call::SubmitForm { .. } => Ok(()),
        }
    }

    /// The body of the call, as the API expects it.
    pub fn to_json(&self) -> Value {
        match self {
            Call::CreateSubjects { site, subjects } => json!({
                "site": site,
                "subjects": subjects,
            }),
            Call::SetEventDates { events } => json!({
                "events": events
                    .iter()
                    .map(|event| json!({
                        "site": event.site,
                        "subject": event.subject,
                        "event_group": event.event_group,
                        "event_group_seq": event.event_group_seq,
                        "event": event.event,
                        "date": event.date,
                    }))
                    .collect::<Vec<Value>>(),
            }),
            Call::MarkDidNotOccur { events } => json!({
                "events": events
                    .iter()
                    .map(|(event, reason)| {
                        let mut value = json!({
                            "site": event.site,
                            "subject": event.subject,
                            "event_group": event.event_group,
                            "event_group_seq": event.event_group_seq,
                            "event": event.event,
                        });
                        if let Some(reason) = reason {
                            value["reason"] = json!(reason);
                        }
                        value
                    })
                    .collect::<Vec<Value>>(),
            }),
            Call::SetFormData { forms } => json!({
                "forms": forms
                    .iter()
                    .map(|form| {
                        let mut value = form.key.to_json();
                        value["externally_owned"] = json!(form.externally_owned);
                        value["items"] = Value::Object(
                            form.items
                                .iter()
                                .map(|item| {
                                    let mut entry = json!({ "value": item.value.to_json() });
                                    if let Some(reason) = &item.change_reason {
                                        entry["change_reason"] = json!(reason);
                                    }
                                    (item.item.clone(), entry)
                                })
                                .collect(),
                        );
                        value
                    })
                    .collect::<Vec<Value>>(),
            }),
            Call::SubmitForm { key } => key.to_json(),
        }
    }
}

/// Splits form data into calls that respect the public limits.
pub fn split_form_data(forms: &[FormData]) -> Vec<Call> {
    let mut calls = Vec::new();
    let mut chunk: Vec<FormData> = Vec::new();
    for form in forms {
        if chunk.len() == MAX_FORMS_PER_CALL {
            calls.push(Call::SetFormData {
                forms: std::mem::take(&mut chunk),
            });
        }
        chunk.push(form.clone());
    }
    if !chunk.is_empty() {
        calls.push(Call::SetFormData { forms: chunk });
    }
    calls
}

/// One per-record result of a response, as the load reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordResult {
    /// The key of the record the result belongs to.
    pub key: String,
    /// `created`, `updated` or `rejected`.
    pub status: &'static str,
    /// Digest of the destination message of a rejection.
    pub message_hash: Option<String>,
}

/// Maps the answer of an upsert call.
///
/// `SUCCESS:UPDATED` is `updated` even when nothing changed: the API cannot
/// tell a no-op (docs/20 §9.2.1), and GATE 5.5 decides `LOADED_UNCHANGED`
/// from the ledger's digest.
pub fn map_upsert_response(keys: &[String], response: &Value) -> Result<Vec<RecordResult>> {
    let items = response
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| refused("the response of an upsert carries no results"))?;
    if items.len() != keys.len() {
        return Err(refused("the response has a different number of results"));
    }
    let mut out = Vec::with_capacity(keys.len());
    for (key, item) in keys.iter().zip(items) {
        let status = item.get("status").and_then(Value::as_str).unwrap_or("");
        let (mapped, message) = match status {
            "SUCCESS:CREATED" => ("created", None),
            "SUCCESS:UPDATED" => ("updated", None),
            other if other.starts_with("FAILURE") => (
                "rejected",
                item.get("message")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            ),
            other => {
                return Err(refused(&format!(
                    "the status {other} is not of the public API"
                )))
            }
        };
        out.push(RecordResult {
            key: key.clone(),
            status: mapped,
            message_hash: message
                .map(|text| crucible_core::hash::Hash::of(text.as_bytes()).to_b3()),
        });
    }
    Ok(out)
}

/// The rate budget of the public API: 2,000 calls per five-minute window and
/// 20 logins per minute (S1).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RateBudget {
    window_start: u64,
    calls_in_window: u64,
    minute_start: u64,
    logins_in_minute: u64,
}

impl RateBudget {
    /// Charges `calls` at `now` (seconds); `login` charges one login as well.
    pub fn charge(&mut self, now: u64, calls: u64, login: bool) -> Result<()> {
        if now.saturating_sub(self.window_start) >= BURST_WINDOW_SECONDS {
            self.window_start = now;
            self.calls_in_window = 0;
        }
        if now.saturating_sub(self.minute_start) >= 60 {
            self.minute_start = now;
            self.logins_in_minute = 0;
        }
        if self.calls_in_window + calls > BURST_CALLS {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_address("sink_edc_api: the burst limit of the five-minute window"));
        }
        if login && self.logins_in_minute + 1 > LOGINS_PER_MINUTE {
            return Err(CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_address("sink_edc_api: the limit of logins per minute"));
        }
        self.calls_in_window += calls;
        if login {
            self.logins_in_minute += 1;
        }
        Ok(())
    }

    /// Calls still available in the current window.
    pub fn remaining(&self) -> u64 {
        BURST_CALLS.saturating_sub(self.calls_in_window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(items: usize) -> FormData {
        FormData {
            key: FormKey {
                site: "014".to_string(),
                subject: "XP301-014-0237".to_string(),
                event_group: "WK08".to_string(),
                event_group_seq: 1,
                event: "WK08".to_string(),
                form: "VS".to_string(),
                form_seq: 1,
            },
            items: (0..items)
                .map(|index| ItemValue {
                    item: format!("ITEM{index}"),
                    value: WireValue::Number("72.4".to_string()),
                    change_reason: None,
                })
                .collect(),
            externally_owned: true,
        }
    }

    #[test]
    fn the_value_formats_of_docs23_are_checked() {
        WireValue::Code("M".to_string()).check().unwrap();
        WireValue::Number("-72.40".to_string()).check().unwrap();
        WireValue::Unit {
            value: "72.4".to_string(),
            unit: "KG".to_string(),
        }
        .check()
        .unwrap();
        WireValue::Date("2019-03-UN".to_string()).check().unwrap();
        WireValue::DateTime("2025-03-14T09:30:00Z".to_string())
            .check()
            .unwrap();
        WireValue::Time("09:30".to_string()).check().unwrap();
        WireValue::Boolean(true).check().unwrap();
        WireValue::Text("a-b".to_string()).check().unwrap();

        // A Unicode hyphen is refused: the target's checks reject it.
        assert!(WireValue::Text("a\u{2011}b".to_string()).check().is_err());
        assert!(WireValue::Number("72,4".to_string()).check().is_err());
        assert!(WireValue::Number(".5".to_string()).check().is_err());
        assert!(WireValue::Date("2019-13-01".to_string()).check().is_err());
        assert!(WireValue::Date("2019-03".to_string()).check().is_err());
        assert!(WireValue::DateTime("2025-03-14T09:30:00".to_string())
            .check()
            .is_err());
        assert!(WireValue::Time("09:30:00".to_string()).check().is_err());
        assert!(WireValue::Code(String::new()).check().is_err());
    }

    #[test]
    fn the_public_limits_of_the_calls_are_enforced() {
        let call = Call::CreateSubjects {
            site: "014".to_string(),
            subjects: (0..101).map(|index| format!("S{index}")).collect(),
        };
        assert!(call.check().is_err());
        let call = Call::SetFormData {
            forms: (0..26).map(|_| form(1)).collect(),
        };
        assert!(call.check().is_err());
        let call = Call::SetFormData {
            forms: vec![form(101)],
        };
        assert!(call.check().is_err());
        let call = Call::SetFormData {
            forms: vec![form(100)],
        };
        call.check().unwrap();
    }

    #[test]
    fn form_data_is_split_into_calls_of_at_most_25_forms() {
        let forms: Vec<FormData> = (0..60).map(|_| form(2)).collect();
        let calls = split_form_data(&forms);
        assert_eq!(calls.len(), 3);
        for call in &calls {
            call.check().unwrap();
        }
        // Nothing is lost and nothing is repeated.
        let sent: usize = calls
            .iter()
            .map(|call| match call {
                Call::SetFormData { forms } => forms.len(),
                _ => 0,
            })
            .sum();
        assert_eq!(sent, 60);
    }

    #[test]
    fn the_body_carries_the_declared_externally_owned_and_the_item_values() {
        let call = Call::SetFormData {
            forms: vec![FormData {
                key: form(1).key,
                items: vec![ItemValue {
                    item: "VSORRES_WEIGHT".to_string(),
                    value: WireValue::Unit {
                        value: "72.4".to_string(),
                        unit: "KG".to_string(),
                    },
                    change_reason: Some("migration".to_string()),
                }],
                externally_owned: false,
            }],
        };
        let body = call.to_json();
        let form = &body["forms"][0];
        assert_eq!(form["externally_owned"], json!(false));
        assert_eq!(
            form["items"]["VSORRES_WEIGHT"]["value"]["value"],
            json!("72.4")
        );
        assert_eq!(
            form["items"]["VSORRES_WEIGHT"]["value"]["unit"],
            json!("KG")
        );
        assert_eq!(
            form["items"]["VSORRES_WEIGHT"]["change_reason"],
            json!("migration")
        );
    }

    #[test]
    fn an_upsert_answer_maps_its_statuses_and_hashes_the_messages() {
        let keys = vec!["k1".to_string(), "k2".to_string(), "k3".to_string()];
        let response = json!({"results": [
            {"status": "SUCCESS:CREATED"},
            {"status": "SUCCESS:UPDATED"},
            {"status": "FAILURE:INVALID_DATA", "message": "value 72.4 is invalid"},
        ]});
        let results = map_upsert_response(&keys, &response).unwrap();
        assert_eq!(results[0].status, "created");
        assert_eq!(results[1].status, "updated");
        assert_eq!(results[2].status, "rejected");
        // The message may repeat the value: only its digest crosses.
        let text = format!("{results:?}");
        assert!(!text.contains("72.4"), "{text}");
        assert!(results[2].message_hash.is_some());

        // A response of another length is refused.
        assert!(map_upsert_response(&keys[..2], &response).is_err());
        // A status that is not of the public API is refused.
        let unknown = json!({"results": [{"status": "SUCCESS:MERGED"}]});
        assert!(map_upsert_response(&keys[..1], &unknown).is_err());
    }

    #[test]
    fn the_rate_budget_counts_calls_and_logins_in_their_windows() {
        let mut budget = RateBudget::default();
        budget.charge(0, 1999, true).unwrap();
        assert_eq!(budget.remaining(), 1);
        budget.charge(10, 1, false).unwrap();
        assert_eq!(budget.remaining(), 0);
        assert!(budget.charge(11, 1, false).is_err());
        // The window restarts after five minutes.
        budget.charge(301, 100, false).unwrap();
        assert_eq!(budget.remaining(), 1900);
        // Twenty logins a minute: the twentieth is allowed, the twenty-first
        // is not, and a minute later the window starts again.
        for _ in 0..20 {
            budget.charge(302, 1, true).unwrap();
        }
        assert!(budget.charge(302, 1, true).is_err());
        budget.charge(363, 1, true).unwrap();
    }
}
