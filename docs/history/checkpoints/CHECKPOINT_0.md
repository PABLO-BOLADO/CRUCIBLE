# CHECKPOINT_0 — Phase 0 (docs/15 §2)

**Signing profile: `dev_unsigned`** (`allow_dev_unsigned = true`; there is no
code-signing certificate in this installation — IMPLEMENTATION_NOTES.md Q-13).

**Status: the three criteria of docs/15 §2.3 are met.** Two of the five checks
of test 58 are verified by construction or by a single-account run and are
listed in §5 as *not* verified by an automated test.

---

## 1. What was built

| Crate | What it holds |
| --- | --- |
| `crucible-core` | RAW and INTERP canonical encoding with the vectors of docs/02, `cmp_form` / `composite_key` / `lp`, JCS (RFC 8785, in house), keyed BLAKE3 with its domains, Merkle with the annex rules, cell addresses and block ids, the taxonomy enums of docs/03 and the event kinds of docs/20 §1.1, the contract and sink traits of docs/05, the source trait, the PHI-free error type, the typed log, the config of docs/14 §2 and a JSON-Schema subset validator. |
| `crucible-ledger` | Events and their shape check, sharded hash chains with torn-tail recovery, external anchors, sealed manifests (`artifact_hash` + Ed25519), atomic writes and orphan-temporary cleanup. |
| `crucible-engine` | The host: one process per installation on `\\.\pipe\crucible`, the single writer of the project state, JSON-RPC with `session.hello`, `preflight.run` and `audit.verify`, caller identification by impersonation at `SecurityIdentification` level, `roles.toml` and capability checks, the minimal GATE 0, `audit verify`, the state cache, DPAPI keys, the platform probes, the PHI-free panic hook and the detached host binary. |
| `crucible-cli` | `preflight --project <p>` and `audit verify --project <p>`, `--json`, `--config`; a client of the pipe that verifies the server and starts the host when none is listening. |
| `xtask` | `cargo xtask ci` (see §3) and `cargo xtask record-hashes`. |

Files: 48 Rust files under `crates/`, 25 JSON schemas under `schemas/`,
`compat.toml`, `deny.toml`, `.cargo/config.toml`, `ci/toolchain.lock`,
`config/crucible.toml`, the hooks in `.githooks/`, the vectors in
`tests/vectors/` (5 files) and the numbered tests.

Commits (local only):

```
6888c8e chore(repo): initialize local git with anti-data hooks and workspace scaffolding
0a8b26d feat(core): canonical RAW/INTERP encoding, JCS, keyed BLAKE3, Merkle, ids, taxonomy, contract and sink traits
13fcf75 feat(ledger): sharded audit chains, manifests, Ed25519 signing and external anchors
184cb7e feat(engine): engine host on the named pipe, minimal GATE 0, audit verify, CLI
d8bc3a4 feat(ci): the docs/20 schemas as JSON Schema, and cargo xtask ci
c35ca8a docs(checkpoint): IMPLEMENTATION_NOTES.md, CHECKPOINT_0.md and the GATE 0 #5 fix
4f3bd57 style(schemas): commit the normalized formatting of the schemas
```

---

## 2. Tests

Command (the whole local CI, which includes the test suite):

```
cargo xtask ci
```

Summary of the run at this checkpoint:

```
[PASS] fmt: cargo fmt --check is clean
[PASS] clippy: cargo clippy -D warnings is clean
[PASS] deny: cargo-deny is not installed; the bans were checked in house: 95 packages checked against deny.toml (bans, sources, licences, wildcards)
[PASS] crate-graph: core -> ledger -> engine -> cli, no forbidden edge (docs/01 section 2)
[PASS] tests: 244 tests passed
[PASS] vectors(rust): tests/vectors/*.jsonl are green in Rust
[SKIP] vectors(verifier-py): verifier-py is Phase 5 (docs/15 section 2); the Rust half is the Phase 0 half of test 36
[PASS] canary: test 59: no canary in logs, events, errors or panics
[SKIP] pdfa: no PDF/A report exists before Phase 5 and veraPDF is not vendored (I10, docs/17)
[PASS] value-display-lint: the value types have no Display and no Serialize, and are absent from the log path
[PASS] hashes: Cargo.lock and rust-toolchain.toml match ci/toolchain.lock
cargo xtask ci: OK
```

`cargo test --workspace` alone: **244 passed, 0 failed, 2 ignored** (the two
ignored tests are the vector *generators*, which rewrite the pinned vectors and
are run only on purpose).

