//! The egress broker (docs/01 §6.3, docs/20 §9, docs/14 §6).
//!
//! The engine's worker never opens a socket: it writes each batch, encrypted,
//! to `<queue>/batches/` and waits for `<queue>/responses/`
//! (`crucible_load::broker::BrokerQueue`). This crate is the other side, the
//! only process with a network: it reads a batch, sends it to the destination,
//! and writes the answer the worker checks (the batch id and the digest of the
//! batch's plaintext).
//!
//! **What it sends.** The `sink_vault_objects` batches, through the `/vobjects`
//! surface of the API (`crucible_load::vault_objects`): `create` and `upsert`
//! as bulk requests of at most 500 records, `exists` and `read_back` by
//! `idParam`, `lookup` over the object's records. A batch of another sink or
//! operation is answered with every record `not_sent`, never guessed.
//!
//! **Where it can send it.** Only to the local test double (vaultsim) on
//! 127.0.0.1 over plain HTTP ([`http::Client`]): TLS and the certificate-name
//! allow-list of a real destination are not built.

#![deny(unsafe_code)]
#![deny(missing_debug_implementations)]

pub mod http;

use std::path::Path;

use crucible_core::age::{Identity as AgeIdentity, Recipient};
use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::hash::Hash;
use crucible_load::broker::{
    Batch, Response, ResponseError, ResponseRate, ResponseResult, BATCH_SCHEMA, RESPONSE_SCHEMA,
};
use crucible_load::vault_objects::{self, Burst, VaultRecord};
use serde_json::Value;

/// The sink this broker sends.
pub const SINK: &str = "sink_vault_objects";

/// Attempts per request when the destination asks to slow down.
pub const ATTEMPTS: u32 = 3;

fn refused(what: &str) -> CrucibleError {
    CrucibleError::new(ErrorCode::PreconditionFailed).with_address(format!("broker: {what}"))
}

/// The credentials of one identity: read from the environment by the
/// executable, kept in memory only while it runs.
#[derive(Clone)]
pub struct Credentials {
    /// User name.
    pub user: String,
    /// Password.
    pub password: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

/// The destination of one identity.
#[derive(Debug)]
pub struct Destination {
    client: http::Client,
    version: String,
    credentials: Credentials,
    client_id: String,
    session: Option<String>,
    burst: Burst,
}

impl Destination {
    /// The destination at `url` (loopback only), API version `version`.
    pub fn new(url: &str, version: &str, credentials: Credentials) -> Result<Destination> {
        Ok(Destination {
            client: http::Client::new(url)?,
            version: version.to_string(),
            credentials,
            client_id: vault_objects::client_id(version)?,
            session: None,
            burst: Burst::default(),
        })
    }

    fn login(&mut self) -> Result<String> {
        if let Some(session) = &self.session {
            return Ok(session.clone());
        }
        let body = format!(
            "username={}&password={}",
            http::form_encode(&self.credentials.user),
            http::form_encode(&self.credentials.password)
        );
        let answer = self.client.send(
            "POST",
            &format!("/api/{}/auth", self.version),
            &[(
                "Content-Type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            )],
            body.as_bytes(),
        )?;
        let value: Value = serde_json::from_slice(&answer.body).unwrap_or(Value::Null);
        let session = value
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|_| answer.status == 200)
            .ok_or_else(|| refused("the destination refused the credentials"))?
            .to_string();
        self.session = Some(session.clone());
        Ok(session)
    }

    /// One authenticated call, repeated while the destination asks to slow
    /// down (429) or fails (5xx), at most [`ATTEMPTS`] times.
    fn call(
        &mut self,
        method: &str,
        path: &str,
        extra: &[(String, String)],
        body: &[u8],
        attempts: &mut u32,
    ) -> Result<Value> {
        loop {
            *attempts += 1;
            let session = self.login()?;
            let mut headers = vec![
                ("Authorization".to_string(), session),
                ("Accept".to_string(), "application/json".to_string()),
                ("X-VaultAPI-ClientID".to_string(), self.client_id.clone()),
            ];
            if !body.is_empty() {
                headers.push(("Content-Type".to_string(), "application/json".to_string()));
            }
            headers.extend(
                extra
                    .iter()
                    .filter(|(name, _)| name != "X-VaultAPI-ClientID")
                    .cloned(),
            );
            let answer = self.client.send(method, path, &headers, body)?;
            self.burst = Burst::from_headers(&answer.headers);
            let retry = answer.status == 429 || answer.status >= 500;
            if retry && *attempts < ATTEMPTS {
                let wait = self.burst.delay_ms.unwrap_or(1000).min(10_000);
                std::thread::sleep(std::time::Duration::from_millis(wait));
                continue;
            }
            if answer.status == 401 {
                self.session = None;
            }
            if answer.status != 200 {
                return Err(refused(&format!(
                    "the destination answered {} to {method} {path}",
                    answer.status
                )));
            }
            return serde_json::from_slice(&answer.body)
                .map_err(|_| refused("the destination did not answer JSON"));
        }
    }

    fn records_path(&self, object: &str) -> Result<String> {
        if object.is_empty()
            || !object
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return Err(refused("the object name is not an identifier"));
        }
        Ok(format!("/api/{}/vobjects/{object}", self.version))
    }

