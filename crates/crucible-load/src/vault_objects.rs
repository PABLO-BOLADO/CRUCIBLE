//! `sink_vault_objects`: the secondary sink for non-casebook Vault object
//! records through `/vobjects` (docs/23 §5.4, docs/09 §3–§7, H-240).
//!
//! **What this module is.** The shaping of a bulk request and the mapping of
//! its answer, with the documented facts:
//!
//! * **500 records and 50 MB per request** (H-213);
//! * per-record results **in input order** (H-213), and `id_param_value`
//!   checked against the record's idempotency key;
//! * the mapping of docs/20 §9.2.1: `SUCCESS` + `created__sys` → `created`,
//!   `SUCCESS` + `updated__sys` → `updated`, a `WARNING` no-op →
//!   `unchanged`, a `FAILURE` → `rejected`;
//! * the burst headers `X-VaultAPI-BurstLimitRemaining` and
//!   `X-VaultAPI-ResponseDelay`, and the back-off near 10 % of the burst;
//! * `X-VaultAPI-ClientID`, generic per installation, with no project or
//!   person data (H-215);
//! * Record Migration Mode and the No Triggers header, **only** where the plan
//!   declares them.
//!
//! ⚠️ The exact body of the bulk request is not pinned by the documents: the
//! records are sent with their `idParam` and their fields, and the shape is
//! declared here (IMPLEMENTATION_NOTES.md D-155).

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crucible_core::error::{CrucibleError, ErrorCode, Result};

/// Records per bulk request (H-213).
pub const MAX_RECORDS_PER_REQUEST: usize = 500;
/// Bytes per bulk request (H-213).
pub const MAX_BYTES_PER_REQUEST: usize = 50 * 1024 * 1024;
/// The prefix of the client id, generic per installation (H-215).
pub const CLIENT_ID_PREFIX: &str = "crucible-migration-client-";
/// Below this fraction of the burst the broker backs off (docs/20 §9.2.2).
pub const BACK_OFF_BELOW_PERCENT: u64 = 10;

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::SchemaViolation)
        .with_address(format!("sink_vault_objects: {what}"))
}

/// One record of a bulk request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultRecord {
    /// The stable key `cr1-…`, sent as `idParam`.
    pub idempotency_key: String,
    /// Destination fields only; never a shadow column (docs/01 §6.3).
    pub fields: BTreeMap<String, Value>,
}

impl VaultRecord {
    /// The record as the request carries it.
    pub fn to_json(&self) -> Value {
        let mut value = serde_json::Map::new();
        value.insert("idParam".to_string(), json!(self.idempotency_key));
        for (name, field) in &self.fields {
            value.insert(name.clone(), field.clone());
        }
        Value::Object(value)
    }

    /// Bytes of the record, for the size limit.
    pub fn bytes(&self) -> usize {
        self.to_json().to_string().len()
    }
}

/// A bulk create/upsert request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkRequest {
    /// Object name.
    pub object: String,
    /// Records, at most [`MAX_RECORDS_PER_REQUEST`].
    pub records: Vec<VaultRecord>,
    /// Record Migration Mode, only when the plan declares it (H-212).
    pub migration_mode: bool,
    /// The No Triggers header, only when sign-off 1 approved it.
    pub no_triggers: bool,
}

impl BulkRequest {
    /// Checks the documented limits.
    pub fn check(&self) -> Result<()> {
        if self.records.is_empty() {
            return Err(refused("a bulk request carries at least one record"));
        }
        if self.records.len() > MAX_RECORDS_PER_REQUEST {
            return Err(refused("a bulk request carries at most 500 records"));
        }
        let bytes: usize = self.records.iter().map(VaultRecord::bytes).sum();
        if bytes > MAX_BYTES_PER_REQUEST {
            return Err(refused("a bulk request carries at most 50 MB"));
        }
        let mut seen: BTreeMap<&str, ()> = BTreeMap::new();
        for record in &self.records {
            if seen.insert(record.idempotency_key.as_str(), ()).is_some() {
                return Err(refused("a duplicate idParam fails the whole batch"));
            }
        }
        Ok(())
    }

    /// The body of the request.
    pub fn to_json(&self) -> Value {
        json!({
            "records": self.records.iter().map(VaultRecord::to_json).collect::<Vec<Value>>(),
        })
    }

    /// The headers the broker sends with it.
    pub fn headers(&self, client_id: &str) -> Vec<(String, String)> {
        let mut headers = vec![("X-VaultAPI-ClientID".to_string(), client_id.to_string())];
        if self.migration_mode {
            headers.push(("X-VaultAPI-MigrationMode".to_string(), "true".to_string()));
        }
        if self.no_triggers {
            headers.push(("X-VaultAPI-NoTriggers".to_string(), "true".to_string()));
        }
        headers
    }
}

