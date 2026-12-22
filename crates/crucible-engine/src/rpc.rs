//! JSON-RPC 2.0 over the local named pipe (docs/20 §7).
//!
//! | Rule | Value |
//! | --- | --- |
//! | Frame | `u32 BE` with the length ‖ UTF-8 JSON (one JSON-RPC 2.0 message) |
//! | Maximum size | **1 MiB** per message, in both directions. A larger one is rejected and the connection is closed |
//! | Clients | Up to 8 simultaneous connections to the host; one more is rejected |
//! | Logs | **Never** through this channel |
//!
//! Errors carry `data.exit_code` (docs/03 §13) and `data.reason_code`
//! (docs/20 §7.4). The message never carries a cell value.

use crucible_core::error::{CrucibleError, ErrorCode, Result};
use crucible_core::taxonomy::{ExitCode, ReasonCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{Read, Write};

/// Maximum size of one message, in bytes (docs/20 §7.5).
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;
/// Maximum number of simultaneous clients (docs/20 §7.5).
pub const MAX_CLIENTS: usize = 8;
/// The well-known pipe name of the engine host (docs/20 §7.1).
pub const PIPE_NAME: &str = r"\\.\pipe\crucible";

/// JSON-RPC application error code; the CRUCIBLE exit code travels in `data`.
pub const CODE_APPLICATION: i32 = -32000;
/// Parse error.
pub const CODE_PARSE_ERROR: i32 = -32700;
/// Invalid request.
pub const CODE_INVALID_REQUEST: i32 = -32600;
/// Method not found.
pub const CODE_METHOD_NOT_FOUND: i32 = -32601;
/// Invalid params.
pub const CODE_INVALID_PARAMS: i32 = -32602;
/// Internal error.
pub const CODE_INTERNAL: i32 = -32603;

/// A JSON-RPC request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// Must be `"2.0"`.
    pub jsonrpc: String,
    /// Request id; `null` for a notification.
    pub id: Value,
    /// Method name.
    pub method: String,
    /// Parameters.
    #[serde(default)]
    pub params: Value,
}

impl Request {
    /// A request with the given method and parameters.
    pub fn new(id: u64, method: &str, params: Value) -> Self {
        Request {
            jsonrpc: "2.0".to_string(),
            id: Value::from(id),
            method: method.to_string(),
            params,
        }
    }

    /// `true` when the request is well formed.
    pub fn is_valid(&self) -> bool {
        self.jsonrpc == "2.0" && !self.method.is_empty()
    }
}

/// One GATE 0 assertion that failed, in the `data.failed` list of a refusal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcFailedAssertion {
    /// Number of the assertion in docs/04 GATE 0.
    pub id: u8,
    /// Stable name of the assertion.
    pub name: String,
}

/// The `data` of a JSON-RPC error (docs/20 §7.4).
///
/// `reason`, `detail` and `failed` are additive fields of the error boundary:
/// `reason` is the closed error code, `detail` is the English sentence that
/// names the check that failed, and `failed` lists the blocking GATE 0
/// assertions that failed. None of them carries a cell value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcErrorData {
    /// Exit code of docs/03 §13.
    pub exit_code: u8,
    /// `reason_code` of docs/03 §5, when there is one.
    pub reason_code: Option<String>,
    /// Address the failure refers to, never a value.
    pub address: Option<String>,
    /// Stable reason code of the failure (`PRECONDITION_FAILED`, ...), else
    /// the closed error code (`INVARIANT_BROKEN`, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// English sentence that names the check that failed, never a value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Blocking GATE 0 assertions that failed, in assertion order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<RpcFailedAssertion>,
}

/// A JSON-RPC error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    /// JSON-RPC code.
    pub code: i32,
    /// Message: derived from the code, never from the failure.
    pub message: String,
    /// CRUCIBLE data.
    pub data: RpcErrorData,
}

impl RpcError {
    /// An application error from a CRUCIBLE error.
    pub fn from_crucible(err: &CrucibleError) -> RpcError {
        let detail = match err.code {
            ErrorCode::PreconditionFailed | ErrorCode::InvariantBroken => err.address.clone(),
            _ => None,
        };
        RpcError {
            code: CODE_APPLICATION,
            message: err.code.as_str().to_string(),
            data: RpcErrorData {
                exit_code: err.exit_code.code(),
                reason_code: err.reason_code.map(|r| r.as_str().to_string()),
                address: err.address.clone(),
                reason: Some(
                    err.reason_code
                        .map(|reason| reason.as_str().to_string())
                        .unwrap_or_else(|| err.code.as_str().to_string()),
                ),
                detail,
                failed: Vec::new(),
            },
        }
    }