| Test binary | Passed | Ignored |
| --- | --- | --- |
| `crucible-core` lib | 105 | 0 |
| `schemas_docs20` | 5 | 0 |
| `test_32_cell_address` | 8 | 0 |
| `test_36_canonical_vectors` | 7 | 1 (generator) |
| `test_42_phi_in_logs` | 5 | 0 |
| `crucible-engine` lib | 60 | 0 |
| `test_58_capability_over_the_pipe` | 1 | 0 |
| `test_58_named_pipe_and_caller_identity` | 4 | 0 |
| `test_59_phi_canaries` | 6 | 0 |
| `crucible-ledger` lib | 39 | 0 |
| `vectors_merkle_chain` | 4 | 1 (generator) |
| **Total** | **244** | **2** |

Numbered tests of docs/15 §4 that belong to Phase 0:

| # | Test | File | Result |
| --- | --- | --- | --- |
| 1 | Deterministic build (`--locked --offline`, tests, `cargo deny`) | `cargo xtask ci` | pass, with the in-house substitute for `cargo deny` (D-01) |
| 32 | Cell address (bijective, reversible, collision-free, ≤ 32 chars) | `crates/crucible-core/tests/test_32_cell_address.rs` | pass |
| 36 | Canonical vectors RAW and INTERP (Rust half; `verifier-py` is Phase 5) | `crates/crucible-core/tests/test_36_canonical_vectors.rs` | pass |
| 42 | PHI in logs: a build that fails if a value type reaches a log `Display` | `crates/crucible-core/tests/test_42_phi_in_logs.rs` + the `value-display-lint` step | pass |
| 58 | Named pipe and caller identity | `crates/crucible-engine/tests/test_58_named_pipe_and_caller_identity.rs`, `…/test_58_capability_over_the_pipe.rs` | pass, with the limits of §5 |
| 59 | PHI canaries (Phase 0 half: logs, events, errors, panic) | `crates/crucible-engine/tests/test_59_phi_canaries.rs` | pass |

Other tests: the Merkle/chain vectors
(`crates/crucible-ledger/tests/vectors_merkle_chain.rs`) and the schema set
(`crates/crucible-core/tests/schemas_docs20.rs`).

---

## 3. The local CI

`cargo xtask ci` (docs/14 §3.2, docs/15 §2.2) runs, offline and locked:

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. the policy of `deny.toml` — bans, sources, licences, wildcards — read from
   `deny.toml` itself and applied to `cargo metadata` (the `cargo-deny` binary
   is not installed; the step says so instead of skipping silently)
4. the crate-graph invariant of docs/01 §2
5. `cargo test --workspace`
6. the vectors, in Rust (the `verifier-py` half reports SKIPPED with its
   reason)
7. the PHI canary of test 59
8. veraPDF (SKIPPED with its reason: no PDF/A report before Phase 5)
9. the `value-display-lint` of docs/14 §5.1
10. the hashes of `Cargo.lock` and `rust-toolchain.toml` against
    `ci/toolchain.lock`

The `pre-push` hook (G12) runs it.

---

## 4. Criteria of the checkpoint (docs/15 §2.3)

