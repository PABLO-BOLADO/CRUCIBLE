//! The PHI-free error boundary (docs/14 §5.1, H-135).
//!
//! Three rules:
//!
//! 1. **No value ever reaches an error message.** A `CrucibleError` carries a
//!    closed code, an optional `reason_code` of docs/03 §5, an exit code of
//!    docs/03 §13, an optional address and, at most, the *hash* of the
//!    message of the dependency that failed.
//! 2. **Dependency errors are converted at the boundary.** The original
//!    message is discarded; only its digest is kept, so that two identical
//!    failures can be correlated without exposing the value that a date parser
//!    or a Parquet reader put in its message.
//! 3. **Errors to the client** carry `reason_code` and address, never the
//!    value (docs/20 §7.4).
//!
//! The type prohibition of docs/14 §5 (a `CellValue` has no `Display` and no
//! `Serialize` in the log path) is enforced in [`crate::canonical`]: the value
//! types implement neither.

use crate::hash::Hash;
use crate::taxonomy::{ExitCode, ReasonCode};
use std::fmt;

/// Closed set of error codes of the boundary.
///
/// The code is what the application log and the JSON-RPC error carry; the
/// message text is derived from the code, never from the failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ErrorCode {
    /// A command-line or method argument is missing or malformed.
    InvalidArgument,
    /// The referenced project, run, chain or artifact does not exist.
    NotFound,
    /// The caller does not hold the capability the method requires.
    CapabilityDenied,
    /// A GATE 0 precondition is not met.
    PreconditionFailed,
    /// The artifact does not validate against its schema.
    SchemaViolation,
    /// An invariant of the system is broken.
    InvariantBroken,
    /// The engine version is not compatible with the run.
    VersionMismatch,
    /// The operating system refused an I/O operation.
    Io,
    /// A cryptographic operation failed (key unwrap, signature).
    Crypto,
    /// A dependency failed; only the hash of its message is kept.
    External,
    /// The engine reached a state it does not handle.
    Internal,
}

impl ErrorCode {
    /// Stable textual form used in logs, events and JSON-RPC errors.
    pub const fn as_str(self) -> &'static str {
        match self {
            ErrorCode::InvalidArgument => "INVALID_ARGUMENT",
            ErrorCode::NotFound => "NOT_FOUND",
            ErrorCode::CapabilityDenied => "CAPABILITY_DENIED",
            ErrorCode::PreconditionFailed => "PRECONDITION_FAILED",
            ErrorCode::SchemaViolation => "SCHEMA_VIOLATION",
            ErrorCode::InvariantBroken => "INVARIANT_BROKEN",
            ErrorCode::VersionMismatch => "VERSION_MISMATCH",
            ErrorCode::Io => "IO",
            ErrorCode::Crypto => "CRYPTO",
            ErrorCode::External => "EXTERNAL",
            ErrorCode::Internal => "INTERNAL",
        }
    }

    /// Every code, for exhaustive tests.
    pub const ALL: [ErrorCode; 11] = [
        ErrorCode::InvalidArgument,
        ErrorCode::NotFound,
        ErrorCode::CapabilityDenied,
        ErrorCode::PreconditionFailed,
        ErrorCode::SchemaViolation,
        ErrorCode::InvariantBroken,
        ErrorCode::VersionMismatch,
        ErrorCode::Io,
        ErrorCode::Crypto,
        ErrorCode::External,
        ErrorCode::Internal,
    ];
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The error type of every CRUCIBLE component.
///
/// It deliberately has no `source()` chain: a chained source would leak the
/// dependency's message through `Display` of the chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrucibleError {
    /// Closed code of the failure.
    pub code: ErrorCode,
    /// `reason_code` of docs/03 §5 when the failure has one.
    pub reason_code: Option<ReasonCode>,
    /// Exit code of docs/03 §13.
    pub exit_code: ExitCode,
    /// Address the failure refers to (`DM!A3105`), never a value.
    pub address: Option<String>,
    /// Digest of the discarded message of a dependency.
    pub detail_hash: Option<Hash>,
}