    /// A protocol-level error.
    pub fn protocol(code: i32, message: &str, exit_code: ExitCode) -> RpcError {
        RpcError {
            code,
            message: message.to_string(),
            data: RpcErrorData {
                exit_code: exit_code.code(),
                reason_code: None,
                address: None,
                reason: None,
                detail: None,
                failed: Vec::new(),
            },
        }
    }

    /// Capability denied: exit code 7 (docs/20 §7.4).
    pub fn capability_denied(capability: &str) -> RpcError {
        RpcError {
            code: CODE_APPLICATION,
            message: ErrorCode::CapabilityDenied.as_str().to_string(),
            data: RpcErrorData {
                exit_code: ExitCode::CapabilityDenied.code(),
                reason_code: Some(ReasonCode::CapabilityDenied.as_str().to_string()),
                address: Some(capability.to_string()),
                reason: Some(ErrorCode::CapabilityDenied.as_str().to_string()),
                detail: None,
                failed: Vec::new(),
            },
        }
    }

    /// The exit code as a typed value.
    pub fn exit_code(&self) -> ExitCode {
        ExitCode::ALL
            .iter()
            .copied()
            .find(|candidate| candidate.code() == self.data.exit_code)
            .unwrap_or(ExitCode::Internal)
    }
}

/// A JSON-RPC response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    /// Always `"2.0"`.
    pub jsonrpc: String,
    /// The id of the request.
    pub id: Value,
    /// The result, when the call succeeded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// The error, when the call failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl Response {
    /// A successful response.
    pub fn ok(id: Value, result: Value) -> Response {
        Response {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// A failed response.
    pub fn err(id: Value, error: RpcError) -> Response {
        Response {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(error),
        }
    }

    /// The exit code the CLI must return for this response.
    pub fn exit_code(&self) -> ExitCode {
        match &self.error {
            None => ExitCode::Success,
            Some(error) => error.exit_code(),
        }
    }
}

/// Encodes one message as a frame: `u32 BE` length ‖ UTF-8 JSON.
pub fn encode_frame(message: &Value) -> Result<Vec<u8>> {
    let body = serde_json::to_vec(message)
        .map_err(|_| CrucibleError::new(ErrorCode::Internal).with_address("rpc: serialize"))?;
    if body.len() > MAX_MESSAGE_BYTES {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument)
            .with_address("rpc: message exceeds 1 MiB"));
    }
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&body);
    Ok(frame)
}

/// Decodes one frame into a message.
pub fn decode_frame(frame: &[u8]) -> Result<Value> {
    if frame.len() < 4 {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument).with_address("rpc: short frame"));
    }
    let length = u32::from_be_bytes([frame[0], frame[1], frame[2], frame[3]]) as usize;
    if length > MAX_MESSAGE_BYTES {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument)
            .with_address("rpc: message exceeds 1 MiB"));
    }
    if frame.len() != 4 + length {
        return Err(
            CrucibleError::new(ErrorCode::InvalidArgument).with_address("rpc: frame length")
        );
    }
    serde_json::from_slice(&frame[4..])
        .map_err(|_| CrucibleError::new(ErrorCode::SchemaViolation).with_address("rpc: parse"))
}

/// Writes one frame.
pub fn write_frame(writer: &mut impl Write, message: &Value) -> Result<()> {
    let frame = encode_frame(message)?;
    writer
        .write_all(&frame)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("rpc: write"))
}

