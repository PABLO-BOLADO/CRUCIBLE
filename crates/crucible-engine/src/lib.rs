//! CRUCIBLE engine host.
//!
//! One long-lived process per installation, the only writer of project-level
//! state, listening on the well-known local named pipe `\\.\pipe\crucible`
//! (docs/01 §6.0, docs/20 §7.1, H-174).
//!
//! | Module | Contract |
//! | --- | --- |
//! | [`host`] | the host: configuration, data root, roles, signing key, method dispatch |
//! | [`pipe`] | the named pipe, the caller's identity and the client's check of the server |
//! | [`rpc`] | JSON-RPC 2.0 framing and error mapping (docs/20 §7) |
//! | [`auth`] | `roles.toml` and capability checks (docs/03 §12) |
//! | [`preflight`] | GATE 0 at project and run scope, and its manifest (docs/04, docs/15 §1.1) |
//! | [`project`] | `project.json`: the project-level state of docs/22 §1.1 |
//! | [`run`] | `run_<n>`, the run directory and `run.lock` (docs/22 §2) |
//! | [`contract`] | `contract.snapshot`: the contract of each identity (docs/05 §1.6) |
//! | [`goto`] | an address from `addr` or `key` inside the run's extract (docs/02 §B.7) |
//! | [`audit`] | `audit.verify`: chains, anchors, signatures |
//! | [`state`] | `state.db`, a cache that never rules (docs/01 §6.2) |
//! | [`keys`] | the installation signing key and the project keys (docs/14 §4.3) |
//! | [`platform`] | the questions GATE 0 asks the operating system |
//! | [`panic`] | the panic hook: location and message hash, never the message |

#![deny(unsafe_code)]
#![deny(missing_debug_implementations)]

pub mod archive;
pub mod audit;
pub mod auditor2;
pub mod auth;
pub mod bview;
pub mod close_check;
pub mod contract;
pub mod decisions;
pub mod evidence;
pub mod final_status;
pub mod gates;
pub mod goto;
pub mod grid;
pub mod host;
pub mod install;
pub mod keys;
pub mod machine;
pub mod open_items;
pub mod ops;
pub mod panic;
pub mod portfolio;
pub mod project;
pub mod run;
pub mod sidestreams;
// The four modules that call the Windows API: the named pipe, the platform
// probes, the re-authentication (SSPI) and the personal signatures (CNG).
// Their `unsafe` blocks are the
// documented FFI of docs/20 §7.1, docs/04 GATE 0 and docs/14 §1.3; every other
// module of the engine is safe Rust.
#[allow(unsafe_code)]
pub mod personal;
#[allow(unsafe_code)]
pub mod pipe;
#[allow(unsafe_code)]
pub mod platform;
pub mod preflight;
#[allow(unsafe_code)]
pub mod reauth;
pub mod rpc;
pub mod serve;
pub mod state;
pub mod study_draft;
pub mod worklist;

pub use auth::{Actor, Roles};
pub use host::{Host, SCHEMA_VERSIONS};
pub use rpc::{Request, Response, RpcError, MAX_CLIENTS, MAX_MESSAGE_BYTES, PIPE_NAME};

/// Version of the engine, recorded in every manifest and event (docs/14 §11).
pub const ENGINE_VERSION: &str = crucible_core::ENGINE_VERSION;
