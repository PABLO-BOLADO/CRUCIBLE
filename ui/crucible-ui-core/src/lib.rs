//! The interface's logic, without the shell (docs/10 §22).
//!
//! The interface is a **client** of the single engine host of the
//! installation and talks to it with JSON-RPC over the local named pipe
//! `\\.\pipe\crucible`. Closing the interface never stops a run (U9).
//!
//! | Module | What it is |
//! | --- | --- |
//! | [`client`] | the JSON-RPC client over a transport; the pipe is one, a double is another |
//! | [`model`] | the view models of the screens the engine can answer today |
//! | [`state`] | the state catalogue every screen implements (docs/10 §20.1) |
//! | [`criteria`] | the acceptance criteria of docs/10 §33, with what is enforced and what is not |
//!
//! Nothing here opens a socket, and nothing here writes to the data root
//! (U29).

// `UiError::Rpc` carries the host's refusal (reason, address, failed checks)
// whole so the interface can show it; it is built once per refused call and
// never on a hot path, so boxing it would only add noise.
#![allow(clippy::result_large_err)]
#![deny(unsafe_code)]
#![deny(missing_debug_implementations)]

pub mod client;
pub mod criteria;
pub mod model;
pub mod state;

pub use client::{EngineClient, MemoryTransport, PipeTransport, Transport, UiError};
pub use criteria::{Criterion, CriterionStatus, CRITERIA};
pub use model::{ProjectView, RunView, SessionView};
pub use state::ScreenState;
