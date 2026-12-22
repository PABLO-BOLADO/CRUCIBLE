//! Test 262 — the interface is audited apart from the engine (docs/19 §12.13,
//! H-262).
//!
//! The Tauri 2 interface is a **separate Cargo workspace** because it pulls
//! `tokio`, which the engine's `deny.toml` bans: no crate of the audited graph
//! may open a socket. The decision turns what was "checked by inspection" into
//! an invariant: the engine bans `tokio` and the interface workspace owns its
//! own policy (`ui/deny.toml`) where `tokio` is allowed and nowhere else.
//!
//! This reads the two declarations; it does not build either graph, so it runs
//! everywhere, including where `cargo deny` is not installed.

use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn read(relative: &str) -> String {
    let path = workspace_root().join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} is read", path.display()))
}

/// The banned crate names of a `cargo-deny` file, as the `name = "…"` entries
/// of its `[bans].deny` list. It ignores comments.
fn banned_crates(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_deny = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_deny = false;
            continue;
        }
        if line.starts_with("deny") && line.contains('[') {
            in_deny = true;
            continue;
        }
        if in_deny {
            if line.starts_with(']') {
                in_deny = false;
                continue;
            }
            // `{ name = "crate" }` (the engine) or `"crate",` (the interface).
            let trimmed = line.trim_end_matches(',').trim();
            let name = trimmed
                .strip_prefix("{ name = \"")
                .or_else(|| trimmed.strip_prefix('"'));
            if let Some(name) = name {
                if let Some(name) = name.split('"').next() {
                    if !name.is_empty() {
                        out.push(name.to_string());
                    }
                }
            }
        }
    }
    out
}

#[test]
fn the_engine_graph_bans_tokio() {
    let engine = read("deny.toml");
    let banned = banned_crates(&engine);
    assert!(
        banned.iter().any(|name| name == "tokio"),
        "the engine deny.toml must ban tokio: no crate of the audited graph may open a socket (H-262); found {banned:?}"
    );
    // The bans the interface shares with the engine.
    for crate_name in ["openssl-sys", "reqwest", "hyper", "native-tls"] {
        assert!(
            banned.iter().any(|name| name == crate_name),
            "the engine deny.toml must ban {crate_name}; found {banned:?}"
        );
    }
}

#[test]
fn the_interface_is_a_separate_workspace_with_its_own_policy() {
    let cargo = read("ui/Cargo.toml");
    assert!(
        cargo.lines().any(|line| line.trim() == "[workspace]"),
        "ui/Cargo.toml must be its own workspace (H-262)"
    );
    assert!(
        cargo.contains("members"),
        "the interface workspace must declare its members"
    );
    let deny = read("ui/deny.toml");
    let banned = banned_crates(&deny);
    // The interface runs Tauri (and therefore tokio); the audited graph never
    // does. This is the whole reason the two graphs are separate.
    assert!(
        !banned.iter().any(|name| name == "tokio"),
        "ui/deny.toml must allow tokio: it is the interface's runtime and is banned only in the engine graph (H-262); found {banned:?}"
    );
    // Everything that would open a socket is still banned in the interface.
    for crate_name in ["openssl-sys", "reqwest", "hyper", "native-tls"] {
        assert!(
            banned.iter().any(|name| name == crate_name),
            "ui/deny.toml must ban {crate_name}; found {banned:?}"
        );
    }
}
