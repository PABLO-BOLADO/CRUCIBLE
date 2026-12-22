//! The JSON-RPC client of the engine host (docs/20 §7, docs/10 §22).
//!
//! **The transport is a trait.** The production transport is the local named
//! pipe; the tests use a double, so the framing, the id matching and the error
//! mapping are tested without a host.
//!
//! **What the client never does.** It never retries a request on its own: a
//! method that changes state is retried by a person, not by the interface
//! (U3: every action has its audit event). It never logs the result of a
//! method that may carry values (U10).

use serde_json::{json, Value};

use crucible_engine::pipe::ClientPipe;
use crucible_engine::rpc;

/// What can go wrong between the interface and the host.
#[derive(Debug, Clone, PartialEq)]
pub enum UiError {
    /// The host is not listening, or the pipe refused the client.
    NotConnected(String),
    /// The frame could not be written or read.
    Transport(String),
    /// The answer is not a JSON-RPC response to the request.
    Protocol(String),
    /// The host answered with an error.
    Rpc {
        /// JSON-RPC code.
        code: i64,
        /// The message of the host, without any suffix; it never carries a cell value.
        message: String,
        /// Exit code of docs/03 §13.
        exit_code: i64,
        /// `reason_code` of docs/03 §5, when the error has one.
        reason_code: Option<String>,
        /// Stable reason code of the refusal (`reason` in `data`).
        reason: Option<String>,
        /// English sentence that names the check that failed (`detail` in `data`).
        detail: Option<String>,
        /// The blocking assertions that failed (`failed` in `data`), when any.
        failed: Value,
    },
}

impl UiError {
    /// `true` when the caller lacks the capability (docs/03 §13: exit code 7).
    pub fn is_capability_denied(&self) -> bool {
        matches!(self, UiError::Rpc { exit_code: 7, .. })
    }

    /// A text for the screen: no value ever reaches it.
    pub fn message(&self) -> String {
        match self {
            UiError::NotConnected(what) => format!("The engine host is not available: {what}"),
            UiError::Transport(what) => format!("The channel with the host failed: {what}"),
            UiError::Protocol(what) => format!("The host answered something unexpected: {what}"),
            UiError::Rpc { message, .. } => message.clone(),
        }
    }
}

impl std::fmt::Display for UiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for UiError {}

/// One frame in each direction.
pub trait Transport {
    /// Writes one JSON-RPC message.
    fn write_frame(&mut self, message: &Value) -> Result<(), UiError>;
    /// Reads one JSON-RPC message; `None` when the host closed the channel.
    fn read_frame(&mut self) -> Result<Option<Value>, UiError>;
}

/// The local named pipe of the engine host.
#[derive(Debug)]
pub struct PipeTransport {
    pipe: ClientPipe,
}

impl PipeTransport {
    /// Connects to the host and checks that its image is the expected one, so
    /// that a fake server cannot squat the pipe name (docs/20 §7.1, H-174).
    pub fn connect_verified(expected_image: &std::path::Path) -> Result<PipeTransport, UiError> {
        let pipe = ClientPipe::connect_verified(rpc::PIPE_NAME, expected_image)
            .map_err(|err| UiError::NotConnected(err.to_string()))?;
        Ok(PipeTransport { pipe })
    }
}

impl Transport for PipeTransport {
    fn write_frame(&mut self, message: &Value) -> Result<(), UiError> {
        rpc::write_frame(self.pipe.stream(), message)
            .map_err(|err| UiError::Transport(err.to_string()))
    }

    fn read_frame(&mut self) -> Result<Option<Value>, UiError> {
        rpc::read_frame(self.pipe.stream()).map_err(|err| UiError::Transport(err.to_string()))
    }
}

/// A transport that answers from a queue: the double of the tests.
#[derive(Debug, Default)]
pub struct MemoryTransport {
    /// The messages the client wrote.
    pub sent: Vec<Value>,
    /// The answers to return, in order.
    pub answers: Vec<Value>,
    /// `true` to answer that the host closed the channel.
    pub closed: bool,
}

impl Transport for MemoryTransport {
    fn write_frame(&mut self, message: &Value) -> Result<(), UiError> {
        self.sent.push(message.clone());
        Ok(())
    }