/// The client id of this installation: generic, with no project or person.
pub fn client_id(version: &str) -> Result<String> {
    let id = format!("{CLIENT_ID_PREFIX}{version}");
    if id.len() > 100
        || !id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'_' || byte == b'-'
        })
    {
        return Err(refused(
            "the client id is alphanumeric with . _ - and at most 100 characters",
        ));
    }
    Ok(id)
}

/// Splits records into requests that respect both limits.
pub fn split(
    object: &str,
    records: &[VaultRecord],
    migration_mode: bool,
    no_triggers: bool,
) -> Vec<BulkRequest> {
    let mut requests = Vec::new();
    let mut chunk: Vec<VaultRecord> = Vec::new();
    let mut bytes = 0usize;
    for record in records {
        let size = record.bytes();
        if !chunk.is_empty()
            && (chunk.len() == MAX_RECORDS_PER_REQUEST || bytes + size > MAX_BYTES_PER_REQUEST)
        {
            requests.push(BulkRequest {
                object: object.to_string(),
                records: std::mem::take(&mut chunk),
                migration_mode,
                no_triggers,
            });
            bytes = 0;
        }
        bytes += size;
        chunk.push(record.clone());
    }
    if !chunk.is_empty() {
        requests.push(BulkRequest {
            object: object.to_string(),
            records: chunk,
            migration_mode,
            no_triggers,
        });
    }
    requests
}

/// One per-record result, as the load reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordResult {
    /// The key of the record.
    pub key: String,
    /// `created`, `updated`, `unchanged` or `rejected`.
    pub status: &'static str,
    /// Digest of the destination message of a rejection.
    pub message_hash: Option<String>,
}

/// Maps the answer of a bulk request (docs/20 §9.2.1).
///
/// The results come **in input order**; `id_param_value` is checked against
/// the record's key, and a result that names another record stops the mapping.
pub fn map_bulk_response(records: &[VaultRecord], response: &Value) -> Result<Vec<RecordResult>> {
    let items = response
        .get("data")
        .and_then(|data| data.get("results"))
        .and_then(Value::as_array)
        .or_else(|| response.get("results").and_then(Value::as_array))
        .ok_or_else(|| refused("the response of a bulk request carries no results"))?;
    if items.len() != records.len() {
        return Err(refused("the response has a different number of results"));
    }
    let mut out = Vec::with_capacity(records.len());
    for (record, item) in records.iter().zip(items) {
        if let Some(returned) = item.get("id_param_value").and_then(Value::as_str) {
            if returned != record.idempotency_key {
                return Err(refused("a result names another record than the one sent"));
            }
        }
        let status = item.get("status").and_then(Value::as_str).unwrap_or("");
        let event = item.get("event").and_then(Value::as_str).unwrap_or("");
        let message = item
            .get("errors")
            .and_then(Value::as_array)
            .map(|errors| {
                errors
                    .iter()
                    .filter_map(|error| error.get("message").and_then(Value::as_str))
                    .collect::<Vec<&str>>()
                    .join("; ")
            })
            .filter(|text| !text.is_empty());
        let mapped = match (status, event) {
            ("SUCCESS", "created__sys") => "created",
            ("SUCCESS", "updated__sys") => "updated",
            // A record-level WARNING with no change in values is a no-op.
            ("WARNING", _) => "unchanged",
            ("FAILURE", _) => "rejected",
            _ => {
                return Err(refused(&format!(
                    "the result {status}/{event} is not of the documented mapping"
                )))
            }
        };
        out.push(RecordResult {
            key: record.idempotency_key.clone(),
            status: mapped,
            message_hash: message
                .map(|text| crucible_core::hash::Hash::of(text.as_bytes()).to_b3()),
        });
    }
    Ok(out)
}

/// The burst headers of a response (docs/20 §9.2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Burst {
    /// `X-VaultAPI-BurstLimitRemaining`.
    pub remaining: Option<u64>,
    /// `X-VaultAPI-ResponseDelay`, in milliseconds.
    pub delay_ms: Option<u64>,
}

impl Burst {
    /// Reads the headers the broker recorded.
    pub fn from_headers(headers: &BTreeMap<String, String>) -> Burst {
        let number = |name: &str| {
            headers
                .get(name)
                .and_then(|value| value.parse::<u64>().ok())
        };
        Burst {
            remaining: number("x-vaultapi-burstlimitremaining"),
            delay_ms: number("x-vaultapi-responsedelay"),
        }
    }