impl CrucibleError {
    /// Builds an error with the exit code implied by its code.
    pub fn new(code: ErrorCode) -> Self {
        CrucibleError {
            code,
            reason_code: None,
            exit_code: default_exit_code(code),
            address: None,
            detail_hash: None,
        }
    }

    /// Attaches a `reason_code` and the exit code it implies (docs/03 §13).
    pub fn with_reason(mut self, reason: ReasonCode) -> Self {
        self.reason_code = Some(reason);
        self.exit_code = reason.exit_code();
        self
    }

    /// Attaches the address the failure refers to.
    pub fn with_address(mut self, address: impl Into<String>) -> Self {
        self.address = Some(address.into());
        self
    }

    /// Attaches the digest of a discarded external message.
    pub fn with_detail_hash(mut self, hash: Hash) -> Self {
        self.detail_hash = Some(hash);
        self
    }

    /// Converts a dependency error at the boundary (docs/14 §5.1).
    ///
    /// The message of `err` is hashed and discarded: it may contain a cell
    /// value (`invalid digit found in "1987-03-1x"`).
    pub fn external<E: fmt::Display>(err: E) -> Self {
        let text = err.to_string();
        CrucibleError::new(ErrorCode::External).with_detail_hash(Hash::of(text.as_bytes()))
    }

    /// `true` when the error must stop the caller with a non-zero exit code.
    pub fn is_failure(&self) -> bool {
        self.exit_code as u8 != 0
    }
}

impl fmt::Display for CrucibleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "code={}", self.code)?;
        if let Some(reason) = self.reason_code {
            write!(f, " reason={reason}")?;
        }
        write!(f, " exit={}", self.exit_code as u8)?;
        if let Some(address) = &self.address {
            write!(f, " addr={address}")?;
        }
        if let Some(hash) = &self.detail_hash {
            write!(f, " detail={}", hash.to_b3())?;
        }
        Ok(())
    }
}

impl std::error::Error for CrucibleError {}

/// Result type of every fallible CRUCIBLE operation.
pub type Result<T> = std::result::Result<T, CrucibleError>;

/// Exit code implied by an error code when no `reason_code` is attached.
const fn default_exit_code(code: ErrorCode) -> ExitCode {
    match code {
        ErrorCode::InvalidArgument => ExitCode::ConfigOrArgument,
        ErrorCode::NotFound => ExitCode::ConfigOrArgument,
        ErrorCode::CapabilityDenied => ExitCode::CapabilityDenied,
        ErrorCode::PreconditionFailed => ExitCode::Gate0Precondition,
        ErrorCode::SchemaViolation => ExitCode::InvariantBroken,
        ErrorCode::InvariantBroken => ExitCode::InvariantBroken,
        ErrorCode::VersionMismatch => ExitCode::EngineVersionIncompatible,
        ErrorCode::Io => ExitCode::Internal,
        ErrorCode::Crypto => ExitCode::Internal,
        ErrorCode::External => ExitCode::Internal,
        ErrorCode::Internal => ExitCode::Internal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_errors_keep_only_a_digest() {
        let canary = "CANARIO-7f3a";
        let err = CrucibleError::external(format!("invalid digit found in \"{canary}\""));
        let text = err.to_string();
        assert!(!text.contains(canary), "the canary leaked: {text}");
        assert!(err.detail_hash.is_some());
        assert_eq!(err.code, ErrorCode::External);
    }

    #[test]
    fn display_never_carries_a_value() {
        let err = CrucibleError::new(ErrorCode::SchemaViolation)
            .with_reason(ReasonCode::PreconditionFailed)
            .with_address("DM!A3105");
        let text = err.to_string();
        assert_eq!(
            text,
            "code=SCHEMA_VIOLATION reason=PRECONDITION_FAILED exit=8 addr=DM!A3105"
        );
    }
}
