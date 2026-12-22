//! `crucible-broker`: drains the encrypted queue of one identity and sends its
//! batches to the destination (see the crate documentation for what it can
//! and cannot reach).
//!
//! ```text
//! crucible-broker --queue <dir> --key <age identity file> --url http://127.0.0.1:<port>
//!                 [--api-version 26.1] [--watch-ms <ms>]
//! ```
//!
//! The destination's credentials come from `CRUCIBLE_DEST_USER` and
//! `CRUCIBLE_DEST_PASSWORD` and live only in this process's memory.

#![deny(unsafe_code)]

use std::path::PathBuf;
use std::time::Duration;

use clap::Parser;
use crucible_broker::{drain, Credentials, Destination};

#[derive(Parser, Debug)]
#[command(
    name = "crucible-broker",
    about = "CRUCIBLE egress broker (local test double only)"
)]
struct Args {
    /// The queue directory (`batches/` and `responses/` inside it).
    #[arg(long)]
    queue: PathBuf,
    /// The file that holds the age identity of the queue.
    #[arg(long)]
    key: PathBuf,
    /// The destination: `http://127.0.0.1:<port>` only.
    #[arg(long)]
    url: String,
    /// The API version of the destination.
    #[arg(long, default_value = "26.1")]
    api_version: String,
    /// Keep watching the queue, every this many milliseconds; without it the
    /// queue is drained once.
    #[arg(long)]
    watch_ms: Option<u64>,
}

fn main() {
    std::process::exit(run(&Args::parse()));
}

fn run(args: &Args) -> i32 {
    let fail = |what: String| {
        eprintln!("crucible-broker: {what}");
        2
    };
    let text = match std::fs::read_to_string(&args.key) {
        Ok(text) => text,
        Err(_) => return fail("the key file cannot be read".to_string()),
    };
    let identity = match crucible_core::age::Identity::parse(text.trim()) {
        Ok(identity) => identity,
        Err(_) => return fail("the key file does not hold an age identity".to_string()),
    };
    let recipient = identity.recipient();
    let (Ok(user), Ok(password)) = (
        std::env::var("CRUCIBLE_DEST_USER"),
        std::env::var("CRUCIBLE_DEST_PASSWORD"),
    ) else {
        return fail("CRUCIBLE_DEST_USER and CRUCIBLE_DEST_PASSWORD are not set".to_string());
    };
    let mut destination =
        match Destination::new(&args.url, &args.api_version, Credentials { user, password }) {
            Ok(destination) => destination,
            Err(error) => return fail(error.address.unwrap_or_default()),
        };
    loop {
        match drain(&args.queue, &identity, &recipient, &mut destination) {
            Ok(drained) => {
                if drained.answered > 0 || args.watch_ms.is_none() {
                    println!(
                        "{}",
                        serde_json::json!({ "answered": drained.answered, "records": drained.records })
                    );
                }
            }
            Err(error) => return fail(error.address.unwrap_or_default()),
        }
        match args.watch_ms {
            Some(ms) => std::thread::sleep(Duration::from_millis(ms.max(10))),
            None => return 0,
        }
    }
}
