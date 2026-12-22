# CHECKPOINT 10 - Phase 10 (partial)

> **Phase 10 is partial.** docs/15 section 2 asks for the **kanban and risk
> scheduler**, **B materialization** (with its SQLCipher test, H-211), the
> **rulepack draft** and **advanced intervention**. What is here: the scheduler
> and the materialization, both as tested libraries. What is not: the rulepack
> draft and the advanced intervention.

## 1. What was built

| Milestone | What it is |
| --- | --- |
| 10a | `crucible-pipeline/src/scheduler.rs`: the dispatcher of docs/06 §5 — candidates from the previous column with the previous step green, minus the blocked, the stale and the children whose parents are not assigned (H-104), minus what exceeds the WIP of the target column, sorted by **(risk, block, tranche)**, dispatched up to the number of workers. The two auditors are parallel and `ARBITRATED` is a bottleneck of one. |
| 10b | `crucible-pipeline/src/materialize.rs`: the B materialization of docs/12 — the tables with B's row identity as the primary key and the structural key as a unique constraint, the DDL and the inserts, the `item_values` view, the `--out` rule of H-59 (a name, never a path) and the **logical hash** of H-137, which does not depend on the order of the rows, on the page format or on the encryption. |

**Verified:** `cargo test -p crucible-pipeline --lib` → 329 passed (18 of them
new); clippy clean; `cargo xtask deny` and `crate-graph` green.

## 2. The SQLCipher blocker (D-156)

docs/12 §5.4 asks for a database encrypted with SQLCipher, and H-211 asks for
its test. **SQLCipher cannot be built in this graph**: `rusqlite`'s
`bundled-sqlcipher` needs OpenSSL, and `deny.toml` bans `openssl-sys` in the
engine's graph.

The conservative solution, implemented:

- the materialization is **behind the cargo feature `sqlcipher`**, which pulls
  `rusqlite/bundled-sqlcipher-vendored-openssl`;
- a build **without** the feature **refuses** to write the database, with a
  typed error, rather than writing PHI unencrypted — and the test asserts that
  the refusal leaves no file behind;
- everything that does not need the encryption is implemented and tested: the
  schema, the DDL, the views, the logical hash, the `--out` rule, and the
  `PRAGMA key` + `PRAGMA cipher_status` sequence of the writer behind the
  feature.

**What is not verified:** no database was ever written, so the SQLCipher path
of H-211 (open the file with a client, read it back, check `cipher_status`) has
**not** been run. That is a gap of this session, not a claim.

## 3. What is not implemented, and why

| Item | Why |
| --- | --- |
| The rulepack draft (`rulepack.draft` / `rulepack.edit` / `rulepack.promote`, docs/13) | Not started: the rulepack is read by the transformer and by `verifier-py`, and its draft lifecycle needs the host methods of Phase 7. |
| Advanced intervention (docs/11) | Not started. |
| The engine methods `materialize` and `materialize.print_key` | The library exists; the host does not expose it, for the same reason as the rest of Phase 7 (D-154). |

## 4. What remains, in order

1. The rulepack draft and the advanced intervention.
2. The SQLCipher build, once the policy of `deny.toml` about `openssl-sys` is
   decided by the owner — it is a security decision, not a technical one.
3. Phases 11 and 12.