| Criterion | Verdict | Evidence |
| --- | --- | --- |
| **Canonical vectors green in Rust** | **Met** | `test_36_canonical_vectors` (the 24 vectors of docs/02 §A.8, byte for byte) and `vectors_merkle_chain` (the Merkle and chain vectors). The digests and keymaps are pinned in `tests/vectors/*.jsonl`. |
| **Two runs of `preflight` + `audit verify` produce byte-identical manifests (except the events, which carry time)** | **Met** | `preflight::tests::the_manifest_is_byte_identical_across_runs`, `host::tests::two_preflights_write_byte_identical_manifests` and `audit::tests::the_report_is_byte_identical_across_runs`. The manifests carry no timestamp; only the chain events do (`ts_unix_ms`). |
| **A pipe client acts with its own identity** | **Met, with the limits of §5** | `pipe::tests::a_client_reads_its_own_identity_through_the_pipe`, `test_58_named_pipe_and_caller_identity` (the actor of the event written by `preflight.run` is the client's SID, read from the pipe token), `a_client_cannot_type_its_actor` (the request has no actor field) and `test_58_capability_over_the_pipe` (a SID with no roles gets exit code 7). |

---

## 5. What is *not* verified by an automated test

1. **A remote client is rejected** (test 58): the pipe is created with
   `PIPE_REJECT_REMOTE_CLIENTS` and the constant is asserted in the source,
   but the behaviour needs a second machine.
2. **The actor is the client's account and not the host's** (test 58): with a
   single account both SIDs are equal. Verified: the SID comes from the pipe
   client token and never from the message. The cross-account case is a
   **manual check that is still pending**.
3. **BitLocker and WER probes** run against the real machine only when a
   preflight is executed by hand; the tests use the `Probes` trait.
4. **Authenticode**: nothing is verified, because there is no certificate; the
   profile is `dev_unsigned` and every report says so.

---

## 6. Deviations from the specification

| # | Deviation | Why |
| --- | --- | --- |
| 1 | `cargo deny` is replaced by an in-house checker that reads `deny.toml`. | The `cargo-deny` binary is not installed and installing it needs a network fetch; a silently skipped step would break rule 7 (honesty). |
| 2 | Two CI steps report SKIPPED: `vectors(verifier-py)` and `pdfa`. | `verifier-py` is Phase 5 and no PDF/A report exists before Phase 5; veraPDF is not vendored (I10, docs/17). |
| 3 | Two schemas are ours: `crucible.preflight.v1` and `crucible.audit_verification.v1`. | docs/20 defines no artifact for either (Q-01). |
| 4 | `deny.toml` allows `MIT-0` and `BSD-1-Clause`, and ignores the licences of the workspace's own crates. | They arrive through blake3 and ed25519-dalek and are permissive; our own crates are `UNLICENSED` and never published (D-02, D-03). |
| 5 | The generated inputs of `testdata/` stay out of git: `A_control/source`, `A_control/upstream`, `C_massive/source`, every `inspect.db`, `gen/ct`, `V_vault/vault.db`. | They are rebuilt from generator + seed (docs/25 §7); the committable, manifest-listed subset was committed on the owner's decision of 2026-12-07 (Q-15). |
| 6 | `panic = "abort"` only in the release profile. | The dev profile needs unwind for the panic-hook tests (D-09). |
| 7 | `xtask` has three dependencies (`serde_json`, `blake3`, `toml`). | Already workspace dependencies of the product; xtask is never linked into an executable that touches data (D-05). |

Correction made during the checkpoint review (not a deviation): GATE 0 #5
compared the stored key-check value with the value derived from the **test
key** instead of the project's own key. It now receives the value the host
derives from the key it just unwrapped, and two tests cover it
(`a_project_key_that_checks_out_passes_the_gate`,
`a_project_key_without_a_stored_check_value_stops_the_gate`).

---

## 7. Open questions (IMPLEMENTATION_NOTES.md)

Q-01 preflight/audit artifacts · Q-02 `TargetContract` surface · Q-03 `Sink`
types and error type · Q-04 `SourceAdapter` methods · Q-05 JSON Schema dialect ·
Q-06 signed payload format · Q-07 BitLocker probe · Q-08 GATE 0 #5 without a
project key · Q-09 WER probe · Q-11 `roles.toml` syntax · Q-13 Authenticode /
`dev_unsigned` · Q-14 `state.db` location · Q-16 the `--json` envelope.

**Q-15 was decided by the owner on 2026-12-07** (commit the committable subset
of `testdata/`); the licence checkbox of docs/15 §7.2 for A_control stays
open, and Q-17 (`V_vault/vault.db`) was raised by it.

Gaps found in the specification: G-01 (docs/15 has no per-phase reading map
although H-252 promises one), G-02 (the leaf order of the lineage Merkle tree,
H-251), G-03 (step 4 of the CI asks for `verifier-py` before it exists).

---

## 8. What Phase 1 needs from the owner

Phase 0 stops here. Before Phase 1 starts:

1. **Q-15 — decided on 2026-12-07:** the manifest-listed, committable subset
   of `testdata/` is committed (`6c48b75`, `e605e4d`). What remains for the
   owner is the licence checkbox of docs/15 §7.2 for A_control and the new
   Q-17 (`V_vault/vault.db`).
2. **Q-13** — decide whether a code-signing certificate will exist before the
   UI (Phase 8), or whether the product stays `dev_unsigned`.
3. **Q-01, Q-02, Q-03, Q-04** — confirm the surfaces that Phase 1 and Phase 2
   build on (the two Phase 0 artifacts, `TargetContract`, the `Sink` types,
   `SourceAdapter`).
4. **G-01** — confirm that the phase scope was read correctly in the absence of
   the reading map of H-252.
5. The two manual checks of §5 (a second machine for the remote-client
   rejection, and a second account for the actor identity) — say whether you
   want them run before Phase 1 or accepted as pending.