    /// The records of `object` whose `idParam` is `key`.
    fn by_key(&mut self, object: &str, key: &str, attempts: &mut u32) -> Result<Vec<Value>> {
        let path = format!(
            "{}?idParam={}",
            self.records_path(object)?,
            http::form_encode(key)
        );
        let value = self.call("GET", &path, &[], b"", attempts)?;
        Ok(value
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    /// Answers one batch.
    pub fn answer(&mut self, batch: &Batch, plaintext: &[u8]) -> Result<Response> {
        let mut attempts = 0u32;
        let results = if batch.sink != SINK {
            not_sent(batch)
        } else {
            match batch.operation.as_str() {
                "create" | "upsert" => self.write(batch, &mut attempts)?,
                "exists" | "read_back" => self.find(batch, &mut attempts)?,
                "lookup" => self.lookup(batch, &mut attempts)?,
                _ => not_sent(batch),
            }
        };
        Ok(Response {
            schema: RESPONSE_SCHEMA.to_string(),
            batch_id: batch.batch_id.clone(),
            batch_hash: Hash::of(plaintext).to_b3(),
            attempts: attempts.max(1),
            remote_id_checked: None,
            rate: Some(ResponseRate {
                burst_remaining: self.burst.remaining,
                response_delay_ms: self.burst.delay_ms,
            }),
            results,
        })
    }

    fn write(&mut self, batch: &Batch, attempts: &mut u32) -> Result<Vec<ResponseResult>> {
        let mut records = Vec::with_capacity(batch.records.len());
        for record in &batch.records {
            let Some(key) = &record.idempotency_key else {
                // A structural key belongs to the EDC sinks, not to /vobjects.
                return Ok(not_sent(batch));
            };
            records.push(VaultRecord {
                idempotency_key: key.clone(),
                fields: record.fields.clone(),
            });
        }
        let mut results = Vec::with_capacity(records.len());
        for request in vault_objects::split(&batch.object, &records, false, false) {
            request.check()?;
            let body = serde_json::to_vec(&request.to_json())
                .map_err(|_| refused("a bulk request does not serialise"))?;
            let path = self.records_path(&batch.object)?;
            let headers = request.headers(&self.client_id);
            let answer = self.call("POST", &path, &headers, &body, attempts)?;
            let mapped = vault_objects::map_bulk_response(&request.records, &answer)?;
            let items = answer
                .get("data")
                .and_then(|data| data.get("results"))
                .and_then(Value::as_array)
                .or_else(|| answer.get("results").and_then(Value::as_array))
                .cloned()
                .unwrap_or_default();
            for (index, result) in mapped.into_iter().enumerate() {
                let item = items.get(index).cloned().unwrap_or(Value::Null);
                let error = (result.status == "rejected").then(|| ResponseError {
                    code: "FAILURE".to_string(),
                    message: item
                        .get("errors")
                        .and_then(Value::as_array)
                        .map(|errors| {
                            errors
                                .iter()
                                .filter_map(|error| error.get("message").and_then(Value::as_str))
                                .collect::<Vec<&str>>()
                                .join("; ")
                        })
                        .unwrap_or_default(),
                });
                results.push(ResponseResult {
                    idempotency_key: result.key,
                    status: result.status.to_string(),
                    remote_id: item
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| {
                            item.get("id_param_value")
                                .and_then(Value::as_str)
                                .map(str::to_string)
                        }),
                    error,
                });
            }
        }
        Ok(results)
    }

    fn find(&mut self, batch: &Batch, attempts: &mut u32) -> Result<Vec<ResponseResult>> {
        let query = batch
            .query
            .as_ref()
            .ok_or_else(|| refused("a query batch carries no query"))?;
        let mut results = Vec::with_capacity(query.values.len());
        for key in &query.values {
            let rows = self.by_key(&batch.object, key, attempts)?;
            results.push(ResponseResult {
                idempotency_key: key.clone(),
                status: if rows.is_empty() {
                    "not_found"
                } else {
                    "found"
                }
                .to_string(),
                remote_id: rows
                    .first()
                    .and_then(|row| row.get("id"))
                    .and_then(Value::as_str)
                    .map(str::to_string),
                error: None,
            });
        }
        Ok(results)
    }

    fn lookup(&mut self, batch: &Batch, attempts: &mut u32) -> Result<Vec<ResponseResult>> {
        let query = batch
            .query
            .as_ref()
            .ok_or_else(|| refused("a query batch carries no query"))?;
        let path = self.records_path(&batch.object)?;
        let all = self.call("GET", &path, &[], b"", attempts)?;
        let rows = all
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut results = Vec::new();
        for value in &query.values {
            let matching: Vec<&Value> = rows
                .iter()
                .filter(|row| match row.get(&query.field) {
                    Some(Value::String(text)) => text == value,
                    Some(other) => {
                        serde_json::from_str::<Value>(value).ok().as_ref() == Some(other)
                    }
                    None => false,
                })
                .collect();
            if matching.is_empty() {
                results.push(ResponseResult {
                    idempotency_key: value.clone(),
                    status: "not_found".to_string(),
                    remote_id: None,
                    error: None,
                });
            }
            for row in matching {
                results.push(ResponseResult {
                    idempotency_key: value.clone(),
                    status: "found".to_string(),
                    remote_id: row.get("id").and_then(Value::as_str).map(str::to_string),
                    error: None,
                });
            }
        }
        Ok(results)
    }
}

fn not_sent(batch: &Batch) -> Vec<ResponseResult> {
    batch
        .records
        .iter()
        .map(|record| ResponseResult {
            idempotency_key: record.idempotency_key.clone().unwrap_or_default(),
            status: "not_sent".to_string(),
            remote_id: None,
            error: None,
        })
        .collect()
}

/// What one pass over the queue did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drained {
    /// Batches answered.
    pub answered: u64,
    /// Records sent to the destination.
    pub records: u64,
}

/// Answers every batch of `<queue>/batches/` that has no response yet.
/// `identity` decrypts the batches; `recipient` encrypts the responses.
pub fn drain(
    queue: &Path,
    identity: &AgeIdentity,
    recipient: &Recipient,
    destination: &mut Destination,
) -> Result<Drained> {
    let batches = queue.join("batches");
    let responses = queue.join("responses");
    std::fs::create_dir_all(&responses)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("broker: the responses"))?;
    let mut names: Vec<String> = match std::fs::read_dir(&batches) {
        Ok(entries) => entries
            .flatten()
            .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
            .filter(|name| name.ends_with(".json.age"))
            .collect(),
        Err(_) => return Ok(Drained::default()),
    };
    names.sort();
    let mut drained = Drained::default();
    for name in names {
        let response_path = responses.join(&name);
        if response_path.exists() {
            continue;
        }
        let ciphertext = std::fs::read(batches.join(&name))
            .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("broker: a batch"))?;
        let plaintext = crucible_core::age::decrypt(identity, &ciphertext)?;
        let batch: Batch = serde_json::from_slice(&plaintext)
            .map_err(|_| refused("a batch is not a crucible.dest_batch.v1"))?;
        if batch.schema != BATCH_SCHEMA || format!("{}.json.age", batch.batch_id) != name {
            return Err(refused(
                "a batch file does not hold the batch its name says",
            ));
        }
        let response = destination.answer(&batch, &plaintext)?;
        drained.records += response
            .results
            .iter()
            .filter(|result| result.status != "not_sent")
            .count() as u64;
        let bytes =
            serde_json::to_vec(&response).map_err(|_| refused("a response does not serialise"))?;
        let sealed = crucible_core::age::encrypt(recipient, &bytes)?;
        crucible_ledger::fsutil::atomic_write(&response_path, &sealed)?;
        drained.answered += 1;
    }
    Ok(drained)
}
