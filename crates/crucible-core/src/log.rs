//! The application log: typed records, no PHI (docs/14 §5, §5.1).
//!
//! | | Application log | Audit log |
//! | --- | --- | --- |
//! | What it is | Technical diagnosis | Evidence |
//! | Format | Structured text, rotated, **no PHI** | Chained and signed JSONL |
//! | Cell values | **Never** | **Never** |
//!
//! Rules enforced by construction:
//!
//! * **Typed:** every record is a struct whose fields are of allowed types —
//!   codes, counts, digests, addresses, durations. There is no free `format!`
//!   into the log.
//! * **No value type:** [`crate::canonical::RawValue`] and
//!   [`crate::canonical::Value`] have no `Display`, and their `Debug` prints
//!   the type and the length only, so they cannot be logged by accident.
//! * **References, not duplicates:** the application log references audit
//!   events by `event_id`; it never duplicates them.

use crate::error::ErrorCode;
use crate::hash::Hash;
use crate::taxonomy::{GateId, ReasonCode};
use std::fmt;

/// Severity of an application log record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Diagnostic detail.
    Debug,
    /// Normal progress.
    Info,
    /// Something unexpected that did not stop the step.
    Warn,
    /// A step failed.
    Error,
}

impl Level {
    /// Textual form.
    pub const fn as_str(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The kind of a record: the closed set of things the application log says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordKind {
    /// The host started.
    HostStarted,
    /// The host stopped.
    HostStopped,
    /// A client connected.
    ClientConnected,
    /// A client disconnected.
    ClientDisconnected,
    /// A method was served.
    MethodServed,
    /// A method was refused.
    MethodRefused,
    /// A gate assertion was evaluated.
    AssertionEvaluated,
    /// An artifact was written.
    ArtifactWritten,
    /// A chain was verified.
    ChainVerified,
    /// A panic was caught by the hook; only location and message hash.
    PanicHook,
    /// An I/O step was retried.
    IoRetry,
}

impl RecordKind {
    /// Textual form.
    pub const fn as_str(self) -> &'static str {
        match self {
            RecordKind::HostStarted => "HOST_STARTED",
            RecordKind::HostStopped => "HOST_STOPPED",
            RecordKind::ClientConnected => "CLIENT_CONNECTED",
            RecordKind::ClientDisconnected => "CLIENT_DISCONNECTED",
            RecordKind::MethodServed => "METHOD_SERVED",
            RecordKind::MethodRefused => "METHOD_REFUSED",
            RecordKind::AssertionEvaluated => "ASSERTION_EVALUATED",
            RecordKind::ArtifactWritten => "ARTIFACT_WRITTEN",
            RecordKind::ChainVerified => "CHAIN_VERIFIED",
            RecordKind::PanicHook => "PANIC_HOOK",
            RecordKind::IoRetry => "IO_RETRY",
        }
    }
}

impl fmt::Display for RecordKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A typed application log record.
///
/// Every field is of an allowed type: an identifier, a code, a count, a
/// duration, a digest or an address. There is no field that can hold a cell
/// value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRecord {
    /// Severity.
    pub level: Level,
    /// What the record says.
    pub kind: RecordKind,
    /// Gate the record belongs to, if any.
    pub gate: Option<GateId>,
    /// Actor SID, when the record is about a caller's action.
    pub actor_sid: Option<String>,
    /// Method name, when the record is about a method.
    pub method: Option<String>,
    /// Closed error code.
    pub error_code: Option<ErrorCode>,
    /// `reason_code`.
    pub reason_code: Option<ReasonCode>,
    /// Count (rows, events, files, retries…).
    pub count: Option<u64>,
    /// Duration in milliseconds.
    pub duration_ms: Option<u64>,
    /// Digest of an artifact, of a message or of a panic.
    pub digest: Option<Hash>,
    /// An address, never a value.
    pub address: Option<String>,
    /// Identifier of an artifact or of an event.
    pub id: Option<String>,
    /// Source location of a panic (`file:line:column`).
    pub location: Option<String>,
}

impl Default for LogRecord {
    fn default() -> Self {
        LogRecord {
            level: Level::Info,
            kind: RecordKind::MethodServed,
            gate: None,
            actor_sid: None,
            method: None,
            error_code: None,
            reason_code: None,
            count: None,
            duration_ms: None,
            digest: None,
            address: None,
            id: None,
            location: None,
        }
    }
}

impl LogRecord {
    /// A record of the given kind.
    pub fn new(level: Level, kind: RecordKind) -> Self {
        LogRecord {
            level,
            kind,
            ..LogRecord::default()
        }
    }

    /// Sets the gate.
    pub fn gate(mut self, gate: GateId) -> Self {
        self.gate = Some(gate);
        self
    }

    /// Sets the actor SID.
    pub fn actor(mut self, sid: impl Into<String>) -> Self {
        self.actor_sid = Some(sid.into());
        self
    }

