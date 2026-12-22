//! Writes `tests/vectors/age.jsonl`: **interoperability** vectors for the age
//! decryptor of `verifier-py` (docs/14 §4.2, §10).
//!
//! The files are encrypted here, by the reference `age` crate, and
//! `verifier-py` decrypts them with its own pure-Python implementation. The
//! inputs are fixed, so the file is reproducible:
//!
//! ```text
//! cargo run -p crucible-core --example emit_age_vectors > tests/vectors/age.jsonl
//! ```
//!
//! > **What these vectors prove.** That `verifier-py` reads a file written by
//! > the reference implementation: the header, the X25519 stanza, the header
//! > MAC, the STREAM payload and its chunking, plus the refusal of a tampered
//! > header, a tampered payload and a wrong identity. They do **not** prove
//! > that `verifier-py` *writes* age files, and they say nothing about
//! > `verifier-py`'s scrypt path, which the reference crate exercises only
//! > through a passphrase file (see `verifier-py`'s own round trip).

use crucible_core::age::{encrypt, Identity};

/// The identity every vector uses; fixed, so the file is reproducible.
const IDENTITY: &str = "AGE-SECRET-KEY-1GQ9778VQXMMJVE8SK7J6VT8UJ4HDQAJUVSFCWCM02D8GEWQ72PVQ2Y5J33";

fn main() {
    let identity = Identity::parse(IDENTITY).expect("the fixed identity parses");
    let recipient = identity.recipient();
    let mut out: Vec<String> = Vec::new();

    let mut push = |vector: serde_json::Value| {
        out.push(vector.to_string());
    };

    for (name, plaintext) in [
        ("empty", Vec::new()),
        ("short", b"one row group".to_vec()),
        (
            "one-chunk-exactly",
            (0..65_536u32).map(|i| (i % 251) as u8).collect(),
        ),
        (
            "two-chunks",
            (0..65_537u32).map(|i| (i % 251) as u8).collect(),
        ),
    ] {
        let ciphertext = encrypt(&recipient, &plaintext).expect("the stream encrypts");
        push(serde_json::json!({
            "id": format!("x25519-{name}"),
            "kind": "x25519",
            "identity": IDENTITY,
            "file_hex": hex(&ciphertext),
            "plaintext_hex": hex(&plaintext),
        }));
    }

    // A file whose header MAC was altered must be refused.
    let good = encrypt(&recipient, b"payload").expect("the stream encrypts");
    let mut tampered = good.clone();
    let marker = find(&good, b"---").expect("the MAC line");
    tampered[marker + 5] ^= 1;
    push(serde_json::json!({
        "id": "x25519-tampered-header",
        "kind": "x25519",
        "identity": IDENTITY,
        "file_hex": hex(&tampered),
        "refused": true,
    }));

    // A file whose payload was altered must be refused.
    let mut tampered = good.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 1;
    push(serde_json::json!({
        "id": "x25519-tampered-payload",
        "kind": "x25519",
        "identity": IDENTITY,
        "file_hex": hex(&tampered),
        "refused": true,
    }));

    // A file that does not open with another identity must be refused.
    let other = Identity::generate();
    push(serde_json::json!({
        "id": "x25519-wrong-identity",
        "kind": "x25519",
        "identity": other.to_text(),
        "file_hex": hex(&good),
        "refused": true,
    }));

    println!("{}", out.join("\n"));
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
