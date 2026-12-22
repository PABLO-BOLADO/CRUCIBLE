# CHECKPOINT 7 - Phase 7 (partial)

> **This checkpoint is partial by declaration.** Phase 7 of `docs/15` section 2
> is **not** complete. What is implemented and committed: the **A → B → V
> closure** (`lineage_root_abv`), the **project ledger per identity**, the
> **worker side of the egress-broker protocol**, **GATE 5** as a library, the
> **GATE 5.5 closure against the ledger**, and the **close act** and **cutover
> record** with their criteria. What is **not**: the engine methods that would
> drive them (the host answers ten methods today), the broker executable, the
> installer, the full GATE 0, the EDC evidence, the corrective reload and the
> delta load, backup and restore, the escrow and the validation package.

## 1. What was built

| Milestone | Commit | What it is |
| --- | --- | --- |
| 7a | `9d7165b` | `lineage::close_abv` and the `VCell` records of `gate4::readback`: the A → B → V closure with `lineage_root_abv`, its `v_classes` and the refusal of a value of V that is neither equal nor a classified rule effect; `verifier-py` recomputes the same root from the evidence. D-140. |
| 7b | `027b6f9` | `crucible-load/src/ledger.rs` (the project ledger per identity in append-only segments, docs/22 §3, H-201), `broker.rs` (the worker side of the egress-broker protocol, docs/20 §9) and `gate5.rs` (the load: topological order with the cycle break, preconditions, resumption, holds, one ledger segment per response batch). D-153. |
| 7c | `5df5d70` | `crucible-load/src/gate55.rs` (the two equations of H-190, the two refusals that stop the gate, `readback_event`, `LOADED_UNCHANGED` and the compaction), `crucible-core/src/close.rs` (the act and the criteria of docs/22 §6.2) and `crucible-core/src/cutover.rs` (the go/no-go record of docs/22 §9). D-154. |

## 2. The A → B → V closure (docs/04 §5.13)

The closure joins the pre-load closure (§4.9) with what V holds:

| Leaf | What it binds |
| --- | --- |
| a cell of A | its address, its outcome and the rule that produced it |
| a cell of B | its address, its origin and the cells of A it derives from |
| **a value of V** | the structural key, the column, the **digest of the value read back**, its class (`EQUAL` or `RULE_EFFECT`) and the cell of B it comes from |

- **From A to V.** Every cell of A that reaches B is compared with
  `readback_normalize(wire_encode(transform(A)))` against the value read back
  at the structural key its lineage names; that comparison is the
  reconciliation of §5.12, and the closure binds its outcome cell by cell.
- **From V to A.** A value of V that CRUCIBLE did not write (a pre-existing
  casebook) is listed by the reconciliation as `only_in_v` and never compared.
- **Differences.** Only a classified `RULE_EFFECT` is accepted. Anything else
  **blocks the closure**: `close_abv` returns `MismatchInV` and the value goes
  to the corrective path.
- **Two computations.** The engine and `verifier-py` compute the root
  independently from the same evidence; three tests cover it (the equal root,
  the refusal of a mismatch, and the detection of an altered value of V).

## 3. What the load and the closure now do

### The project ledger (docs/22 §3, H-201)

`seg-<n>.parquet.age`, one segment per destination response batch, hash-chained,
with a manifest; the state of a key is its **last** entry and a row is never
deleted, so a purge or a readback appends. `verify` checks the chain from the
files on disk **without decrypting**; the compaction keeps the replaced segments
as history. Seven tests cover it, including a rewritten segment.

### The worker side of the broker (docs/20 §9)

The batch is written encrypted to `load/batches/` and the response read from
`load/responses/`; nothing in the worker opens a socket. The worker refuses a
duplicate idempotency key inside a batch (H-213) and a response that answers
another batch, and it keeps only the **digest** of the destination message of a
rejected record. Eight tests cover it against a double that answers from the
queue.

### GATE 5 (docs/04 §5)

`gate5::run` loads the objects in the order of `topological_order`, which
breaks a cycle instead of refusing it (docs/04 §5.2) and refuses an object of a
cycle whose mode is `create_only` (H-120). A collision under `create_only` is
**held and never sent**; a resumption sends only what the destination does not
have; a rejected record is a hold with its state and reason (H-250). Every
response batch becomes one ledger segment.

### GATE 5.5 (docs/04 §5.5, docs/22 §3.4)

`gate55::close_against_ledger` checks the identity equation (against the count
of records with the `cr1-` prefix, when the destination can count) and the
per-run equation, refuses a ledger row V does not have and a record of V the
ledger does not know, and then fills `readback_event`, re-classifies the no-ops
as `LOADED_UNCHANGED` and compacts. Eight tests cover it.

### The close act and the cutover (docs/22 §6, §9)

`close::check_criteria` refuses with the **number** of the criterion that is
missing, from the `ACTIVE` run to the A → B → V closure and the required
external sign-offs; `close::CloseAct::check` enforces the sequence and the
`supersedes` rule. `cutover::CutoverRecord::check` refuses a `GO` that cannot
load, that falls in a Vault General Release week or that has an open checklist
item, and keeps the measured API hours a decimal string so that no float enters
a hashed artifact.

## 4. What is not implemented, and why

| Item | Why it is not here |
| --- | --- |
| The engine methods `load.start`, `verify.postload`, `project.close`, `cutover.record` | The libraries are complete and tested, but the host answers ten methods today and has no run state machine (docs/22 §3–§9): GATE 2, 3 and 4 are libraries and tests, not methods. Wiring them needs that state machine. D-154. |
| The egress broker executable | The worker side of the protocol exists; the broker itself needs a transport. `deny.toml` bans every HTTP stack in the engine's graph, and the only sanctioned transport here would be WinHTTP through `windows-sys`. No destination exists to test it against. |
| Installer, firewall rules, KEK in the TPM, data folder ACL | Windows APIs the plan itself marks unverified; no TPM access here, and applying firewall rules or ACLs would change this machine without the owner's approval. |
| Full GATE 0 | The Phase 0 GATE 0 exists; the "full" one adds the checks that need the installer and the broker. |
| EDC evidence complete (queries, attributes, legacy audit archive, loss register signed at sign-off 2, rule-effect classification, package load budget) | Not started. |
| Corrective reload, re-extraction, delta load, `accept-unloaded` | The mechanisms they need (holds, resumption, `DEST_MODIFIED_SINCE_LOAD`) exist in GATE 5; the run-level flows are not started. |
| Backup, restore and machine move; escrow and KEK-loss test | Need the KEK and the TPM. |
| Validation package (§8, H-202) | Not started. |

## 5. What remains, in order

1. The run state machine of docs/22 §3–§9, so that the load, the readback, the
   cutover record and the close act become engine methods.
2. The EDC evidence of docs/23 §6–§9.
3. The broker executable, the installer and the full GATE 0.
4. Backup, restore, escrow and the validation package.
5. Phases 8 to 12 — Phase 8 has started: see `CHECKPOINT_8.md`.