/// Reads one frame; `Ok(None)` at a clean end of stream.
pub fn read_frame(reader: &mut impl Read) -> Result<Option<Value>> {
    let mut header = [0u8; 4];
    match reader.read_exact(&mut header) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(_) => return Err(CrucibleError::new(ErrorCode::Io).with_address("rpc: read header")),
    }
    let length = u32::from_be_bytes(header) as usize;
    if length > MAX_MESSAGE_BYTES {
        return Err(CrucibleError::new(ErrorCode::InvalidArgument)
            .with_address("rpc: message exceeds 1 MiB"));
    }
    let mut body = vec![0u8; length];
    reader
        .read_exact(&mut body)
        .map_err(|_| CrucibleError::new(ErrorCode::Io).with_address("rpc: read body"))?;
    let value = serde_json::from_slice(&body)
        .map_err(|_| CrucibleError::new(ErrorCode::SchemaViolation).with_address("rpc: parse"))?;
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_frame_round_trips() {
        let message = json!({ "jsonrpc": "2.0", "id": 1, "method": "session.hello" });
        let frame = encode_frame(&message).unwrap();
        assert_eq!(
            &frame[..4],
            &(message.to_string().len() as u32).to_be_bytes()
        );
        assert_eq!(decode_frame(&frame).unwrap(), message);
    }

    #[test]
    fn a_message_over_one_mebibyte_is_refused() {
        let big = json!({ "blob": "x".repeat(MAX_MESSAGE_BYTES + 1) });
        assert!(encode_frame(&big).is_err());
        let mut frame = Vec::new();
        frame.extend_from_slice(&((MAX_MESSAGE_BYTES + 1) as u32).to_be_bytes());
        assert!(decode_frame(&frame).is_err());
    }

    #[test]
    fn a_truncated_frame_is_refused() {
        let message = json!({ "a": 1 });
        let mut frame = encode_frame(&message).unwrap();
        frame.pop();
        assert!(decode_frame(&frame).is_err());
    }

    #[test]
    fn read_and_write_frames_over_a_stream() {
        let mut buffer: Vec<u8> = Vec::new();
        write_frame(&mut buffer, &json!({ "a": 1 })).unwrap();
        write_frame(&mut buffer, &json!({ "b": 2 })).unwrap();
        let mut cursor = std::io::Cursor::new(buffer);
        assert_eq!(read_frame(&mut cursor).unwrap(), Some(json!({ "a": 1 })));
        assert_eq!(read_frame(&mut cursor).unwrap(), Some(json!({ "b": 2 })));
        assert_eq!(read_frame(&mut cursor).unwrap(), None);
    }

    #[test]
    fn capability_denial_carries_exit_code_seven() {
        let error = RpcError::capability_denied("RUN");
        assert_eq!(error.data.exit_code, 7);
        assert_eq!(error.exit_code(), ExitCode::CapabilityDenied);
        assert_eq!(error.data.reason_code.as_deref(), Some("CAPABILITY_DENIED"));
    }

    #[test]
    fn a_response_exposes_the_exit_code() {
        let ok = Response::ok(json!(1), json!({}));
        assert_eq!(ok.exit_code(), ExitCode::Success);
        let failed = Response::err(json!(1), RpcError::capability_denied("RUN"));
        assert_eq!(failed.exit_code(), ExitCode::CapabilityDenied);
    }

    #[test]
    fn an_error_never_carries_a_value() {
        let err = CrucibleError::external("invalid digit found in \"CANARIO-7f3a\"");
        let rpc = RpcError::from_crucible(&err);
        let text = serde_json::to_string(&rpc).unwrap();
        assert!(!text.contains("CANARIO"));
    }

    #[test]
    fn a_precondition_refusal_carries_reason_and_the_failed_check() {
        let err = CrucibleError::new(ErrorCode::InvariantBroken)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address("gate3.2: Auditor 2 wrote no document");
        let rpc = RpcError::from_crucible(&err);
        assert_eq!(rpc.message, "INVARIANT_BROKEN");
        assert_eq!(rpc.data.reason.as_deref(), Some("PRECONDITION_FAILED"));
        assert_eq!(
            rpc.data.detail.as_deref(),
            Some("gate3.2: Auditor 2 wrote no document")
        );
        assert_eq!(rpc.data.reason_code.as_deref(), Some("PRECONDITION_FAILED"));
        assert_eq!(
            rpc.data.address.as_deref(),
            Some("gate3.2: Auditor 2 wrote no document")
        );
        assert!(rpc.data.failed.is_empty());
    }

    #[test]
    fn a_gate0_refusal_lists_the_failed_assertions() {
        let mut rpc = RpcError::from_crucible(
            &CrucibleError::new(ErrorCode::PreconditionFailed)
                .with_reason(ReasonCode::PreconditionFailed),
        );
        rpc.data.detail = Some("GATE 0: 1 blocking assertion failed: #2 bitlocker".to_string());
        rpc.data.failed = vec![RpcFailedAssertion {
            id: 2,
            name: "bitlocker_volume_encrypted".to_string(),
        }];
        let value = serde_json::to_value(&rpc).unwrap();
        assert_eq!(value["message"], json!("PRECONDITION_FAILED"));
        assert_eq!(value["data"]["reason"], json!("PRECONDITION_FAILED"));
        assert_eq!(
            value["data"]["detail"],
            json!("GATE 0: 1 blocking assertion failed: #2 bitlocker")
        );
        assert_eq!(
            value["data"]["failed"],
            json!([{ "id": 2, "name": "bitlocker_volume_encrypted" }])
        );
        // The old fields stay.
        assert_eq!(value["data"]["exit_code"], json!(8));
        assert_eq!(value["data"]["reason_code"], json!("PRECONDITION_FAILED"));
    }
}
