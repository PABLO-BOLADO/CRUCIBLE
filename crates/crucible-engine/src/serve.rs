//! The service loop of the engine host.
//!
//! The compiled host and the test host example share this loop: caller
//! identity from the connected pipe, one JSON-RPC frame at a time, the
//! dispatcher of [`Host`], and the response frame. It has no stdout and never
//! retries a request; a client that disconnects ends only its own thread.

use crate::host::Host;
use crate::pipe;
use crate::rpc::{self, Request, Response};
use std::io::Write;

/// Serves one client until it disconnects.
#[allow(unsafe_code)]
pub fn serve(host: &Host, stream: &mut std::fs::File, over_limit: bool) {
    use std::os::windows::io::AsRawHandle;
    // SAFETY: `stream` is this thread's connected server end of the pipe, and
    // it stays open for the whole call.
    let actor = match unsafe { pipe::caller_identity(stream.as_raw_handle()) } {
        Ok(actor) => actor,
        Err(_) => return,
    };
    loop {
        let message = match rpc::read_frame(stream) {
            Ok(Some(message)) => message,
            _ => return,
        };
        let request: Request = match serde_json::from_value(message) {
            Ok(request) => request,
            Err(_) => {
                let response = Response::err(
                    serde_json::Value::Null,
                    rpc::RpcError::protocol(
                        rpc::CODE_INVALID_REQUEST,
                        "INVALID_REQUEST",
                        crucible_core::taxonomy::ExitCode::ConfigOrArgument,
                    ),
                );
                if write_response(stream, &response).is_err() {
                    return;
                }
                continue;
            }
        };
        let response = if over_limit {
            Response::err(
                request.id.clone(),
                rpc::RpcError::protocol(
                    rpc::CODE_APPLICATION,
                    "TOO_MANY_CLIENTS",
                    crucible_core::taxonomy::ExitCode::Internal,
                ),
            )
        } else {
            host.dispatch(&actor, &request)
        };
        if write_response(stream, &response).is_err() {
            return;
        }
    }
}

/// Writes one response as a frame and flushes it.
pub fn write_response(stream: &mut std::fs::File, response: &Response) -> std::io::Result<()> {
    let value = serde_json::to_value(response).map_err(std::io::Error::other)?;
    let frame = rpc::encode_frame(&value).map_err(|_| std::io::Error::other("frame"))?;
    stream.write_all(&frame)?;
    stream.flush()
}