    fn read_frame(&mut self) -> Result<Option<Value>, UiError> {
        if self.closed {
            return Ok(None);
        }
        if self.answers.is_empty() {
            return Err(UiError::Transport("no answer".to_string()));
        }
        Ok(Some(self.answers.remove(0)))
    }
}

/// A client of the engine host.
#[derive(Debug)]
pub struct EngineClient<T: Transport> {
    transport: T,
    next_id: u64,
}

impl<T: Transport> EngineClient<T> {
    /// A client over `transport`.
    pub fn new(transport: T) -> EngineClient<T> {
        EngineClient {
            transport,
            next_id: 1,
        }
    }

    /// The transport, for the tests and for closing the channel.
    pub fn transport(&mut self) -> &mut T {
        &mut self.transport
    }

    /// Calls an act of the reauth list (docs/03 §12.3) after a Windows
    /// re-authentication the host verifies (docs/14 §1.3, H-198): opens a
    /// session for this method and these parameters, runs the SSPI exchange
    /// of `initiator` with the host, then sends the act naming the session.
    /// The password never travels: only SSPI tokens do.
    #[cfg(windows)]
    pub fn call_reauthenticated(
        &mut self,
        method: &str,
        params: Value,
        initiator: &mut crucible_engine::reauth::Initiator,
    ) -> Result<Value, UiError> {
        let begun = self.call("auth.begin", json!({ "method": method, "params": params }))?;
        let auth_id = begun
            .get("auth_id")
            .and_then(Value::as_str)
            .ok_or_else(|| UiError::Protocol("auth.begin gave no session".to_string()))?
            .to_string();
        let mut host_error: Option<UiError> = None;
        let exchanged = crucible_engine::reauth::run_exchange(initiator, |token| {
            let answer = self.call(
                "auth.step",
                json!({
                    "auth_id": auth_id,
                    "token": crucible_core::b64::base64url_nopad(token),
                }),
            );
            let answer = match answer {
                Ok(answer) => answer,
                Err(error) => {
                    let refusal = crucible_core::error::CrucibleError::new(
                        crucible_core::error::ErrorCode::PreconditionFailed,
                    )
                    .with_address(error.message());
                    host_error = Some(error);
                    return Err(refusal);
                }
            };
            let token = answer
                .get("token")
                .and_then(Value::as_str)
                .and_then(|text| crucible_core::b64::base64url_nopad_decode(text).ok())
                .unwrap_or_default();
            Ok(crucible_engine::reauth::StepAnswer {
                token,
                done: answer.get("done").and_then(Value::as_bool).unwrap_or(false),
            })
        });
        if let Err(error) = exchanged {
            return Err(host_error.unwrap_or(UiError::Rpc {
                code: 0,
                message: format!(
                    "Re-authentication failed: {}",
                    error
                        .address
                        .as_deref()
                        .unwrap_or("the exchange did not complete")
                ),
                exit_code: 7,
                reason_code: None,
                reason: Some("REAUTH_FAILED".to_string()),
                detail: None,
                failed: Value::Null,
            }));
        }
        let mut act = params;
        if let Some(object) = act.as_object_mut() {
            object.insert("reauth".to_string(), json!(auth_id));
        } else {
            act = json!({ "reauth": auth_id });
        }
        self.call(method, act)
    }