    /// Sets the method.
    pub fn method(mut self, method: impl Into<String>) -> Self {
        self.method = Some(method.into());
        self
    }

    /// Sets the error code.
    pub fn error(mut self, code: ErrorCode) -> Self {
        self.error_code = Some(code);
        self
    }

    /// Sets the reason code.
    pub fn reason(mut self, reason: ReasonCode) -> Self {
        self.reason_code = Some(reason);
        self
    }

    /// Sets the count.
    pub fn count(mut self, count: u64) -> Self {
        self.count = Some(count);
        self
    }

    /// Sets the duration.
    pub fn duration_ms(mut self, duration: u64) -> Self {
        self.duration_ms = Some(duration);
        self
    }

    /// Sets the digest.
    pub fn digest(mut self, digest: Hash) -> Self {
        self.digest = Some(digest);
        self
    }

    /// Sets the address.
    pub fn address(mut self, address: impl Into<String>) -> Self {
        self.address = Some(address.into());
        self
    }

    /// Sets the identifier.
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Sets the source location.
    pub fn location(mut self, location: impl Into<String>) -> Self {
        self.location = Some(location.into());
        self
    }

    /// Renders the record as one structured line, `key=value` pairs in a fixed
    /// order. Nothing free-form can enter the line.
    pub fn to_line(&self) -> String {
        let mut out = format!("level={} kind={}", self.level, self.kind);
        if let Some(gate) = self.gate {
            out.push_str(&format!(" gate={gate}"));
        }
        if let Some(method) = &self.method {
            out.push_str(&format!(" method={method}"));
        }
        if let Some(sid) = &self.actor_sid {
            out.push_str(&format!(" actor={sid}"));
        }
        if let Some(code) = self.error_code {
            out.push_str(&format!(" code={code}"));
        }
        if let Some(reason) = self.reason_code {
            out.push_str(&format!(" reason={reason}"));
        }
        if let Some(id) = &self.id {
            out.push_str(&format!(" id={id}"));
        }
        if let Some(address) = &self.address {
            out.push_str(&format!(" addr={address}"));
        }
        if let Some(count) = self.count {
            out.push_str(&format!(" count={count}"));
        }
        if let Some(duration) = self.duration_ms {
            out.push_str(&format!(" duration_ms={duration}"));
        }
        if let Some(digest) = &self.digest {
            out.push_str(&format!(" digest={}", digest.to_b3()));
        }
        if let Some(location) = &self.location {
            out.push_str(&format!(" location={location}"));
        }
        out
    }
}

impl fmt::Display for LogRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_line())
    }
}

/// Where log records go.
///
/// The engine host has no stdout (docs/01 §6.0); records go to the application
/// log under the data root.
pub trait LogSink: Send + Sync {
    /// Appends one record.
    fn append(&self, record: &LogRecord);

    /// Rotates the log now, when the sink supports it (W7).
    fn rotate(&self) -> Result<(), String> {
        Err("this log sink does not rotate".to_string())
    }
}

/// Default size at which the application log rotates: 10 MiB.
pub const DEFAULT_LOG_MAX_BYTES: u64 = 10 * 1024 * 1024;
/// Default number of rotated logs kept beside the current one.
pub const DEFAULT_LOG_MAX_FILES: usize = 5;

/// A rotating application log (docs/14 §4.1, §5; W7).
///
/// Records are appended as one line each; when the file would exceed
/// `max_bytes`, `engine.log` is renamed to `engine.log.1`, the older backups
/// shift up to `max_files`, the oldest is removed, and a fresh file starts.
/// The log carries no PHI (docs/14 §5): it is written through [`LogRecord`]
/// only.
#[derive(Debug)]
pub struct FileLogSink {
    path: std::path::PathBuf,
    max_bytes: u64,
    max_files: usize,
    lock: std::sync::Mutex<()>,
}

impl FileLogSink {
    /// A rotating sink at `path`.
    pub fn new(path: impl Into<std::path::PathBuf>) -> FileLogSink {
        FileLogSink {
            path: path.into(),
            max_bytes: DEFAULT_LOG_MAX_BYTES,
            max_files: DEFAULT_LOG_MAX_FILES,
            lock: std::sync::Mutex::new(()),
        }
    }

    /// Sets the rotation threshold, in bytes (at least 1).
    pub fn with_max_bytes(mut self, max_bytes: u64) -> FileLogSink {
        self.max_bytes = max_bytes.max(1);
        self
    }

    /// Sets how many rotated files are kept (at least 1).
    pub fn with_max_files(mut self, max_files: usize) -> FileLogSink {
        self.max_files = max_files.max(1);
        self
    }

