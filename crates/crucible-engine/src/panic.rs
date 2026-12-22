//! The panic hook (docs/14 §5.1, H-135).
//!
//! > Panics: own `panic hook`: records location and **message hash, never the
//! > message**; `panic = "abort"`.
//!
//! A panic message can contain a value (`unwrap` on a `Result` whose error
//! carries one, an index out of bounds with the slice printed…). The hook
//! therefore records the location and the BLAKE3 of the message, and writes a
//! typed record to the application log. The message itself never reaches the
//! log, the chains, the pipe or a dump (WER is disabled, GATE 0 #11).

use crucible_core::hash::Hash;
use crucible_core::log::{Level, LogRecord, LogSink, RecordKind};
use std::sync::{Arc, OnceLock};

static SINK: OnceLock<Arc<dyn LogSink>> = OnceLock::new();

/// Installs the hook once. Later calls are ignored.
pub fn install(sink: Arc<dyn LogSink>) {
    let _ = SINK.set(sink);
    std::panic::set_hook(Box::new(|info| {
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        // The payload may be `&str` or `String`; in both cases only its hash
        // is kept.
        let payload = info.payload();
        let message: &str = if let Some(text) = payload.downcast_ref::<&str>() {
            text
        } else if let Some(text) = payload.downcast_ref::<String>() {
            text.as_str()
        } else {
            ""
        };
        let digest = Hash::of(message.as_bytes());
        if let Some(sink) = SINK.get() {
            sink.append(
                &LogRecord::new(Level::Error, RecordKind::PanicHook)
                    .location(location)
                    .digest(digest),
            );
        }
    }));
}

/// The record a panic produces, for tests: location and message hash only.
pub fn record_for(location: &str, message: &str) -> LogRecord {
    LogRecord::new(Level::Error, RecordKind::PanicHook)
        .location(location)
        .digest(Hash::of(message.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crucible_core::log::MemorySink;

    #[test]
    fn the_record_carries_the_hash_and_never_the_message() {
        let canary = "CANARIO-7f3a";
        let record = record_for("src/lib.rs:10:5", &format!("index out of bounds: {canary}"));
        let line = record.to_line();
        assert!(!line.contains(canary), "the canary leaked: {line}");
        assert!(line.contains("kind=PANIC_HOOK"));
        assert!(line.contains("location=src/lib.rs:10:5"));
        assert!(line.contains("digest=b3:"));
    }

    #[test]
    fn the_hook_records_a_panic_without_its_message() {
        let sink = Arc::new(MemorySink::new());
        install(sink.clone());
        let canary = String::from("CANARIO-7f3a");
        let result = std::panic::catch_unwind(move || {
            panic!("boom {canary}");
        });
        assert!(result.is_err());
        let text = sink.to_text();
        assert!(text.contains("kind=PANIC_HOOK"), "{text}");
        assert!(!text.contains("CANARIO-7f3a"), "the canary leaked: {text}");
    }
}