    /// Calls one method and returns its `result`.
    ///
    /// The id is checked: an answer to another request is a protocol error.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, UiError> {
        let id = self.next_id;
        self.next_id += 1;
        let request = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        self.transport.write_frame(&request)?;
        let Some(answer) = self.transport.read_frame()? else {
            return Err(UiError::Transport(
                "the host closed the channel".to_string(),
            ));
        };
        let answered = answer.get("id").cloned();
        if answered.as_ref().and_then(Value::as_u64) != Some(id) {
            return Err(UiError::Protocol(
                "the answer is for another request".to_string(),
            ));
        }
        if let Some(error) = answer.get("error") {
            let data = error.get("data").cloned().unwrap_or(Value::Null);
            return Err(UiError::Rpc {
                code: error.get("code").and_then(Value::as_i64).unwrap_or(0),
                message: error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("error")
                    .to_string(),
                exit_code: data.get("exit_code").and_then(Value::as_i64).unwrap_or(1),
                reason_code: data
                    .get("reason_code")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                reason: data
                    .get("reason")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                detail: data
                    .get("detail")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                failed: data.get("failed").cloned().unwrap_or(Value::Null),
            });
        }
        answer
            .get("result")
            .cloned()
            .ok_or_else(|| UiError::Protocol("the answer carries no result".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(answers: Vec<Value>) -> EngineClient<MemoryTransport> {
        EngineClient::new(MemoryTransport {
            sent: Vec::new(),
            answers,
            closed: false,
        })
    }

    #[test]
    fn a_call_sends_a_json_rpc_request_and_returns_the_result() {
        let mut client = client(vec![json!({
            "jsonrpc": "2.0", "id": 1, "result": {"engine_version": "0.1.0"}
        })]);
        let result = client.call("session.hello", json!({})).unwrap();
        assert_eq!(result["engine_version"], "0.1.0");
        let sent = &client.transport().sent[0];
        assert_eq!(sent["jsonrpc"], "2.0");
        assert_eq!(sent["method"], "session.hello");
        assert_eq!(sent["id"], 1);
        // The ids grow: a second call is request 2.
        client.transport().answers.push(json!({
            "jsonrpc": "2.0", "id": 2, "result": {}
        }));
        client
            .call("project.get", json!({"project_id": "prj_x"}))
            .unwrap();
        assert_eq!(client.transport().sent[1]["id"], 2);
    }

    #[test]
    fn an_error_of_the_host_keeps_its_code_exit_code_and_reason() {
        let mut client = client(vec![json!({
            "jsonrpc": "2.0",
            "id": 1,
            "error": {
                "code": -32000,
                "message": "CAPABILITY_DENIED",
                "data": {
                    "exit_code": 7,
                    "reason_code": "CAPABILITY_DENIED",
                    "reason": "CAPABILITY_DENIED",
                    "detail": "the actor lacks the capability",
                    "failed": [{"id": 2, "name": "bitlocker"}]
                }
            }
        })]);
        let err = client.call("project.create", json!({})).unwrap_err();
        assert!(err.is_capability_denied(), "{err:?}");
        assert_eq!(
            err,
            UiError::Rpc {
                code: -32000,
                message: "CAPABILITY_DENIED".to_string(),
                exit_code: 7,
                reason_code: Some("CAPABILITY_DENIED".to_string()),
                reason: Some("CAPABILITY_DENIED".to_string()),
                detail: Some("the actor lacks the capability".to_string()),
                failed: json!([{"id": 2, "name": "bitlocker"}]),
            }
        );
        assert_eq!(err.message(), "CAPABILITY_DENIED");
    }

    #[test]
    fn an_answer_for_another_request_is_a_protocol_error() {
        let mut client = client(vec![json!({"jsonrpc": "2.0", "id": 9, "result": {}})]);
        let err = client.call("run.list", json!({})).unwrap_err();
        assert!(matches!(err, UiError::Protocol(_)), "{err:?}");
    }

    #[test]
    fn an_answer_without_result_or_error_is_a_protocol_error() {
        let mut client = client(vec![json!({"jsonrpc": "2.0", "id": 1})]);
        assert!(matches!(
            client.call("run.list", json!({})).unwrap_err(),
            UiError::Protocol(_)
        ));
    }

    #[test]
    fn a_closed_channel_is_a_transport_error() {
        let mut client = EngineClient::new(MemoryTransport {
            sent: Vec::new(),
            answers: Vec::new(),
            closed: true,
        });
        assert!(matches!(
            client.call("session.hello", json!({})).unwrap_err(),
            UiError::Transport(_)
        ));
    }

    #[test]
    fn the_message_of_an_error_never_carries_a_value() {
        // The host's message is what the engine built; the client adds nothing.
        let err = UiError::Rpc {
            code: -32000,
            message: "the row is held".to_string(),
            exit_code: 2,
            reason_code: Some("DEST_COLLISION".to_string()),
            reason: Some("DEST_COLLISION".to_string()),
            detail: None,
            failed: Value::Null,
        };
        let text = err.message();
        assert_eq!(text, "the row is held");
        assert!(!text.contains("72.4"));
    }
}