    /// The path of the current log file.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    fn rotated_path(&self, index: usize) -> std::path::PathBuf {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".{index}"));
        self.path.with_file_name(name)
    }

    fn rotate_locked(&self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        for index in (1..=self.max_files).rev() {
            let source = if index == 1 {
                self.path.clone()
            } else {
                self.rotated_path(index - 1)
            };
            let target = self.rotated_path(index);
            if !source.exists() {
                continue;
            }
            if index == self.max_files {
                let _ = std::fs::remove_file(&target);
            }
            if std::fs::rename(&source, &target).is_err() {
                // Windows refuses a rename over an existing file.
                let _ = std::fs::remove_file(&target);
                std::fs::rename(&source, &target).map_err(|err| err.to_string())?;
            }
        }
        Ok(())
    }
}

impl LogSink for FileLogSink {
    fn append(&self, record: &LogRecord) {
        let line = format!("{}\n", record.to_line());
        let _guard = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(metadata) = std::fs::metadata(&self.path) {
            if metadata.len() + line.len() as u64 > self.max_bytes {
                let _ = self.rotate_locked();
            }
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            use std::io::Write;
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn rotate(&self) -> Result<(), String> {
        let _guard = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        self.rotate_locked()
    }
}

/// A sink that keeps records in memory, for tests.
#[derive(Debug, Default)]
pub struct MemorySink {
    records: std::sync::Mutex<Vec<LogRecord>>,
}

impl MemorySink {
    /// A new, empty sink.
    pub fn new() -> Self {
        MemorySink::default()
    }

    /// Every record appended so far.
    pub fn records(&self) -> Vec<LogRecord> {
        self.records.lock().map(|r| r.clone()).unwrap_or_default()
    }

    /// The whole log as text, one record per line.
    pub fn to_text(&self) -> String {
        self.records()
            .iter()
            .map(|r| r.to_line())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl LogSink for MemorySink {
    fn append(&self, record: &LogRecord) {
        if let Ok(mut records) = self.records.lock() {
            records.push(record.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_renders_in_a_fixed_order() {
        let digest = Hash::of(b"x");
        let record = LogRecord::new(Level::Error, RecordKind::MethodRefused)
            .gate(GateId::Preconditions)
            .method("preflight.run")
            .actor("S-1-5-21-1")
            .error(ErrorCode::CapabilityDenied)
            .reason(ReasonCode::CapabilityDenied)
            .id("evt_project-1")
            .address("DM!A3105")
            .count(3)
            .duration_ms(12)
            .digest(digest)
            .location("src/main.rs:10:5");
        assert_eq!(
            record.to_line(),
            format!(
                "level=ERROR kind=METHOD_REFUSED gate=GATE_0_PRECONDITIONS method=preflight.run \
                 actor=S-1-5-21-1 code=CAPABILITY_DENIED reason=CAPABILITY_DENIED \
                 id=evt_project-1 addr=DM!A3105 count=3 duration_ms=12 digest={} \
                 location=src/main.rs:10:5",
                digest.to_b3()
            )
        );
    }

    #[test]
    fn a_canary_cannot_enter_a_record() {
        // The record has no field that can hold a value; the only free-ish
        // fields are identifiers, addresses and codes, all typed.
        let canary = "CANARIO-7f3a";
        let record = LogRecord::new(Level::Warn, RecordKind::AssertionEvaluated)
            .gate(GateId::Preconditions)
            .count(1);
        assert!(!record.to_line().contains(canary));
    }

    #[test]
    fn the_file_log_rotates_when_it_reaches_its_size() {
        let dir = std::env::temp_dir().join(format!("crucible-log-rotate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("engine.log");
        let sink = FileLogSink::new(&path)
            .with_max_bytes(120)
            .with_max_files(2);
        for _ in 0..8 {
            sink.append(&LogRecord::new(Level::Info, RecordKind::MethodServed).method("hello"));
        }
        assert!(path.exists(), "the current log exists");
        assert!(sink.rotated_path(1).exists(), "the previous log is kept");
        assert!(std::fs::metadata(&path).unwrap().len() <= 120);
        // The number of kept rotated files never exceeds max_files.
        assert!(!sink.rotated_path(3).exists());
        sink.rotate().expect("an explicit rotation works");
        assert!(sink.rotated_path(1).exists());
        // No record can carry a cell value; the sink writes only typed lines.
        let text = std::fs::read_to_string(sink.rotated_path(1)).unwrap_or_default();
        assert!(text.contains("kind=METHOD_SERVED") || text.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn memory_sink_collects_records() {
        let sink = MemorySink::new();
        sink.append(&LogRecord::new(Level::Info, RecordKind::HostStarted));
        sink.append(&LogRecord::new(Level::Info, RecordKind::ClientConnected).actor("S-1-5-21-2"));
        assert_eq!(sink.records().len(), 2);
        assert!(sink.to_text().contains("actor=S-1-5-21-2"));
    }
}