    /// `true` when the broker must back off: the remaining burst is near 10 %
    /// of the limit, or the destination asked for a delay.
    pub fn must_back_off(&self, limit: u64) -> bool {
        if self.delay_ms.unwrap_or(0) > 0 {
            return true;
        }
        match self.remaining {
            Some(remaining) => remaining * 100 <= limit * BACK_OFF_BELOW_PERCENT,
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(key: &str) -> VaultRecord {
        VaultRecord {
            idempotency_key: key.to_string(),
            fields: BTreeMap::from([("name__v".to_string(), json!("Site 014"))]),
        }
    }

    #[test]
    fn the_limits_of_a_bulk_request_are_enforced() {
        let mut request = BulkRequest {
            object: "site__v".to_string(),
            records: (0..501)
                .map(|index| record(&format!("cr1-{index}")))
                .collect(),
            migration_mode: false,
            no_triggers: false,
        };
        assert!(request.check().is_err());
        request.records.truncate(500);
        request.check().unwrap();

        let mut duplicate = request.clone();
        duplicate.records[1] = record("cr1-0");
        assert!(duplicate.check().is_err());

        let empty = BulkRequest {
            object: "site__v".to_string(),
            records: Vec::new(),
            migration_mode: false,
            no_triggers: false,
        };
        assert!(empty.check().is_err());
    }

    #[test]
    fn records_are_split_by_count_and_by_size() {
        let records: Vec<VaultRecord> = (0..1200)
            .map(|index| record(&format!("cr1-{index}")))
            .collect();
        let requests = split("site__v", &records, false, false);
        assert_eq!(requests.len(), 3);
        for request in &requests {
            request.check().unwrap();
        }
        assert_eq!(
            requests.iter().map(|r| r.records.len()).sum::<usize>(),
            1200
        );

        // A single record larger than the limit is not split: it is refused.
        let big = VaultRecord {
            idempotency_key: "cr1-big".to_string(),
            fields: BTreeMap::from([(
                "blob__v".to_string(),
                json!("x".repeat(MAX_BYTES_PER_REQUEST)),
            )]),
        };
        let requests = split("site__v", &[big], false, false);
        assert!(requests[0].check().is_err());
    }

    #[test]
    fn the_headers_carry_the_client_id_and_only_the_declared_modes() {
        let id = client_id("0.1.0").unwrap();
        assert_eq!(id, "crucible-migration-client-0.1.0");
        assert!(client_id("a b").is_err());

        let request = BulkRequest {
            object: "site__v".to_string(),
            records: vec![record("cr1-a")],
            migration_mode: true,
            no_triggers: false,
        };
        let headers = request.headers(&id);
        assert!(headers
            .iter()
            .any(|(name, value)| name == "X-VaultAPI-ClientID" && value == &id));
        assert!(headers
            .iter()
            .any(|(name, value)| name == "X-VaultAPI-MigrationMode" && value == "true"));
        assert!(!headers
            .iter()
            .any(|(name, _)| name == "X-VaultAPI-NoTriggers"));
    }

    #[test]
    fn the_answer_is_mapped_in_input_order() {
        let records = vec![
            record("cr1-a"),
            record("cr1-b"),
            record("cr1-c"),
            record("cr1-d"),
        ];
        let response = json!({"data": {"results": [
            {"id_param_value": "cr1-a", "status": "SUCCESS", "event": "created__sys"},
            {"id_param_value": "cr1-b", "status": "SUCCESS", "event": "updated__sys"},
            {"id_param_value": "cr1-c", "status": "WARNING", "event": "created__sys"},
            {"id_param_value": "cr1-d", "status": "FAILURE", "event": "",
             "errors": [{"message": "value 72.4 is invalid"}]},
        ]}});
        let results = map_bulk_response(&records, &response).unwrap();
        assert_eq!(results[0].status, "created");
        assert_eq!(results[1].status, "updated");
        assert_eq!(results[2].status, "unchanged");
        assert_eq!(results[3].status, "rejected");
        // Only the digest of the message crosses.
        let text = format!("{results:?}");
        assert!(!text.contains("72.4"), "{text}");

        // A result that names another record stops the mapping.
        let lying = json!({"data": {"results": [
            {"id_param_value": "cr1-z", "status": "SUCCESS", "event": "created__sys"}
        ]}});
        assert!(map_bulk_response(&records[..1], &lying).is_err());
        // A result that is not of the documented mapping is refused.
        let unknown =
            json!({"data": {"results": [{"status": "SUCCESS", "event": "deleted__sys"}]}});
        assert!(map_bulk_response(&records[..1], &unknown).is_err());
    }

    #[test]
    fn the_broker_backs_off_near_ten_percent_or_on_a_delay() {
        let mut headers = BTreeMap::new();
        headers.insert(
            "x-vaultapi-burstlimitremaining".to_string(),
            "1999".to_string(),
        );
        let burst = Burst::from_headers(&headers);
        assert_eq!(burst.remaining, Some(1999));
        assert!(!burst.must_back_off(2000));
        headers.insert(
            "x-vaultapi-burstlimitremaining".to_string(),
            "190".to_string(),
        );
        assert!(Burst::from_headers(&headers).must_back_off(2000));
        headers.insert("x-vaultapi-responsedelay".to_string(), "250".to_string());
        assert!(Burst::from_headers(&headers).must_back_off(2000));
        // Without headers the broker does not invent a back-off.
        assert!(!Burst::default().must_back_off(2000));
    }
}
