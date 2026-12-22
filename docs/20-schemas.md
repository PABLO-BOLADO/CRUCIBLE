# 20 — Artifact and IPC schemas (NORMATIVE SPECIFICATION)

> **Origin (H-29).** The plan named the plan, the manifests, the audit events, the report and the UI
> messages, but did not define their shape. They are the contract between `pipeline`, `audit`,
> `verifier-py`, the CLI and the UI: without a written format, Auditor 2 and `verifier-py` cannot read the
> plan independently. This document fixes it.
>
> In code, each schema lives as **JSON Schema** in `schemas/<name>.v<N>.json`, and both Rust and
> `verifier-py` validate against the same file. This document gives the normative shape and an example.

---

## 0. Common conventions

| Rule | Detail |
| --- | --- |
| Serialization | Canonical JSON, JCS (`docs/02` Part C). No floats; decimals as strings; integers only up to 2^53−1 (otherwise a string, H-145) |
| Version | Every document carries `"schema": "crucible.<type>.v<N>"`. An unknown version is rejected; the versions each engine can read are listed in `compat.toml` (`docs/14` §11) |
| Digests | `"b3:<base64url>"` |
| Identifiers | See §0.2 (single assigner) |
| Addresses | Readable form (`LBLOC!C9877`: source dataset `LBLOC` of XP-301, row 9877) plus the `extract_hash` in the document |
| Time | **Only in events** (§1), as the integer `ts_unix_ms`. Never in the hash of a data artifact. In the report and on screen, ISO 8601 in UTC (§6) |
| Actor identity | `actor = { "sid": "S-1-5-21-…", "name": "DOMAIN\\user" }`, taken by the engine host from the pipe client's token at **`SecurityIdentification`** level (§7.1, H-174), never sent by the client (`docs/14` §1.3) |
| Encryption | Every artifact with PHI is stored as `<name>.age` (§8). **All hashes are computed over the plaintext**, never over the ciphertext: age is not deterministic (H-79) |

### 0.1 What goes into an artifact's hash

An artifact's hash is the `BLAKE3` of the JCS of the document **without** the `signature` field. A
document that contains time (the events) is not a data artifact: it is evidence, and its integrity comes
from the chain (§1, §1.2), not from its content.

### 0.2 Identifiers: a single assigner (H-96)

> **Origin (H-96).** The previous version generated "ULIDs from the run counter" in several processes at
> once (workers, observers), with no assigner: two processes could issue the same id. And the `run_id` was
> derived from its own run's counter, which was circular.

| Identifier | Form | Who assigns it |
| --- | --- | --- |
| Project | `prj_<name>` (`[a-z0-9-]`, ≤ 32) | Chosen by whoever creates the project; creation fails if it already exists in the data root |
| Run | `run_<n>` with `n` = the **project's** run counter (1, 2, 3…) | The **engine host** when it executes `run.create` (H-174); recorded in the `RUN_CREATED` event. The host owns the project-level counters, so the id exists before the run's coordinator job starts |
| Event | `evt_<chain>-<seq>` (`evt_w03-1842`) | Nobody: it is the event's position in its chain, which only one writer writes |
| Others (`plan_`, `ovr_`, `int_`, `amd_`, `job_`, `bat_`) | `<prefix>_<n>` with `n` = the **run's** counter | **Only the run's coordinator job** (a task inside the engine host, H-174). A worker that needs ids receives them in a range reserved with its card |

- Run-level counters are stored in the `coord` chain (each range assignment is an event); project-level
  counters (the run counter) are stored in the `project` chain (§1, H-174). Both are rebuilt after a
  failure without relying on `state.db`.
- They are not ULIDs and do not depend on the clock (D2). `n` is written in decimal without leading zeros.

---

## 1. Audit event (`crucible.event.v1`)

One JSONL line in `audit/chains/<chain>.jsonl`.

```jsonc
{
  "schema": "crucible.event.v1",
  "event_id": "evt_w03-1842",
  "chain": "w03",                    // w00..wNN, coord, broker (per run); project (per project, H-174); portfolio (per installation, H-232)
  "seq": 1842,                       // position in its chain, from 1, no gaps
  "prev": "b3:…",                    // hash of the previous event; for the first one, see §1.2
  "caused_by": ["evt_coord-912"],    // causality across chains
  "ts_unix_ms": 1765010040123,       // metadata: never enters any data hash
  "project_id": "prj_xp-301",
  "run_id": "run_3",                 // null in the project chain
  "gate": "GATE_3_TRANSFORMATION",
  "kind": "TRANCHE_WRITTEN",         // closed enum, see §1.1
  "actor": null,                     // or {sid,name} for a human action (caller's SID, §7.1)
  "subject": { "tranche": "VS/VS/b0/T1" },
  "data": { "manifest": "b3:…", "rows": 61212 },
  "reason_code": null,
  "signature": "<base64url>"         // Ed25519 of the installation over "crucible event v1" ‖ 0x00 ‖ hash of the event with signature = null
}
```

- `hash(event) = BLAKE3(JCS(event))`; the next event's `prev` = that hash.
- **It never contains cell values** (`docs/14` §5): only digests, counts and addresses.
- **The `project` chain (H-174).** Project-level events (project creation, extracts, run creation and
  closure, close act, reopening, ledger, purge, roles) are written by the engine host, the only writer of
  project-level state, in `projects\<project_id>\audit\chains\project.jsonl` (§8), with `run_id = null`.
  Run-level events stay in the run's chains (`coord`, `broker`, `w00..wNN`).
- **The `portfolio` chain (H-232).** Installation-level portfolio events (queue, study states, template
  promotions, batch sign-off sessions) are written by the engine host in the `portfolio` chain (§1.1, §8),
  with `project_id = null` and `run_id = null`.

### 1.1 `kind` (closed enum)

Each value is listed **once** (H-206).

```
PRECONDITION_CHECKED · EXTRACT_WRITTEN · BLOCK_INDEXED · PROFILE_WRITTEN
PLAN_PROPOSED · PLAN_COMPILED · OVERRIDE_RECORDED · APPROVAL_SIGNED · APPROVAL_INVALIDATED
TRANCHE_ASSIGNED · TRANCHE_WRITTEN · VERDICT_A1 · VERDICT_A2 · ARBITRATION
BLOCK_SEALED · DEFECT_REGISTERED · POLICY_DECIDED · MANUAL_INTERVENTION
REPORT_SIGNED · DEST_REQUEST · DEST_RESPONSE · READBACK_COMPARED
CONTRACT_REBASELINED · PURGE_EXECUTED · STOP · RESUME · SLO_MEASURED
```

Added in the second and third rounds (H-74, H-86; list fixed in `docs/19` §7.2). `VERDICT_A1` and
`VERDICT_A2` are already in the block above and are not repeated; `AMENDMENT_APPROVED` is removed
(H-206, H-210b):

```
EVIDENCE_ACKNOWLEDGED · CHAIN_ANCHORED · VERDICT_A1_COMMIT
REBASELINED · AMENDMENT_PROPOSED · ROWS_REVIEWED
EXTRACT_ABORTED · CHAIN_TAIL_TORN · CELL_VALUE_VIEWED · RULEPACK_PROMOTED
CONFIG_CHANGED · ROLES_CHANGED · MATERIALIZED · MATERIALIZE_KEY_REVEALED
EVIDENCE_EXPORTED · APPROVAL_WITHDRAWN · RUN_CREATED · RUN_ABANDONED · JOB_CANCELLED
PROJECT_CLOSED · SESSION_EXPIRED · WORKER_OOM · DISK_FULL · EXTENSION_APPROVED
```

Added in the fourth round (H-206; list fixed in `docs/19` §11.5):

```
PROJECT_CREATED · RUN_CLOSED · RUN_SUPERSEDED · PROJECT_REOPENED · CLOSE_ACT_SIGNED
KEY_RECOVERED · SIGNING_KEY_ROTATED · DATA_KEY_ROTATED · LOAD_PAUSED · LOAD_RESUMED · PURGE_CONFIRMED
UNLOADED_ACCEPTED · GO_NO_GO_RECORDED · EXTERNAL_SIGNOFF_ATTACHED · REMOVALS_DECIDED
SOURCE_FINGERPRINT_CHECKED · AMENDMENT_APPLIED · LEDGER_RESET · BACKUP_TAKEN · RESTORE_VERIFIED · SIGNER_ENROLLED
```

| New `kind` | What it records | Minimum `data` |
| --- | --- | --- |
| `EVIDENCE_ACKNOWLEDGED` | An evidence item confirmed before a sign-off (`docs/04` §2.16, §4.5.1) | item, hash of what was shown (over the canonical data, not over the formatted text, H-165) |
| `CHAIN_ANCHORED` | Global root noted off the machine at a sign-off (§1.2.4) | root, chain heads, short code |
| `VERDICT_A1_COMMIT` / `VERDICT_A1` / `VERDICT_A2` | Auditor 1's verdict commitment, its reveal, and Auditor 2's verdict (`docs/04` §3.2.1) | `H(verdict ‖ nonce)`; verdict and nonce at reveal |
| `REBASELINED` | Tranche kept with proof (§3.4) | hash of the `crucible.rebaseline.v1` |
| `AMENDMENT_PROPOSED` / `AMENDMENT_APPLIED` | Policy amendment proposed / applied mechanically, with no signature of its own (§3.5, H-210b) | hash of the `crucible.amendment.v1` |
| `ROWS_REVIEWED` | Batch decision on `pending_decision` rows (`crucible review-rows`) | number of rows, digest of the list, action |
| `EXTRACT_ABORTED` | GATE 1 cut; the partial extract is discarded | reason |
| `CHAIN_TAIL_TORN` | Tail of a chain cut on resume (`docs/01` §6.2) | chain, valid `seq`, hash of the `.torn` |
| `CELL_VALUE_VIEWED` | Cell values shown to a human. **Coalesced per session and range** (H-211): one event per client session and contiguous address range viewed, not one per page or per cell | session, address range, layer |
| `RULEPACK_PROMOTED` | Rule promotion (`docs/13`) | rule ids, rulepack hash |
| `CONFIG_CHANGED` / `ROLES_CHANGED` | Change to technical config / to roles | hash before and after |
| `MATERIALIZED` / `MATERIALIZE_KEY_REVEALED` | Materialized database / key shown (`docs/12`) | logical hash; materialization id |
| `EVIDENCE_EXPORTED` | Evidence package exported | package hash; profile (`validation` or default, H-202) |
| `APPROVAL_WITHDRAWN` | Sign-off withdrawn by its signer (`docs/22` §7). For the close act, only **before both signatures exist** (H-176) | withdrawn sign-off event |
| `RUN_CREATED` / `RUN_ABANDONED` / `PROJECT_CLOSED` | Lifecycle (`docs/22` §1–2, §6) | ids; for `RUN_CREATED`, extract hash, `parent_run` and scope (H-177); act hash in `PROJECT_CLOSED` |
| `JOB_CANCELLED` | Job cancelled (`job.cancel`, §7.2) | `job_id` |
| `SESSION_EXPIRED` | Broker re-authentication with the destination (`docs/04` §5.0) | identity, `remote_id` checked |
| `WORKER_OOM` / `DISK_FULL` | Clean failure on memory (`docs/01` §7.2) / disk full (`docs/01` §6.2) | card, batch; free bytes |
| `EXTENSION_APPROVED` | Picklist extension approved (`APPROVE_EXTENSION`, `docs/04` §2.14) | field, values, reference to the destination's change control |
| `PROJECT_CREATED` | Project created (`project.create`, H-174) | project id, hash of `project.json` (with `idempotency_domain` and `target_application`, H-175, H-219) |
| `RUN_CLOSED` / `RUN_SUPERSEDED` | Run reaches `CLOSED` on normal closure / reaches `SUPERSEDED` because a child run's GATE 5.5 covers all of its keys with discrepancies (`docs/03` §11.6, `docs/22` §2.2, H-180) | run id, run manifest hash; for `RUN_SUPERSEDED`, the superseding child run |
| `PROJECT_REOPENED` | Closed project reopened (`project.reopen`, `REOPEN_PROJECT`, with reason and re-authentication; both signers notified, H-176) | hash of the act being reopened, reason |
| `CLOSE_ACT_SIGNED` | One signature on a close act (§3.6) | act hash, `sequence`, signing role |
| `KEY_RECOVERED` / `SIGNING_KEY_ROTATED` | Key recovered from escrow / signing key rotated (`docs/14` §4.3) | key fingerprint (never the key) |
| `DATA_KEY_ROTATED` | Project data key rotated and every encrypted file of the project re-encrypted (`key.rotate`, `KEY_ROTATE`, W6) | old and new key fingerprints (BLAKE3 of the recipient, never the key), number of files and plaintext bytes re-wrapped |
| `LOAD_PAUSED` / `LOAD_RESUMED` | `load.pause` / `load.resume` | identity, last batch sent |
| `PURGE_CONFIRMED` | Supervisor's confirmation of a `purge_dest` requested by Release (two-person rule, `docs/03` §12, H-194) | event of the confirmed request, hash of the key list |
| `UNLOADED_ACCEPTED` | `DEST_REJECTED`/`HELD` rows accepted at close (`rows.accept_unloaded`, H-184); one event per signing role. Since H-250 the rows become `SPONSOR_DECLINED` and the event must reference the sponsor's `EXTERNAL_SIGNOFF_ATTACHED` | number of rows, digest of the list (one reason per row), event id of the sponsor's sign-off (H-250) |
| `GO_NO_GO_RECORDED` | Cutover go/no-go decision (§3.7, H-189) | hash of the `crucible.cutover.v1`, decision |
| `EXTERNAL_SIGNOFF_ATTACHED` | Sign-off by a non-tool role (QA, clinical data owner) attached (`signoff.attach`, H-202). Since H-249 also the sponsor's sign-off of a design change or of a `SPONSOR_DECLINED` decision (roles `sponsor_data_owner`, `study_designer`) | reference, role, hash of the attached document; the design change id when it applies |
| `REMOVALS_DECIDED` | Decision on source rows removed between extracts that are already in V (`removals.decide`, `docs/22` §4.4, H-194) | number of keys, digest of the list, action |
| `SOURCE_FINGERPRINT_CHECKED` | Source fingerprint re-checked against the extract's (`source.fingerprint`, GATE 5.1, H-187) | fingerprint hash, extract's fingerprint hash, match |
| `LEDGER_RESET` | Test ledger reset after a sandbox refresh (`ledger.reset`, H-220) | identity, reason, `remote_id` re-checked |
| `BACKUP_TAKEN` / `RESTORE_VERIFIED` | Backup taken with chain-head snapshot and external anchor / restore verified (`docs/14` §12, H-197) | chain heads, anchor; verification result |
| `SIGNER_ENROLLED` | A Supervisor enrolled a person's public signing key in `signers.toml` (`signer.enroll`, docs/14 §1.3); recorded in the chain of every project of the data root | SID, `DOMAIN\user`, key id (BLAKE3 of the public key), algorithm, the key id it replaces if any |

Added in the fifth round (H-227, H-228, H-232, H-233; list fixed in `docs/19` §12.4):

```
STUDY_ENQUEUED · STUDY_STATE_CHANGED · TEMPLATE_PROMOTED · PACKAGE_WRITTEN
AUDIT_ARCHIVED · LOSS_REGISTER_SIGNED · BATCH_SIGNOFF_SESSION
```

| New `kind` | What it records | Chain | Minimum `data` |
| --- | --- | --- | --- |
| `STUDY_ENQUEUED` | A study (project) enters the portfolio queue (`portfolio.add`, `docs/24` §3) | `portfolio` | project id, source profile, template version, priority, wave, hash of `crucible.portfolio.v1` after the change |
| `STUDY_STATE_CHANGED` | A study moves between `study_state` values (`docs/03` §11.7). Emitted by the engine host, not by a method | `portfolio` **and** the study's `project` chain (so a moved project keeps its history, `docs/24` §3.6) | project id, `from`, `to`, `trigger_event`; for `BLOCKED`, `blocked_on` and the underlying code (`docs/24` §2.3) |
| `TEMPLATE_PROMOTED` | A mapping template version is promoted in the template library (`template.promote`, `PROMOTE_TEMPLATE`, H-227) | `portfolio` | template id, version, hash of the `crucible.mapping_template.v1`, list of projects whose impact matrix must be re-evaluated (`docs/22` §5) |
| `PACKAGE_WRITTEN` | `sink_edc_migrator_package` wrote a loader package (`package.write`, §11.4) | run `coord` | identity, hash of the `crucible.migrator_package.v1`, number of files, Merkle root of the files |
| `AUDIT_ARCHIVED` | The legacy audit archive was written (after GATE 3) or completed with the readback outcome (after GATE 5.5) (§11.2) | run `coord` | hash of the `crucible.audit_archive.v1`, phase (`pre_load` \| `post_load`), counts of audit records, signatures and queries |
| `LOSS_REGISTER_SIGNED` | The loss and exclusion register is signed as part of sign-off 2 (`approve.gate4`, H-228) | run `coord` | hash of the `crucible.loss_register.v1`, number of entries, the `APPROVAL_SIGNED` event it belongs to |
| `BATCH_SIGNOFF_SESSION` | A green-lane batch sign-off session (`approve.batch`, `docs/03` §11.8, H-233), emitted once after the per-study signatures | `portfolio` | sign-off (`gate2` \| `gate4`), session manifest hash, the event id of each per-study `APPROVAL_SIGNED`, studies removed or failed at re-check |

- **The `portfolio` chain (H-232).** Portfolio-level events are written by the engine host in
  `portfolio\audit\chains\portfolio.jsonl` (§8), with `project_id = null` and `run_id = null` (the
  affected project goes in `data`). The first `prev` uses the empty string for both (§1.2.2). Each
  per-study signature of a batch session is still an `APPROVAL_SIGNED` in that run's `coord` chain, with
  `caused_by` pointing to the `BATCH_SIGNOFF_SESSION` event.
- A change of priority, wave, dependency, hold or capacity (`portfolio.set`, `portfolio.run`) is recorded
  as `CONFIG_CHANGED` in the `portfolio` chain, with the field, the old and new value and the hash of
  `crucible.portfolio.v1` after the change; no new `kind` is needed (`docs/24` §3.6).

Added by the design change path (H-249; `docs/23` §3.4):

```
DESIGN_CHANGE_PROPOSED · DESIGN_CHANGE_APPROVED · DESIGN_CHANGE_APPLIED
```

Added by the lineage closures (H-251; `docs/04` §4.9, §5.13):

```
LINEAGE_CLOSED
```

| New `kind` | What it records | Chain | Minimum `data` |
| --- | --- | --- | --- |
| `LINEAGE_CLOSED` | A lineage closure was computed over 100 % of cells by the engine and by `verifier-py`, and both agree (`docs/04` §4.9 pre-load, §5.13 final) | run `coord` | closure (`ab` \| `abv`), root (`lineage_root_ab` \| `lineage_root_abv`), hash of the `crucible.lineage.v1` manifest (§11.8), cells of A, cells of B (and values of V for `abv`), counts per outcome, unexplained cells (must be 0), `verifier-py` root (equal) |

| New `kind` | What it records | Chain | Minimum `data` |
| --- | --- | --- | --- |
| `DESIGN_CHANGE_PROPOSED` | An Operator submits a design change proposal drafted by CRUCIBLE (`design_change.propose`, §11.7) | `project` | change id, hash of the `crucible.design_change.v1`, base `contract_hash`, number of proposed items, source dataset |
| `DESIGN_CHANGE_APPROVED` | A Supervisor approves, edits or rejects **one** proposed item (`design_change.review`, `APPROVE_DESIGN_CHANGE`, re-authentication; never batched), or approves the whole change document (`design_change.approve`, `APPROVE_DESIGN_CHANGE`): the event carries the BLAKE3 of that document and `design_change.apply` requires it (W0) | `project` | change id, item position, decision (`APPROVED` \| `EDITED` \| `REJECTED`) or `document_hash`, hash of the edited proposal, for a rejection the named destination (existing item or `SPONSOR_DECLINED`) |
| `DESIGN_CHANGE_APPLIED` | The new design snapshot was checked against the approved change after the design sink applied it (`design_change.verify`) | `project` | change id, design sink, new casebook version, new `contract_hash`, verification result (`EXACT` \| `MISMATCH`) with the lists of missing, unexpected and altered items |

A `DESIGN_CHANGE_APPLIED` with `EXACT` is followed by `CONTRACT_DRIFT` and `CONTRACT_REBASELINED`
(`docs/04` §2.14). A `MISMATCH` re-baselines nothing: the study stays `BLOCKED` until the design is fixed.

> `CONTRACT_REBASELINED` is still the re-baseline of the **contract**; `REBASELINED` is that of a
> **tranche**.

### 1.2 Chain and Merkle (normative annex, H-73)

> **Origin (H-73).** "Merkle root" and "chain" were used with no written construction: no rule for odd
> nodes, no separation between leaf and node, no `prev` for the first event, and no statement of what the
> "root" of a chain is. Two implementations would give different roots, and a tree without leaf/node
> separation admits second preimages. Vectors in `tests/vectors/merkle.jsonl` and
> `tests/vectors/chain.jsonl`.

#### 1.2.1 Merkle tree

```
leaf(x)        = BLAKE3( 0x00 ‖ x )
node(l, r)     = BLAKE3( 0x01 ‖ l ‖ r )
root([])       = BLAKE3( 0x02 )
root([x])      = leaf(x)
root(x1..xn)   = compute the leaves; at each level pair them left to right;
                 if an ODD node is left at the end, it MOVES UP UNCHANGED to the next level
                 (it is not duplicated). Repeat until a single node remains.
```

- **Leaf/node separation** by the first byte (`0x00` / `0x01`): a leaf can never pass for a node.
- **The odd node moves up without being duplicated.** Duplicating it would make `[a, b, c]` and
  `[a, b, c, c]` give the same root.
- No key: the root is verified without `K`.
- **Inclusion proof:** a list of `(side, hash)` from the leaf to the root; `side ∈ {L, R}`. A level where
  the node moved up without a partner contributes no element.
- **Leaf order:** always by the bytes of an identifier, never by arrival:

| Tree | Leaves | Order |
| --- | --- | --- |
| Extract | digest of each block | block number |
| Block of B | hash of each tranche manifest | bytes of the tranche id |
| `v_lookup` | hash of the plaintext of each file | bytes of the relative path |
| Global chain root | `JCS({"chain", "seq", "head"})` of each chain | bytes of the chain name |
| Sign-off 2 tranche set (H-210a) | hash of each sealed tranche manifest that sign-off 2 approves | bytes of the tranche id |

#### 1.2.2 Chain

```
prev(event 1) = BLAKE3( "crucible chain v1" ‖ lp(project_id) ‖ lp(run_id) ‖ lp(chain) )
prev(event i) = hash(event i−1) = BLAKE3( JCS(event i−1) )
lp(x)         = u32 BE(length of x in bytes) ‖ x
```

- The first `prev` binds the chain to its project, run and name: a chain cannot be transplanted to another
  run. In the `project` chain (§1, H-174) `run_id` is the empty string. In the `portfolio` chain (H-232)
  both `project_id` and `run_id` are the empty string.
- **`seq` starts at 1 and has no gaps.** A gap or a `prev` that does not match is a broken chain.
- **Head of a chain** = `(chain, seq of the last event, hash of the last event)`. "Root of the chain" in
  the other documents means its **head**.

#### 1.2.3 Global root

`global root = root([JCS({"chain": c, "seq": s, "head": h}) for each chain, in byte order of c])`.

It is computed at each sign-off, at each `CHAIN_ANCHORED` and when the run manifest is sealed (§3.3).

#### 1.2.4 External anchor

At each sign-off (and at the close act) the coordinator emits `CHAIN_ANCHORED` with the global root and the
head of each chain. The sign-off screen shows it (64 hex characters and the 12-character short code of
`docs/10` §0) and the signer notes it **off the machine** (`docs/04` §4.5.1).

- **Verification:** each anchor `(chain, seq, head)` must be a **prefix** of the final chain: event `seq`
  of that chain must have exactly that hash. If someone truncated or rebuilt the chain after the anchor,
  `verifier-py` detects it against the external note.
- Without an external anchor, whoever controls the machine can rebuild the whole chain before sealing; with
  it, they can only rebuild what came after the last anchor.

---

## 2. Plan (`crucible.plan.v1`)

The plan is the **contract between GATE 2, GATE 3, the two auditors and `verifier-py`**. Auditor 2
interprets it **directly** from this JSON, not from the compiled IR.

```jsonc
{
  "schema": "crucible.plan.v1",
  "plan_id": "plan_14",
  "plan_version": 3,
  "parents": ["b3:…"],               // previous plan, if this is a re-plan
  "inputs": {
    "extract_hash":       "b3:…",
    "contract_hash":      "b3:…",     // binding: only what the plan uses, production identity (docs/05 §1.0); includes Identity.api_version (H-203)
    "contract_full_hash": "b3:…",     // full contract read in GATE 2: makes the proposal reproducible (H-123)
    "v_sample_hash":      "b3:…",     // or null if V was empty
    "v_lookup_hash":      "b3:…",     // Merkle root of v_lookup/ (§1.2.1), or null if there is no resolve_ref in_v (H-103)
    "rulepack_hash":      "b3:…",
    "config_hash":        "b3:…"      // only the [semantics] section of the config (docs/14 §2, H-107)
  },
  "objects": [
    {
      "target": "LB",                  // EDC sinks: a form definition of the study design (H-225); otherwise an object
      "form": "object_union",          // mapping form: table_to_object | object_split | object_union
      "sources": [
        { "table": "LB",    "union_tag": "LB",    "natural_key": ["LB.SUBJID", "LB.VISIT", "LB.LBTESTCD"] },
        { "table": "LBLOC", "union_tag": "LBLOC", "natural_key": ["LBLOC.RECORDID"] }   // XP-301 layout (docs/10 §0.3.1, H-254)
      ],
      "union_dedupe": null,            // or { "by": [...], "prefer": "<union_tag>" } (docs/04 §2.2)
      "idempotency": { "field": null, "mode": "structural" },   // EDC sinks: key over the study and the structural key (docs/23 §2.1); sink_vault_objects: { "field": "external_id__v", "mode": "hash" | "natural" } (I11)
      "pairs": [
        {
          "pair": "LBLOC→LB",          // (source dataset, form) pair (docs/03 §2.1.1)
          "row_scope": null,           // optional: "decided_supplemental" reads only the rows a LOAD_SUPPLEMENTAL decision sends to <FORM>SUPP (H-266); a normal pair treats those rows as not sent
          "structure": {               // EDC sinks only (H-225): the row's place in the casebook, per pair (docs/21 §0.6)
            "site":        { "source": ["LBLOC.SITEID"],   "ops": [ { "op": "trim" } ] },
            "subject":     { "source": ["LBLOC.SUBJID"],  "ops": [ { "op": "trim" } ] },
            "event_group": { "source": ["LBLOC.EVENTOID"], "ops": [ { "op": "map_enum", "table": "visit_to_event_group" } ] },
            "event":       { "source": ["LBLOC.EVENTOID"], "ops": [ { "op": "map_enum", "table": "visit_to_event" } ] },
            "item_group":  { "ops": [ { "op": "constant", "value": { "kind": "text", "v": "LB" } } ] },
            "sequences": [             // assign_sequence (docs/21 §0.6); non-repeating levels get 1
              { "level": "item_group", "order_by": ["LBLOC.LBDTC"], "design_order": "LBTESTCD" }
            ]
          },
          "columns": [
            {
              "mapping_id": "m_017",
              "source": ["LBLOC.LBDTC"],
              "target": "LBDAT",         // item definition of the design
              "template": { "id": "generic_odm/cdash-core@3", "entry": "LBLOC.LBDTC" },   // null if not from a template (H-227)
              "disposition": "mapped",
              "status": "APPROVED",
              "score_bp": 9120, "margin_bp": 600,
              "ops": [
                { "op": "trim" },
                { "op": "null_map", "sentinels": "rulepack:sentinels/per_column/LBLOC.LBDTC", "to": "null" },
                { "op": "parse_date", "rules": ["date-iso", "date-dmy"] }
              ],
              "lossy": [ { "op": "trim", "loses": "edge whitespace" } ],
              "expected_conformance_bp": 9998,
              "evidence_hash": "b3:…"
            }
          ],
          "dropped": [ { "source": "LBLOC.LBSPID", "reason_code": "INTENTIONAL_DROP", "content_digest": "b3:…",
                         "outcome": "NO_INFORMATION", "triage": "EMPTY", "proof_hash": "b3:…" } ],   // EDC sinks: outcome and triage class with proof (docs/03 §2.3–§2.4, H-249); illustrative class
          "policies": ["ovr_31", "ovr_40"],
          "policy_hash": "b3:…"        // hash of the pair's ordered list of overrides in force (H-102)
        }
      ]
    }
  ],
  "load_order": ["casebook", "event", "DM", "VS", "LB", "AE", "CM"],
  "predicted": { "manual_review_count": 37, "coverage_ppm": 999999 }
}
```

- **`row_scope` (H-266).** Absent (or `null`) means every row of the source table is read, as before. `"decided_supplemental"` is the supplemental pair of a dataset: it reads **only** the rows whose row decision is `LOAD_SUPPLEMENTAL`, maps every source column of the dataset to the item of the same name in `<FORM>SUPP` as RAW-exact text (`identity` in the plan; the transformation copies the RAW text), and adds `SUPPREASON` (the reason code and reference of the decision) and `SUPPSRCKEY` (the row's source key). The form repeats and uses the subject, event and repeat keys of the casebook pair. Its explicit template entries (the H-265 column mappings) still apply to the rows outside the scope. The row action `LOAD_SUPPLEMENTAL` is recorded in `decisions.json` with a mandatory `reason_code` and a reference (`sponsor_signoff` or `reference`); its cells are `consumed` and its final status is `LOADED_CREATED`.
- **Casebook targets (H-225, H-227).** With the EDC sinks, `target` is a form definition, each column's
  `target` is an item definition of the CDE (§11.6), and `structure` gives the deterministic derivation of
  the structural key `(site, subject, event_group, event_group_seq, event, form, form_seq, item_group,
  item_group_seq, item)` per pair, with the ordinary operations and the structural derivation
  `assign_sequence` (`docs/21` §0.6): sequence numbers come from the source order key, then the design's
  order. A row whose structure cannot be completed is T5 `HIERARCHY_INCOMPLETE`. `template` records the template entry
  a mapping came from, so sign-off 1 can show the diff against the approved template. `load_order` lists
  casebooks, events and then forms. The example is the `LB` form of XP-301 (`docs/10` §0.3); the names of
  source columns are illustrative.
- `ops` uses **only** the operations of `docs/04` §2.11, with their parameters declared in
  `schemas/ops.v1.json` and their semantics in `docs/21`. Round-5 parameters (H-224, H-226): `cast.hyphens`
  (`docs/21` §3), `parse_date.partial` (`docs/21` §4.1), the `parse_date` rule `sas_date_1960` (`docs/21` §4)
  and the `parse_timestamp` rule `sas_datetime_1960` (`docs/21` §5). `assign_sequence` appears only under
  `structure.sequences`, never in `ops`.
- **`natural_key` is per source table** (H-124): with `object_union`, each table has its own natural key,
  and `union_tag` separates it in the idempotency key (`docs/04` §5.3), in the path of B and in the tranche
  id (§8).
- **Interventions are not in the plan** (H-70). The previous version had `interventions_hash` in
  `inputs`: each intervention changed the plan hash and made every tranche stale. They now go into each
  tranche's `exec_hash` (§3.1).
- **Two hashes, not one (H-102):**
  - `plan_hash` = hash of the document **without** the fields `pairs[].policies` and `pairs[].policy_hash`
    (mappings, operations, keys, load order). A re-plan changes it.
  - `policy_hash` **per** table→object **pair**. A policy amendment (§3.5) changes it, and it only
    invalidates the tranches of that pair that contain rows of the pattern.
  - Sign-off 1 signs `plan_hash` and the set of `policy_hash` values.
- `coverage_ppm`: coverage in parts per million, an integer (formerly `coverage_bp_x1e6`, an ambiguous
  unit).
- "plan v3" in the UI is `plan_version`; the unambiguous identifier is `plan_hash`.

---

## 3. Manifests

**No manifest carries cell values (H-59).** Manifests are not encrypted, are exported in the evidence
package and are never deleted: they carry only counts, keyed digests and addresses. The profile's extremes
and quantiles are PHI and live in `profile/`, encrypted (`docs/04` §1.5).

### 3.1 Tranche manifest (`crucible.tranche_manifest.v1`)

```jsonc
{
  "schema": "crucible.tranche_manifest.v1",
  "tranche": "VS/VS/b0/T1",                  // <target form or object>/<source dataset or union_tag>/<block>/<profile>
  "extract_hash": "b3:…",
  "plan_hash": "b3:…",
  "policy_hash": "b3:…",                     // of the pair VS→VS
  "exec_hash": "b3:…",                       // the tranche's interventions + digest of the parents' dispositions (H-70, H-104)
  "layout": "crucible.parquet_layout.v1",    // §10
  "file": {
    "path": "B/blocks/VS/VS/b0/T1.parquet.age",
    "plain_bytes": 81234567,
    "plain_b3": "b3:…"                       // integrity of the plaintext FILE (file level, §10.3)
  },
  "rows": { "a_in": 61212, "b_out": 61212, "held": 0, "exploded_extra": 0, "t6_rows": 0 },
  "coverage_counts": { "1": 612120, "4": 61212 },   // a_cell_disposition (docs/03 §2.1): 61212 × 11 = 673332 (illustrative column count)
  "col_digests": { "VSORRES_WEIGHT": "b3:…", "VSORRES_SYSBP": "b3:…" },   // keyed CONTENT digests per target item (normative level, §10.3)
  "control_totals": { "VSORRES_WEIGHT": { "n_null": 12, "n_from_sentinel": 3, "n_empty": 0, "n_error": 0 } },
  "worker_chain_head": { "chain": "w03", "seq": 1842, "head": "b3:…" }
}
```

- **No `min`/`max`** (H-59): they were a patient's date of birth in an artifact "without PHI".
- `n_from_sentinel` counts the nulls in B that came from a sentinel (the shadow says so), for level 7 of
  the ladder (`docs/04` §4.1, H-112).
- `exec_hash = BLAKE3(JCS({"interventions": [hash of each intervention of the tranche, in byte order],
  "parents": digest of the dispositions of the parent rows this tranche references}))`.

### 3.2 Block manifest (`crucible.block_manifest.v1`)

Lists the manifests of its tranches (hash), the Merkle root over them (§1.2.1), the verdicts of the two
auditors (with their commitment) and the arbitration result. It is written **only** when the block is
sealed (`docs/04` §3.2). Path: `B/blocks/<target object>/<source object>/<block>/manifest.json`. Signed.

### 3.3 Run manifest (`crucible.run_manifest.v1`)

`project_id`, `run_id`, `engine_version` (`docs/14` §11), `run_hash` (= hash of the plan's `inputs` +
`plan_hash` + set of `policy_hash` + `engine_version`), list of sealed blocks with the `exec_hash` of each
tranche, global root of the chains (§1.2.3), registered external anchors, sign-offs and egress
attestation. Signed.

### 3.4 Re-baseline manifest (`crucible.rebaseline.v1`, H-76)

Links the manifest of a tranche made with the old plan to the new plan, **with proof** that the output does
not change (`docs/04` §3.2.6).

```jsonc
{
  "schema": "crucible.rebaseline.v1",
  "tranche": "VS/VS/b0/T1",
  "old_manifest": "b3:…",            // original tranche manifest
  "old_plan_hash": "b3:…", "new_plan_hash": "b3:…",
  "old_policy_hash": "b3:…", "new_policy_hash": "b3:…",
  "exec_hash": "b3:…",               // must be equal on both sides
  "proof": {
    "method": "recount",             // transformed again with the new plan, in count mode
    "col_digests_equal": true,
    "coverage_counts_equal": true,
    "rows_equal": true
  }
}
```

- It is signed. The `REBASELINED` event records it.
- Re-baselines are **evidence shown at sign-off 2**, not part of the load path (H-210a): GATE 5.1 checks
  only that each tranche manifest belongs to the set signed at sign-off 2 (§3.5). A tranche whose
  `plan_hash` is not the approved one enters that set **only** if this chain of re-baselines up to the
  approved plan exists.
- If any equality in `proof` is false, there is no re-baseline: the tranche is regenerated.

### 3.5 Policy amendment (`crucible.amendment.v1`, H-102)

Groups N policies decided after sign-off 1 into **one** mechanical application (`amend apply`). The
amendment has **no signature of its own** (H-210b): each policy in it was already decided by a Supervisor
with re-authentication (`decisions.decide`), and sign-off 2 shows the amendment item by item.

```jsonc
{
  "schema": "crucible.amendment.v1",
  "amendment_id": "amd_52",
  "base_plan_hash": "b3:…",          // unchanged: an amendment does not touch mappings or operations
  "pairs": [
    {
      "pair": "VS→VS",
      "policy_hash_before": "b3:…",
      "policy_hash_after":  "b3:…",
      "overrides_added": ["b3:…"],   // hashes of crucible.override.v1
      "overrides_revoked": [],
      "patterns": ["P-024", "P-025"],     // XP-301: VS weight in pounds; VS weight out of range (docs/10 §0.3)
      "requeued_tranches": ["VS/VS/b0/T3"],
      "carried_tranches_digest": "b3:…"   // list of the pair's tranches without rows of the pattern (bitmap, docs/04 §2.10)
    }
  ],
  "predicted_delta": { "manual_review_count": -12 }
}
```

- **Only the tranches that contain rows of the pattern are re-queued.** The pair's other tranches keep
  their output because the policy does not apply to them; the per-row `(category, pattern_id)` bitmap
  proves it (`docs/04` §2.10, H-113), and its digest goes in `carried_tranches_digest`.
- `AMENDMENT_PROPOSED` when it is created; **`AMENDMENT_APPLIED`** when `amend apply` applies it
  (H-210b). `AMENDMENT_APPROVED` and the separate "Sign-off 1 — amendment" signature are removed. A change
  to mappings or operations is not an amendment: it needs a full sign-off 1 of the diff.
- **What sign-off 2 signs (H-210a, H-210b).** The sign-off 2 record (`APPROVAL_SIGNED` of `approve.gate4`)
  signs the **Merkle root of the exact set of sealed tranche manifests** it approves (§1.2.1). Amendment
  and re-baseline artifacts are shown at sign-off 2 as evidence; they are not separately signed and are
  not in the load path. No per-run age recipient exists (H-210d): Auditor 1's verdict stays hidden from
  Auditor 2 by its hash commitment (`VERDICT_A1_COMMIT`), held unrevealed in the `coord` chain.

### 3.6 Close act (`crucible.close_act.v1`, H-109, H-176)

```jsonc
{
  "schema": "crucible.close_act.v1",
  "project_id": "prj_xp-301",
  "sequence": 1,                     // 1 for the first act; 2, 3… after a reopening (H-176)
  "supersedes": null,                // hash of the previous act when sequence > 1 (H-176)
  "runs": [ { "run_id": "run_3", "state": "CLOSED", "run_manifest": "b3:…" },       // XP-301 corrective child
            { "run_id": "run_2", "state": "SUPERSEDED", "run_manifest": "b3:…" },   // production run (H-180)
            { "run_id": "run_1", "state": "ABANDONED", "run_manifest": "b3:…" } ],  // pre-freeze rehearsal (docs/10 §0.3.5)
  "final_row_status": {              // docs/03 §6.3, per table→object pair (H-193)
    "VS→VS":   { "LOADED_CREATED": 61212, "LOADED_UPDATED": 0, "LOADED_UNCHANGED": 0,
                 "HELD": 0, "DEST_REJECTED": 0, "NOT_SENT": 0 },     // XP-301 by reference run after run_3 (docs/10 §0.3.5): the 6 rows rejected in run_2 were loaded by the child run (H-184)
    "<dataset>": { "NOT_MAPPED": 0, "ARCHIVED_ONLY": 0 }  // a source dataset that feeds no form/object: keyed by the dataset alone; ARCHIVED_ONLY only for SPONSOR_DECLINED data (H-249)
  },
  "ledger": { "prod": "b3:…" },      // hash of the plaintext of project/ledger/<identity>/manifest.json (§8.1, H-201)
  "loss_register": "b3:…",           // EDC sinks: hash of the crucible.loss_register.v1 signed at sign-off 2 (§11.1, H-228); null otherwise
  "audit_archive": "b3:…",           // EDC sinks: hash of the crucible.audit_archive.v1 manifest (§11.2, H-228); null otherwise
  "design_changes": ["b3:…"],        // EDC sinks: hashes of every crucible.design_change.v1 of the project (§11.7, H-249); XP-301: one (ETHOTH)
  "lineage_root_ab": "b3:…",         // B ↔ A closure root signed at sign-off 2 of the reference run (§11.8, docs/04 §4.9, H-251)
  "lineage_root_abv": "b3:…",        // A → B → V end-to-end closure root (§11.8, docs/04 §5.13, H-251); required
  "row_outcomes": { "LOADED": 0, "NO_INFORMATION": 0, "SPONSOR_DECLINED": 0, "QUARANTINED": 0 },  // docs/03 §2.5 (H-250); QUARANTINED must be 0
  "purge_hold_days": 30,             // purge hold after PROJECT_CLOSED (formerly the correction window, H-176; docs/22 §6)
  "retained": ["…"],                 // generated from the retention table in docs/14 §4.1 (H-205)
  "purge_after": ["…"],              // generated from the retention table in docs/14 §4.1 (H-205)
  "external_signoffs": [             // sign-offs by non-tool roles (H-202)
    { "reference": "QA-VER-0042", "role": "QA", "document_hash": "b3:…" }
  ],
  "chain_root": "b3:…"               // global root at the time of the act (§1.2.3)
}
```

- It is signed by **Release and Supervisor** (`APPROVE_CLOSE`, both signatures). Each signature emits
  `CLOSE_ACT_SIGNED`; with the second one, `PROJECT_CLOSED`.
- **The signed act is immutable (H-176).** A signer may withdraw a signature (`APPROVAL_WITHDRAWN`) only
  **before both signatures exist**. After that, a problem is handled by `PROJECT_REOPENED` (capability
  `REOPEN_PROJECT`, with reason and re-authentication; both signers are notified), a corrective child run,
  and a **new** act with `sequence: 2` and `supersedes: <hash of act 1>`, signed again by both. The
  original act stays valid as a historical record. Reopening after the purge hold is allowed only if the
  extract was retained; otherwise the new act declares what can no longer be verified (`docs/22` §6.6).
- **`final_row_status` per pair (H-181, H-193).** For each (pair, key), the status is taken from its
  **reference run** (the last writer in the ledger); the newest `CLOSED` run is used only for keys that
  are not in the ledger. Rows of a table that feeds no object are `NOT_MAPPED` (with a `NO_INFORMATION`
  register entry), or `ARCHIVED_ONLY` when the sponsor declined the design change for them (`docs/03` §6.3,
  H-228, H-249).
- **`loss_register` and `audit_archive` (H-228).** With the EDC sinks the act binds the signed loss and
  exclusion register and the legacy audit archive. An act without them does not compile for an EDC
  project.
- **`lineage_root_ab` and `lineage_root_abv` (H-251).** The act does not compile without a
  `LINEAGE_CLOSED` event of closure `abv` whose engine and `verifier-py` roots are equal and whose
  unexplained cells are 0 (`docs/22` §6.2 criterion 12).
- **`row_outcomes` (H-250).** Every source row is counted once: `LOADED`, `NO_INFORMATION` (proven) or
  `SPONSOR_DECLINED` (with the sponsor's sign-off). `QUARANTINED` must be 0; a `HELD` or `DEST_REJECTED`
  row at close is counted as `SPONSOR_DECLINED` only through `UNLOADED_ACCEPTED`.
- **`retained` and `purge_after`** list the paths that this act keeps and purges. Their values come from
  the single retention table in `docs/14` §4.1, which is not restated here (H-205); `extract` is in
  `retained` only with `--retain-extract`. `retained` is what makes the project verifiable for 25 years
  (`docs/14` §8).
- **`external_signoffs[]`** (H-202): QA and the clinical data owner are not tool roles. Their sign-offs are
  attached with `signoff.attach` (`ATTACH_SIGNOFF`, event `EXTERNAL_SIGNOFF_ATTACHED`) to the sign-off 2
  evidence and to the close act: reference, role and hash of the attached document.

### 3.7 Cutover record (`crucible.cutover.v1`, H-189)

The go/no-go record of a production cutover (`docs/22` §9). It is written by `cutover.record`
(capability `APPROVE_CUTOVER`, Release, **after** sign-off 2 of the run), and the `GO_NO_GO_RECORDED`
event registers its hash.

```jsonc
{
  "schema": "crucible.cutover.v1",
  "project_id": "prj_xp-301",
  "run_id": "run_2",                       // XP-301 production run (docs/10 §0.3.5)
  "approval_gate4": "evt_coord-2210",       // sign-off 2 event this cutover follows
  "source_freeze_ref": { "declared_by": "…", "reference": "CHG-2026-118" },   // legacy freeze (H-187); for a live EDC study, the site data-entry freeze window (H-231)
  "portfolio_wave": "W2",                   // wave of the portfolio this cutover belongs to, or null (docs/24 §8, H-231)
  "final_extract_hash": "b3:…",
  "source_fingerprint_event": "evt_project-77",   // SOURCE_FINGERPRINT_CHECKED (H-187)
  "load_window": {
    "planned_hours": 14,
    "measured_records_per_hour": 1380000,   // from the full rehearsal (k = 1, H-185)
    "measured_api_hours": "11.5"            // measured API time shown at go/no-go (H-208); decimal as a string (§0)
  },
  "calendar_check": {                       // avoid Vault General Release week and the weekend after (H-189, H-203)
    "general_release_conflict": false
  },
  "destination_access_control": "configuration_mode",   // sink_vault_objects only (H-240): configuration_mode | study_migration_mode; null for the EDC sinks
  "rollback_criteria": "…",                 // free text; deletes in V are irreversible (docs/09)
  "checklist": [ { "item": "…", "status": "ok" } ],
  "communications_log": ["b3:…"],           // hashes of attached communications
  "decision": "GO"                          // GO | NO_GO
}
```

- `ts_unix_ms` and the actor are in the `GO_NO_GO_RECORDED` event, not in the document (D2, as for
  overrides, §4).
- A `NO_GO` is a record too; a later `GO` is a new record. How the record gates the production load is
  defined in `docs/04` GATE 5 and `docs/22` §9.
- Where it lives: `runs\<run_id>\cutover\<n>.json` (§8). It carries no cell values.

---

## 4. Override and policy (`crucible.override.v1`)

```jsonc
{
  "schema": "crucible.override.v1",
  "override_id": "ovr_31",
  "plan_id": "plan_14",
  "pair": "LBLOC→LB",
  "mapping_id": "m_017",          // or null if it is a pattern policy
  "pattern_id": "P-017",          // or null if it is a mapping override; XP-301: ambiguous dd/mm vs mm/dd dates
  "original_proposal": { /* literal copy */ },
  "action": "CHANGE_OPS",         // docs/03 §9
  "revokes": null,                // hash of an earlier override: undoing is another override (append-only)
  "reason_code": "AMBIGUOUS_FORMAT",
  "reason_text": "…",             // free text: the UI warns not to write cell values
  "evidence_hash": "b3:…"
}
```

**No `actor` or `timestamp` in the document:** the author and the time are in the `OVERRIDE_RECORDED`
event that registers it (§1), which points to the hash of this document. This way the override is a
reproducible data artifact (D2) and authorship stays unambiguous.

---

## 5. Intervention (`crucible.intervention.v1`)

Stored **encrypted** (`interventions/<id>.json.age`): it carries the corrected value and free text, which
may be PHI (H-59).

```jsonc
{
  "schema": "crucible.intervention.v1",
  "intervention_id": "int_77",
  "scope": {
    "kind": "b_field",                 // b_field | a_row | block | tranche
    "object": "LB",                    // target form (EDC sinks) or object (sink_vault_objects)
    "union_tag": "LBLOC",
    "key_hash": "b3:…",                // natural key of the row (docs/02 §B.8): survives a re-extraction
    "idx": 0,                          // explode index
    "field": "LBDAT",                  // target item (EDC sinks) or field
    "addr_hint": "LBLOC!C9877"         // informative, from the current extract
  },
  "action": "CORRECT",                                      // docs/03 §10
  "value": { "layer": "interp", "kind": "date", "v": "2025-03-14" },  // CORRECT only
  "reason_code": "DOMAIN_KNOWLEDGE",
  "reason_text": "…",
  "before_hash": "b3:…"
}
```

- **`CORRECT` targets (target object, key, field)** (H-70): with `split`, `concat`, `explode` or
  `object_split`, a cell of A does not say which cell of B changes. Actions on a row of A (`SKIP`,
  `QUARANTINE`, `RELEASE_QUARANTINE`) use `a_row` (H-182).
- **No `plan_version`**: the intervention does not depend on the plan, and the plan does not depend on it
  (§2).
- Author and time are in the `MANUAL_INTERVENTION` event. The engine computes the `after_hash` when it
  applies it, and it goes in the event. The intervention enters the `exec_hash` of its tranche (§3.1).
- A child run **carries** its parent's interventions and `ROWS_REVIEWED` decisions with the
  `CARRIED_FORWARD` / `STALE_EVIDENCE` verdicts (`docs/22` §2.3, H-182).

---

## 6. Report (`crucible.report.v1`)

Mandatory sections, in this order (the PDF/A is a rendering of the same JSON; the JSON is signed and the
PDF is registered by hash):

1. Identity: project, run, extract, plan (`plan_hash` and `policy_hash` per pair), contract, destination,
   `engine_version` and `verifier-py` version (`docs/14` §11). The destination includes **`target_kind`**:
   `simulated` | `vendor_test` | `vendor_production` (H-246, `docs/25` §2.10).
2. Volumes per object and gate.
3. Bidirectional coverage and its closure in GATE 5.5; final status per row (`final_row_status`).
4. Predicted and observed `manual_review_count`.
5. Policies decided (grouped by pattern) and amendments (§3.5).
6. **Manual interventions, listed one by one** (by id and hash; the value is not in the report).
7. Exceptions, arbitrations and survivors of the mutation protocol.
8. *(Removed, H-210e: SPC and the statistical discriminator are out of scope. The number is kept so that
   the section numbering does not change.)*
9. Declared risks: shared blind spot (including the time-zone database, `docs/01` §2.1), **MVP identity
   limitation** (the MVP engine host runs under the account that started it, which can technically read
   the data root, H-174), sources without snapshot isolation, objects without a natural key, **synthetic**
   data if it is, **simulated target** if `target_kind = simulated` (cover banner, `docs/25` §2.10), the **unverified assumptions relied on** (spike
   number, open decision, configuration version; `docs/23` §12.1), and **`dev_unsigned`** if the executables were not signed (`docs/14` §7).
10. Egress attestation.
11. Sign-offs (who, when, over which hash), external anchors (§1.2.4), external sign-offs (H-202) and
    segregation deviations.
12. **EDC sinks only (H-228, H-229, H-230):** the loss and exclusion register item by item (§11.1), the
    legacy audit archive summary (§11.2), the value-level reconciliation totals per hierarchy level and per
    attribute (locked, frozen, signed), and the post-load differences classified as migration differences
    or rule effects (`docs/08` §10, `docs/23` §8–§9). Added at the end so the earlier numbering does not
    change.

### 6.1 Formats (H-165)

| Data | In the JSON | In the PDF and on screen |
| --- | --- | --- |
| Date and time | `ts_unix_ms` (integer) | ISO 8601 in **UTC**: `2026-12-07T10:14:03Z` |
| Data date | `YYYY-MM-DD` | Same |
| Large integers | JCS integer (≤ 2^53−1) | Thousands separated by a **thin space** (U+2009): `998 211` |
| Percentages | Integer `*_ppm` or `*_bp` | With the decimals the unit gives, decimal point |
| Hashes | Full `b3:…` | Full, or the 12-character short code of `docs/10` §0 |

- The report's fixed text is **English** (the whole product is English only); technical names (enums, fields) are never translated.
- The hash of a confirmation (`EVIDENCE_ACKNOWLEDGED`) is computed over the **canonical data** that was
  shown, not over its formatted version: the same data gives the same hash on any screen.

---

## 7. Engine ↔ client protocol (JSON-RPC 2.0)

### 7.1 Transport: one local named pipe served by the engine host (H-127, H-69, H-174)

> **Origin (H-127, H-69).** The first version used stdio: the UI started the engine as a child, and closing
> it killed a run of hours. A second client left commands in an **on-disk queue** (`state/commands/`), and
> the actor was read from the JSON: anyone with write access to that folder could sign as someone else.
> Both are gone. Tauri 2 stays.
>
> **Origin (H-174).** Round 3 had one coordinator process and one pipe per run
> (`\\.\pipe\crucible-<project_id>-<run_id>`). It could not serve project-level methods (`project.create`,
> extract, `rulepack.*`, `reset-test`, close, purge, `audit verify`, `run.list`, `roles.change`), and
> `run_<n>` was assigned by a coordinator that did not exist yet. It is replaced by one engine host per
> installation.

- **One long-lived engine host per installation.** It owns all project-level state (`project.json`, the
  project ledger, the ID counters, the project lock) and is its **only writer**. It runs **one coordinator
  job per active run as a task inside the host**, not as a separate process. It stays alive when every
  client closes.
  - **MVP:** a detached process started by the user, on a single machine. It runs under the account that
    started it, and that account can technically read the data root: a declared limitation (report
    section 9, §6), detected by the hash chains and the external anchors.
  - **Target:** a Windows service with a virtual account.
  - The scheduled-task launcher and the separate MVP "run account" are dropped.
  - The **egress-broker** stays a separate process, the only one with network access (§9).
- It listens on a single, well-known **local named pipe**: `\\.\pipe\crucible`.
  - Created with `FILE_FLAG_FIRST_PIPE_INSTANCE` (nobody can have created it earlier to impersonate it) and
    `PIPE_REJECT_REMOTE_CLIENTS` (only clients on this machine).
  - Explicit **DACL**: access only for the SIDs in `roles.toml` (under the data root, §8), the host's own
    account, and the **administrators group**, which reaches the pipe with **only `ROLES_ADMIN`**
    (`docs/03` §12, H-207).
  - The client checks who the server is (`GetNamedPipeServerProcessId` and the Authenticode signature of
    that executable) before sending anything, so a fake server cannot squat the pipe name.
  - ⚠️ unverified (Windows APIs cited from memory, `docs/19` §8): confirmed in Phase 0.
- **Actor from the caller's token.** On each request with an effect, the host reads the caller's SID at
  **`SecurityIdentification`** level (it needs the SID, not full impersonation, H-174):
  `ImpersonateNamedPipeClient`, read the SID from the thread token, `RevertToSelf`. **The actor never
  travels in the message.** Capabilities are checked against that SID (`docs/03` §12).
- **Re-authentication** is verified by the host, not by the client (`docs/14` §1.3, H-198). The methods
  that need it are exactly those in the reauth column of `docs/03` §12.3.
- **All clients are equal.** The UI and the CLI are clients of the pipe; there is no "observer mode" and no
  on-disk command queue. Several clients at once, each with its own account; the host stays the **only
  writer** of project-level state, and each run's coordinator job is the only writer of that run's state.
- **Host stdout is forbidden**: there is no inherited channel; an accidental `print` has nowhere to go and
  logs go to the application log (`docs/14` §5).
- **No TCP sockets** in any process except the broker's outbound connections.

### 7.2 Methods (v1)

Every CLI command (`docs/14` §1) calls one of these methods (H-87). The single CLI table in `docs/14` §1 is
generated from this list, with the same **scope** column (H-179). Parameters by scope (H-174):

- **Installation** methods take no `project_id`.
- **Project** methods take `project_id`; the host executes them.
- **Run** methods take `project_id` and `run_id`; the host routes them to that run's coordinator job.

Which methods need re-authentication: `docs/03` §12.3, reauth column (H-198); this table does not
restate it.

#### 7.2.1 Installation scope

| Method | Capability | Returns / event |
| --- | --- | --- |
| `session.hello` | — | engine and schema versions, actor (from the caller's token), roles |
| `roles.change` | `ROLES_ADMIN` | `ROLES_CHANGED` (`roles.toml` changes only through this method, H-207) |
| `config.get` / `config.change` | `BOARD` / `CONFIG_CHANGE` | config / `CONFIG_CHANGED` |
| `bench.run` | `BENCH` | SLO |
| `inbox.list` / `inbox.ack` | `BOARD` | notices per role ("My work", `docs/10` §20) |
| `job.cancel` | that of the method that started the job | `JOB_CANCELLED` |
| `request.cancel` | — | — |
| `portfolio.add` | `PORTFOLIO_ADMIN` | `STUDY_ENQUEUED`. Enqueues an **existing** project (its source profile and template are declared at `project.create`) with priority and wave (`docs/24` §3, §10, H-232) |
| `portfolio.status` | `BOARD` | studies with their derived `study_state`; with `blocked`, the exception list only (`docs/24` §5, H-233) |
| `portfolio.plan` | `BOARD` | dry schedule: admission order, capacity forecast, wave calendar conflicts, loader budgets; no side effects |
| `portfolio.run` | `PORTFOLIO_ADMIN` (+ the capabilities of the steps it starts: `EXTRACT`, `PLAN_PROPOSE`, `RUN`) | starts or stops the scheduler's automatic steps; `CONFIG_CHANGED` |
| `portfolio.set` | `PORTFOLIO_ADMIN` | priority, wave, dependency, target cutover, hold/release of a study, or a capacity key; `CONFIG_CHANGED` in the `portfolio` chain (field, old and new value) |
| `portfolio.report` | `REPORT` | portfolio report: throughput, lead time per stage, exception rate (`docs/24` §9, H-235); `REPORT_SIGNED` |
| `template.list` / `template.impact` | `BOARD` | templates of the library / the template impact matrix of a version or draft (`docs/24` §4.6) |
| `template.draft` | `PLAN_PROPOSE` | draft template version built from a study's **signed** plan, stripped of study-specific values (`docs/24` §4.5) |
| `template.promote` | `PROMOTE_TEMPLATE` | `TEMPLATE_PROMOTED` with `template_hash`, predecessor, evidence studies and the impact matrix (`docs/22` §5, H-227) |
| `approve.batch` | That of the sign-off (`APPROVE_GATE2` or `APPROVE_GATE4`), per study | green-lane batch session (`docs/03` §11.8, `docs/24` §6.3, H-233): one re-authentication bound to the session manifest hash; per study `APPROVAL_SIGNED` + `CHAIN_ANCHORED` (+ `LOSS_REGISTER_SIGNED` for sign-off 2) in that run's chain; then one `BATCH_SIGNOFF_SESSION` |
| `backup.create` | `BACKUP` | writes a backup archive at `output` (signed `crucible.backup.v1` manifest + file contents); `BACKUP_TAKEN` in each project chain (W7, docs/14 §12.1) |
| `backup.restore` | `BACKUP` | verifies the manifest and every file, restores into a new empty `target` folder, runs `audit verify` on each restored project, appends `RESTORE_VERIFIED` (W7, docs/14 §12.2) |
| `log.rotate` | `CONFIG_CHANGE` | rotates the application log now (W7) |

#### 7.2.2 Project scope

| Method | Capability | Returns / event |
| --- | --- | --- |
| `project.create` / `project.get` | `RUN` / `BOARD` | project; `PROJECT_CREATED` |
| `project.close` | `APPROVE_CLOSE` (Supervisor and Release, one call each) | act (§3.6); `CLOSE_ACT_SIGNED` per signature, `PROJECT_CLOSED` with the second |
| `project.reopen` | `REOPEN_PROJECT` | `PROJECT_REOPENED` (H-176) |
| `run.create` | `RUN` | `run_id`, assigned by the host (§0.2); `RUN_CREATED`. Takes the **extract hash**, optional `parent_run` and `scope` (`full` \| `delta`) (H-174, H-177) |
| `run.list` | `BOARD` | runs |
| `preflight.run` | `RUN` | GATE 0 assertions at project level (run-level checks run at `run.start`, `docs/04` GATE 0) |
| `connection.test` | `EXTRACT` | result per identity (through the broker) |
| `source.preview` | `EXTRACT` + `READ_PHI` | first rows of the source before extracting |
| `extract.start` | `EXTRACT` | `job_id`; `EXTRACT_WRITTEN`. Project-scoped; takes the config and an optional `previous` extract hash (`docs/22` §4, H-177). The separate `extract.reextract` is removed |
| `source.fingerprint` | `EXTRACT` | read-only source fingerprint compared with the extract's; `SOURCE_FINGERPRINT_CHECKED` (H-187) |
| `explorer.profile` | `BOARD` | profiles without values |
| `rulepack.draft` / `rulepack.edit` / `rulepack.promote` | `PLAN_PROPOSE` / `PLAN_PROPOSE` / `RULEPACK_PROMOTE` | draft / rule (approve or reject a sentinel — CLI `rulepack sentinel decide` —, add a range) / `RULEPACK_PROMOTED` |
| `removals.decide` | `DECIDE` | `REMOVALS_DECIDED` (source rows removed between extracts that are already in V, `docs/22` §4.4, H-194) |
| `reset_test` | `PURGE_TEST` | deletes in the test identity what the project wrote (`docs/22` §3); with an optional `run_id`, only that run's earlier test writes (H-185) |
| `ledger.reset` | `PURGE_TEST` | `LEDGER_RESET`; test ledger reset after a sandbox refresh, with a `remote_id` re-check (H-220) |
| `purge.execute` | `PURGE` | executes the purge declared by the latest close act once the project is `CLOSED` and its purge hold elapsed; `PURGE_EXECUTED` with the deleted paths and their BLAKE3 (W7, docs/22 §6.5) |
| `key.rotate` | `KEY_ROTATE` | generates a new project data key, re-encrypts every `.age` file of the project and stores the new key wrapped by the KEK; `DATA_KEY_ROTATED` (W6, docs/14 §4.3) |
| `purge_dest` / `purge_dest.confirm` | `PURGE_DEST` (Release executes, Supervisor confirms, H-194) | request / `PURGE_CONFIRMED`, then `PURGE_EXECUTED` |
| `signoff.attach` | `ATTACH_SIGNOFF` | `EXTERNAL_SIGNOFF_ATTACHED` (H-202); takes `document_path`, hashes the document with BLAKE3 itself, refuses a different declared `document_hash` and archives it under `projects/<id>/signoffs/`; attaches to a run's sign-off 2 evidence or to the close act (W0) |
| `study.state` | `BOARD` | the project's `study_state` (`docs/03` §11.7) with the event that set it (H-232) |
| `audit.verify` | `AUDIT_VERIFY` | chains, anchors and signatures |
| `goto` | `BOARD` | address from `key`, `addr` or `remote_id` |

#### 7.2.3 Run scope

| Method | Capability | Returns / event |
| --- | --- | --- |
| `run.abandon` | `RUN` | `RUN_ABANDONED` |
| `run.status` | `BOARD` | gate, counters, stops, SLO, "waiting for X since…", "ready for sign-off 2" (H-185) |
| `run.start` / `run.resume` | `RUN` | `job_id` |
| `board.heatmap` | `BOARD` | heatmap |
| `grid.page` | `BOARD` + `READ_PHI` | paginated rows; `CELL_VALUE_VIEWED` coalesced per session and range (H-211) |
| `contract.snapshot` / `contract.diff` / `contract.rebaseline` | `EXTRACT` / `BOARD` / `CONTRACT_REBASELINE` | contract / diff / `CONTRACT_REBASELINED`. For the EDC sinks `contract.snapshot` takes the vendor CDE file (and the SDS, if any) and writes the normalised `cde.json` (§11.6, H-226) |
| `extension.approve` | `APPROVE_EXTENSION` | `EXTENSION_APPROVED` |
| `plan.propose` / `plan.get` / `plan.diff` | `PLAN_PROPOSE` / `BOARD` / `BOARD` | plan / diff |
| `plan.preview_column` | `PLAN_PROPOSE` + `READ_PHI` | `{mapping_id, steps?, limit?}` → at most 20 rows `{row_ordinal, address, raw, result, flags}` (the flagged rows first, up to half) + exact column coverage `{rows, ok, flagged, by_flag}`; writes nothing; `CELL_VALUE_VIEWED` |
| `plan.edit_steps` | `PLAN_PROPOSE` | `{mapping_id, steps}` on a `PLANNED` run → `{plan_hash, previous_plan_hash, status: "DRAFT"}`; the plan must compile; the mapping returns to `NEEDS_REVIEW`; the edit is kept in `plan_step_edits.json` and applied again by a re-plan; `OVERRIDE_RECORDED` |
| `plan.impact` | `BOARD` | dry impact of a change (differential) |
| `plan.import_spec` | `OVERRIDE_MAPPING` | overrides created |
| `evidence.required` | `APPROVE_GATE2` | the evidence items sign-off 1 requires (date columns and required items) with the plan's `evidence_hash` |
| `evidence.ack` | that of the sign-off it prepares | `EVIDENCE_ACKNOWLEDGED` (H-74); the host uses the plan's `evidence_hash` for the item and refuses a different declared hash; `gate.signoff1` requires every item for the current plan |
| `approve.gate2` / `approve.gate4` | `APPROVE_GATE2` / `APPROVE_GATE4` | `APPROVAL_SIGNED` + `CHAIN_ANCHORED`; sign-off 2 signs the Merkle root of the sealed tranche manifest set (§3.5, H-210a) |
| `approval.withdraw` | that of the sign-off being withdrawn | `APPROVAL_WITHDRAWN` |
| `decisions.list` / `decisions.decide` / `decisions.revoke` | `BOARD` / `DECIDE` / `DECIDE` | patterns / override / revoking override. `decisions.decide` also takes a loss-register entry number instead of a pattern (CLI `decide --loss-entry`, §11.1, H-228) |
| `amendment.propose` / `amendment.apply` | `DECIDE` / `DECIDE` | `AMENDMENT_PROPOSED` / `AMENDMENT_APPLIED` (no signature, H-210b) |
| `rows.review` | `DECIDE` | `ROWS_REVIEWED` (`pending_decision` rows, in batch) |
| `rows.accept_unloaded` | `ACCEPT_UNLOADED` (Supervisor and Release, one call each) | `UNLOADED_ACCEPTED`; one reason per row (H-184); refused without the sponsor's attached sign-off, the rows become `SPONSOR_DECLINED` (H-250) |
| `arbitration.resolve` | `ARBITRATE` | `ARBITRATION` |
| `intervene.preview` / `intervene` | `INTERVENE` | impact / `MANUAL_INTERVENTION` |
| `cell.inspect` | `BOARD` (+ `READ_PHI` to see values) | A→B→V chain with digest verification; `CELL_VALUE_VIEWED` |
| `cell.diff_runs` | `BOARD` + `READ_PHI` | cell-by-cell differences between two runs of the same extract (computed on the fly; no artifact); CLI `cell diff-runs` |
| `load.start` / `load.pause` / `load.resume` | `LOAD` | `job_id` / `LOAD_PAUSED` / `LOAD_RESUMED`; "Pause" finishes the batch in flight and sends no more |
| `load.requests` | `BOARD` | requests and responses by hash (no bodies) |
| `verify.postload` | `LOAD` | GATE 5.5; for the EDC sinks, value-level reconciliation against the readback and rule-effect classification (H-229, H-230) |
| `package.write` | `LOAD` | `sink_edc_migrator_package`: `job_id`; writes the package and its manifest `crucible.migrator_package.v1` (§11.4); `PACKAGE_WRITTEN`. Same preconditions as `load.start` for the same identity: `test` for the GATE 4.5 rehearsal, `prod` only after sign-off 2 and the cutover `GO` (H-223, `docs/22` §9) |
| `readback.import` | `LOAD` | registers the study data extract and the audit trail export taken from the target (files, by hash) as GATE 5.5 input when the readback is not fetched through the broker (H-230, `docs/23` §8) |
| `archive.write` | `RUN` | `job_id`; writes the legacy audit archive `crucible.audit_archive.v1` (§11.2) from the extract (phase `pre_load`) or completes its join index with target identities after GATE 5.5 (phase `post_load`); `AUDIT_ARCHIVED` (H-228) |
| `loss_register.get` | `BOARD` (+ `READ_PHI` for the archived values) | the run's `crucible.loss_register.v1` (§11.1), item by item. It is signed inside `approve.gate4`, which emits `LOSS_REGISTER_SIGNED` (H-228) |
| `cutover.record` | `APPROVE_CUTOVER` | `GO_NO_GO_RECORDED` (§3.7, H-189) |
| `design_change.propose` | `PLAN_PROPOSE` | submits the `crucible.design_change.v1` drafted by CRUCIBLE after the triage and the exhaustive search (§11.7); `DESIGN_CHANGE_PROPOSED`. Refused while any proposed column is not `CLINICAL` or while the study is over `max_new_items_per_study` (`DESIGN_GAP_TOO_LARGE`) (H-249) |
| `design_change.review` | `APPROVE_DESIGN_CHANGE` | one item per call: `APPROVED`, `EDITED` or `REJECTED` (a rejection names the destination); `DESIGN_CHANGE_APPROVED`. Re-authentication per call; refused for the identity that proposed the change (`CAPABILITY_DENIED`); no batch form (H-249) |
| `design_change.approve` | `APPROVE_DESIGN_CHANGE` | Supervisor records `DESIGN_CHANGE_APPROVED` over the BLAKE3 of the change document; `design_change.apply` refuses without that event or with another hash (`PRECONDITION_FAILED` / `HASH_MISMATCH`, W0) |
| `design_change.export` | `REPORT` | `design_change_spec`: writes the human-readable specification and the machine-readable file of an approved change for the study designer; refused until every item is decided and the sponsor's external sign-off is attached (H-249) |
| `design_change.verify` | `CONTRACT_REBASELINE` | takes the new design export (`contract.snapshot`), compares it with the approved change and the base design (`EXACT` or `MISMATCH`); `DESIGN_CHANGE_APPLIED`; with `EXACT`, the contract re-baseline follows (H-249) |
| `report.build` / `evidence.export` | `REPORT` | report / package; `REPORT_SIGNED` / `EVIDENCE_EXPORTED`. `evidence.export` takes an optional `profile` (`validation`, H-202) |
| `materialize` / `materialize.print_key` | `MATERIALIZE` / `MATERIALIZE_KEY` | path and logical hash; `MATERIALIZED` / `MATERIALIZE_KEY_REVEALED` (`docs/12`) |

`RUN_CLOSED` and `RUN_SUPERSEDED` are emitted by the engine, not by a method (`docs/22` §2.2, H-180).
`STUDY_STATE_CHANGED` is also emitted by the engine host, never by a method (H-232). The portfolio
methods are **installation** scope because they act across projects; each per-study effect is still
recorded in that study's own chains.

### 7.3 Notifications (engine → client)

`job.progress` · `job.cancelled` · `gate.stopped` (with `reason_code`) · `decision.required` ·
`approval.invalidated` · `slo.violation` · `run.finished` · `inbox.item` (notice addressed to a role).

### 7.4 Errors

JSON-RPC code + `data.exit_code` (`docs/03` §13) + `data.reason_code`. A capability error is
`exit_code = 7`; an engine of a different version from the run's, `exit_code = 9`
(`ENGINE_VERSION_MISMATCH`, `docs/14` §11). The error message never carries cell values (`docs/14` §5).

### 7.5 Messages and limits (H-148, H-160)

| Rule | Value |
| --- | --- |
| Frame | `u32 BE` with the length ‖ UTF-8 JSON (one JSON-RPC 2.0 message) |
| Maximum size | **1 MiB** per message, in both directions. A larger one is rejected and the connection is closed |
| Listings | Always paginated: `limit` (≤ 1,000) and an opaque `cursor`; the response carries `next_cursor` or `null` |
| Data grid | `grid.page` by row range or by `cursor`; the UI asks only for what is visible (H-160) |
| Long requests | Return a `job_id` at once; progress arrives by notification (§7.3) |
| Cancellation | `job.cancel` for jobs; `request.cancel` for a request in flight from that client |
| Logs | **Never** through this channel |
| Clients | Up to 8 simultaneous connections to the host; one more is rejected |

---

## 8. Data root layout

Everything that contains PHI is encrypted with age (`.age`). The classification and lifetime of each path
are in `docs/14` §4.1. The data root is written only by the engine host and the broker (H-199).

```
C:\CRUCIBLE-data\
  keys\                                    ← the KEK wraps the rest (docs/14 §4.3) ; `keys\<project>.data` is the project data key (age X25519, W6)
  config\roles.toml                        ← changed only through roles.change (H-207)
  tmp\<job_id>\*.age                       ← sorted runs of GATE 1 and temporary files (H-126)
  logs\app\                                ← host application log, no PHI
  portfolio\                               ← installation level, no PHI (H-232)
    portfolio.json                         ← crucible.portfolio.v1 (§11.5); written only by the host
    audit\chains\portfolio.jsonl           ← portfolio chain (§1.1)
  templates\                               ← template library, no PHI (docs/24 §4, H-227)
    profiles\<profile>\<version>.json      ← source profiles: rave · inform · generic_odm · generic_csv
    mapping\<profile>\<name>\<version>.json ← crucible.mapping_template.v1 (§11.3), promoted
    drafts\<id>.json                       ← template drafts (stripped of study values)
  projects\<project_id>\
    project.json                           ← no PHI; written only by the host (H-174)
    run.lock                               ← one active coordinator job per project (H-178)
    close_act\<sequence>.json              ← crucible.close_act.v1 (§3.6); act 1 is kept when act 2 supersedes it (H-176)
    design_change\<change_id>.json         ← crucible.design_change.v1 (§11.7, H-249); no values
    design_change\<change_id>\spec\*        ← design_change_spec output for the study designer (H-249)
    audit\chains\project.jsonl             ← project chain, written by the host (§1, H-174)
    rulepacks\<name>\<version>\*.age       ← promoted rulepacks (H-59)
    rulepacks\drafts\<id>\*.age            ← drafts with real examples
    ledger\<identity>\seg-<n>.parquet.age  ← what was written to each identity of V (docs/22 §3, §8.1); keys and remote_id, no values
    ledger\<identity>\manifest.json        ← segment manifest (§8.1, H-201)
    archive\<extract_hash>\                ← legacy audit archive, crucible.audit_archive.v1 (§11.2, H-228)
      manifest.json                        (no PHI: counts, hashes, profile, ODM version)
      odm.xml.age                          (ODM 1.3.2 ClinicalData with AuditRecord, Signature, Annotation)
      queries.parquet.age                  (legacy queries and messages; ODM 1.3.2 has no Query element)
      signatures.parquet.age               (original signer, meaning, date and time per signed object)
      join_index.parquet.age               (legacy ODM path ↔ structural key ↔ idempotency key ↔ final status)
    extracts\<extract_hash>\               ← shared by the project's runs
      manifest.json                        (includes source_freeze_ref and the source fingerprint, H-187)
      snapshot\<object>\<block>.parquet.age
      cellindex\<object>\<block>.parquet
      cellindex\keymap\<object>\<col>.parquet      (key_hash only; single path, docs/02 §B.8)
      profile\<object>.parquet.age                 (extremes, quantiles, distinct values: PHI)
      preclass\<object>\<block>.parquet
    runs\<run_id>\
      run_manifest.json
      contract\<identity>\contract.json
      contract\<identity>\cde.json                 (EDC sinks: normalised design, §11.6; contract_hash over it)
      contract\<identity>\cde.vendor.json          (the CDE file as received; kept for re-normalisation)
      contract\<identity>\sds.xlsx                 (optional SDS workbook, by hash)
      loss_register\<n>.json                       (crucible.loss_register.v1, §11.1; no values)
      lineage\<closure>\manifest.json             (crucible.lineage.v1, §11.8; closure = ab | abv; no values, H-251)
      lineage\<closure>\records\*.parquet.age     (per-cell lineage records, §11.8; keyed digests only)
      package\<identity>\<n>\crucible_manifest.json  (crucible.migrator_package.v1, §11.4)
      package\<identity>\<n>\data\*.csv.age  mapping\*.age   (package files, docs/23 §5.1)
      readback\<identity>\<n>\*.age                (study data extract and audit trail export read back, H-230)
      v_sample\<object>.parquet.age
      v_lookup\<object>\<field>.parquet.age        (H-103)
      plan\<plan_hash>.json
      overrides\<id>.json   amendments\<id>.json   rebaseline\<id>.json
      cutover\<n>.json                             (crucible.cutover.v1, §3.7)
      interventions\<id>.json.age
      tranches\assign\<source object>\<block>.parquet
      B\blocks\<target object>\<source object>\<block>\<profile>.parquet.age
      B\blocks\<target object>\<source object>\<block>\<profile>.manifest.json
      B\blocks\<target object>\<source object>\<block>\manifest.json
      B\held\<target object>\<source object>\<block>.parquet.age
      coverage\<target object>\<source object>\<block>.cov.age
      defects\<producer>\<target object>\<source object>\<block>\<profile>.parquet.age
      defects\patterns.parquet.age
      audit\chains\{coord,broker,w00..wNN}.jsonl   audit\chains\*.torn
      verdicts\a1\<tranche>.json.age               (hidden from Auditor 2 by the commitment until VERDICT_A2, H-210d)
      load\batches\<identity>\<bat_id>.json.age    (crucible.dest_batch.v1, §9)
      load\responses\<identity>\<bat_id>.json.age  (crucible.dest_response.v1, §9)
      load\holds\<identity>\<object>.parquet
      load\keymap\<identity>\<object>\<source>\<block>.parquet
      reports\   evidence\
      materialized\<mat_id>.db                     (SQLCipher, docs/12)
      state\state.db                               ← cache; there is no command queue
```

- **`<source object>` is the `union_tag`** when there is an `object_union` (by default, the table name).
- **`defects/` has one file per producer and tranche** (H-79): `<producer>` ∈ `gate1`, `transform`, `a1`,
  `a2`, `load`. Parquet does not support append, and an artifact is written by a single component
  (`docs/01` §5). Auditor 1's files stay hidden from Auditor 2 until `VERDICT_A2` by the hash commitment
  held unrevealed in the `coord` chain; there is no per-run age recipient (H-210d).
- `load/holds/` and `ledger/` carry no values: idempotency keys, `remote_id`, `load_hold` and
  `final_row_status`.
- `coverage/` carries exception addresses and reasons; it is encrypted because, together with the extract,
  it reveals which patients have anomalous data.
- **WebView2 user data and UI logs live outside the data root**, in each user's profile (H-199). The
  former `webview2\<sid>\` folder is removed from the data root.
- Encrypted Parquet files (`*.parquet.age`) are written as one age stream per row group, with a sidecar
  index (§10.4, H-200).
- **W6 at-rest files (2026-12-15).** The extract snapshot and profile tables (`*.parquet.age`), the GATE 1
  `tmp\` runs and spills, the sealed B (`runs\<run>\b\outcomes.json.age`, `events.json.age`) and
  `decisions.json` are encrypted with the project data key. `extract_manifest` declares `unencrypted = false`.
- **Backup archive (`crucible.backup.v1`, W7).** One file: the line `CRUCIBLE-BACKUP-V1\n`, a little-endian
  `u64` header length, the JCS sealed manifest (`schemas/backup.v1.json`: `created_unix_ms`, `chain_heads`,
  `files` with `{path, bytes, b3}`, `files_root = BLAKE3(JCS(files))`, `signing_public_key`) and then the
  bytes of every listed file in path order. `tmp\`, `runs\<run>\state\` and `materialized\` are not
  copied (regenerable).
- **Round 5 (H-228, H-232, H-227).** `portfolio\` and `templates\` are installation-level and hold no PHI.
  `archive\` is per project and per extract, because the legacy audit trail comes from the extract; its
  join index is completed after GATE 5.5 with the readback outcome (§11.2). The Migrator package and the
  readback files carry PHI and are encrypted at rest; the plaintext hand-over copy of the package is
  written by the broker outside the data root (§9.1). Retention of each path: `docs/14` §4.1.
- `<target object>` in the paths above is the **form** for the EDC sinks (H-225).

**Test data is not in the data root (H-237).** The four test sets are synthetic or open, carry no PHI and
live in the **repository**, under `testdata\`. The normative layout is `docs/25` §6; in outline:

```
<repository>\testdata\
  gen\  vaultsim\  requirements.lock    generators (docs/25 §7) and the target test double (docs/25 §2.9)
  V_vault\        cde.json, sds\ (CSV sheets), sites.csv, vault.db with 20 casebooks, variants\no_sds\
  A_control\      UPSTREAM.lock.json, template\, decisions.json; source\ and inspect.db regenerated, not committed
  B_poor\         source\ package, variants\, template\, rulepack\, defects.json, inspect.db
  C_massive\      marginals.json, template\, rulepack\, inject\; source\ and inspect.db regenerated
  (every set)     seed.json, MANIFEST.json, EXPECTED.json (golden results, docs/25 §8)
```

A test project points its extract at a `testdata\` package like any other source; its runs still write
under the data root.

Approximate count at 10⁹ cells (≈ 2·10⁷ rows × 50 columns, 1 M rows/block): ~20 blocks per large object,
~6 tranches per block → **on the order of 10³ data files**, not 10⁶.

### 8.1 Project ledger: append-only segments (H-201)

> **Origin (H-201).** The ledger was rewritten as a whole on every destination response: with 15.8 M rows
> in batches of 500 that is about 31 k rewrites of a growing file (O(n²)).

- **One segment per `DEST_RESPONSE` batch**: `ledger\<identity>\seg-<n>.parquet.age`, `n` from 1 with no
  gaps. A segment is never modified after it is written (temporary file + `FlushFileBuffers` +
  `MoveFileExW`, `docs/01` §6.2).
- **Hash-chained:** each segment records the plaintext hash of the previous one, and the **segment
  manifest** `ledger\<identity>\manifest.json` lists, in order, each segment's `n`, plaintext hash,
  previous hash and the `event_id` of the `DEST_RESPONSE` that produced it. Truncating or rebuilding the
  ledger is detected by `audit verify`.
- **Compaction** into one version at **GATE 5.5**, `purge-dest` and `reset-test`: the result is one new
  segment, and the new manifest records the hashes of the segments it replaces. Compaction never drops a
  row; it only merges.
- **GATE 4.5 writes the `test` ledger** and GATE 5 the `prod` ledger (`docs/04` GATE 4.5/5).
- The ledger's hash in the close act (§3.6) and in events is the plaintext hash of `manifest.json`.
- Columns: as in `docs/22` §3.2, with two round-4 changes: `parent_run` is renamed
  **`previous_writer_run`** (the run that wrote the key before the current writer), and every row carries
  **`policy_hash`** next to `plan_hash` and `exec_hash` (H-196, H-201).
- The ledger is written only by the engine host (H-174).

---

## 9. Egress-broker protocol (`crucible.dest_batch.v1` / `crucible.dest_response.v1`, H-72)

> **Origin (H-72).** The `Sink` "went through the broker", but nothing said who built the requests, who
> held the session or what was on disk between the two.

**Split of work:**

| | Worker (`load`, no network) | Broker (the only one with network) |
| --- | --- | --- |
| What it does | Builds the **batch** with the values already serialized (`wire_encode`, `docs/21` §2) and the operation | Translates the operation into destination requests with the transport adapter, and sends |
| Session, credentials, renewal | No | **Yes** (`docs/04` §5.0) |
| Pagination, rate limit, retries | No | **Yes** |
| Writes | `load/batches/` | `load/responses/` and its `broker` chain |
| Reads the extract or B | Yes (B) | **Never** |

### 9.1 Batch (`crucible.dest_batch.v1`)

```jsonc
{
  "schema": "crucible.dest_batch.v1",
  "batch_id": "bat_903",
  "run_id": "run_3",
  "identity": "prod",                       // prod | test
  "identity_hash": "b3:…",
  "sink": "sink_edc_api",                   // docs/03 §14.1; sink_vault_objects uses the same schema
  "operation": "upsert",                    // create | upsert | exists | lookup | read_back | sample | delete
  "object": "VS",                           // EDC: form definition; sink_vault_objects: object name
  "plan_hash": "b3:…",
  "tranches": ["VS/VS/b0/T1"],
  "records": [
    { "idempotency_key": "cr1-…",
      "structural_key": { "site": "014", "subject": "XP301-014-0237", "event_group": "WK08", "event_group_seq": 1,
                          "event": "WK08", "form": "VS", "form_seq": 1, "item_group": "VS", "item_group_seq": 1 },
      "fields": { "VSORRES_WEIGHT": { "value": "72.4", "unit": "KG" }, "VSTIM": "09:30" } }
  ],
  "query": null                             // for exists/lookup/read_back: { "field", "values": [...] }
}
```

- **Destination fields only.** Never shadow columns or anything from the extract (`docs/01` §6.3).
- `structural_key` is present only for the EDC sinks (H-225, `docs/23` §2.1); `fields` then holds item
  values in the public value formats (codes, value + unit code, `yyyy-MM-dd` with `UN`, H-226,
  `docs/23` §4). Item names and values in the example are illustrative (XP-301, `docs/10` §0.3).
- Size per batch ≤ `Capabilities.max_batch_records` and ≤ `max_filter_values` in queries (`docs/05` §1.4).
  For **`sink_vault_objects`** (H-240), **`max_batch_records = 500`** (REST bulk `/vobjects`, 500 records
  and 50 MB per request) (H-213). For **`sink_edc_api`** the public limits apply: 100 subjects or events
  per call; 25 forms × 100 items per set-data call; the burst limit per 5-minute window; 20 logins per
  minute (H-240, `docs/23` §5.2).
- **`sink_edc_migrator_package` sends no batches.** It writes files (§11.4); nothing goes through the
  broker's request path. The hand-over copy of the package is written by the broker to the identity's
  declared hand-over location, so the broker stays the only component that writes outside the data root
  (`docs/01` §6.3, `docs/23` §5.1).
- **Pre-send assertion: idempotency keys are unique within the batch** (H-213). In Vault, a duplicate
  `idParam` value fails the whole batch; on raw objects a uniqueness error also fails the whole batch.
- Stored encrypted. Its hash (plaintext) goes in the `DEST_REQUEST` event.

### 9.2 Response (`crucible.dest_response.v1`)

```jsonc
{
  "schema": "crucible.dest_response.v1",
  "batch_id": "bat_903",
  "batch_hash": "b3:…",
  "attempts": 2,
  "remote_id_checked": "vault-12345",       // vaultId returned by /auth, compared with Identity.remote_id (H-215)
  "rate": { "burst_remaining": 1900, "response_delay_ms": 0 },   // from the burst-limit headers (H-215)
  "results": [
    { "idempotency_key": "cr1-…", "status": "created", "remote_id": "V0B000000001001", "error": null }
  ]
}
```

- `status` ∈ `created` · `updated` · `unchanged` · `rejected` · `found` · `not_found` · `not_sent`.
- `error` = `{code, message}` from the destination. The message **may repeat values** that were sent: that
  is why the response is encrypted, and only its hash stays in the chain (`DEST_RESPONSE` event).
- The project ledger (one segment per response, §8.1), `load/keymap/` and `load/holds/` are derived from the
  responses.

#### 9.2.1 Veeva Vault response mapping (H-213; `sink_vault_objects` only, H-240)

Vault returns per-record results **in input order**; a record-level WARNING ("No changes in values") is a
no-op; the record `event` is `created__sys` or `updated__sys`
(source: <https://general.veevavault.dev/vault-api/api-reference/25.3/vault-objects/create-upsert-object-records/>).

| Vault per-record result | `status` | `final_row_status` (`docs/03` §6.3) |
| --- | --- | --- |
| SUCCESS, `event = created__sys` | `created` | `LOADED_CREATED` |
| SUCCESS, `event = updated__sys` | `updated` | `LOADED_UPDATED` |
| WARNING, no change in values (no-op) | `unchanged` | **`LOADED_UNCHANGED`** |
| FAILURE | `rejected` | `DEST_REJECTED` |

The broker matches results to records by position and checks the returned `id_param_value` against the
record's idempotency key. Vault Loader is not used by the engine (it does not guarantee order from API
v26.2 on).

**`sink_edc_api` (H-223, H-240).** The public Clinical Data API's upsert returns `SUCCESS:UPDATED` even when
no value changed (`docs/23` §5.2). The broker therefore cannot tell `LOADED_UPDATED` from
`LOADED_UNCHANGED` from the response alone: it maps a success to `updated`, and GATE 5.5 sets
`LOADED_UNCHANGED` when the read-back value equals the ledger's `b_row_digest` from before the call.
`sink_edc_migrator_package` has no per-record response; `final_row_status` comes from the readback of
GATE 5.5 (value-level reconciliation, H-230).

#### 9.2.2 Session and throttling with Veeva Vault (H-208, H-215)

- **`vaultId` check:** after `/auth`, the broker compares the returned `vaultId` with `Identity.remote_id`.
  A mismatch stops with `IDENTITY_MISMATCH` (with a wrong DNS name the session may open in a different
  Vault). The value checked goes in `remote_id_checked`.
- **Session lifetime:** keep-alive, and a forced re-authentication before the 48-hour hard session cap
  (`docs/09`, `docs/14` §9).
- **Client ID:** every call sends `X-VaultAPI-ClientID`, generic per installation
  (`crucible-migration-client-<version>`), with no project or person data.
- **Burst limit:** the broker reads `X-VaultAPI-BurstLimitRemaining` and `X-VaultAPI-ResponseDelay` and
  backs off near 10 % remaining. Over the limit, Vault delays responses rather than rejecting them;
  `/auth` has its own 1-minute limit and fails when it is exceeded. Vault enforces **no daily limit**
  (since v21.1), so the response records no daily quota (the round-3 `daily_remaining` field is removed).

### 9.3 Network and port

- The broker connects only to the identity's `hosts` (`docs/05` §1.1), **with the port each host declares**
  (443 by default). The broker's firewall rule is created by the project's administrative step with those
  ports (`docs/14` §7); there is no fixed port in the code (H-141).
- OAuth/OIDC authentication profiles add `login.veevavault.com` to the broker allow-list (H-215).
- It validates the TLS certificate name against the allow-list (`docs/04` GATE 0).

---

## 10. Parquet layout (`crucible.parquet_layout.v1`, H-125, H-130, H-200)

> **Origin (H-125).** Digests are defined over canonical bytes (`docs/02` §A.3–A.4), but the extract and B
> are Parquet: without a written layout, the verifier did not know from which column to take those bytes,
> or whether the Arrow type that one library version wrote matched another's.

### 10.1 Columns

| File | Identity columns | Value columns |
| --- | --- | --- |
| Extract (`snapshot/`) | `__row_ordinal` INT64, `__read_seq` INT64, `__phys` BINARY (physical position: sheet and cell, or line; H-89) | One per column of A, named with its letter (`A`, `B`, …, `AA`), **mandatory** `BINARY` type, with the bytes of `raw_encode` |
| B (`B/blocks/`, `B/held/`) | `__src_object` BINARY (UTF-8), `__src_row` INT64, `__src_idx` INT32 | One per target field or item (`VSORRES_WEIGHT`; a unit item adds `VSORRES_WEIGHT:unit`, `docs/05` §1.6.3), mandatory `BINARY` with the bytes of `interp_encode`; and `__src_<letter>` `BINARY` with the RAW bytes of each column consumed |

- **The canonical bytes are the value.** NULL is written too (`0x10` in RAW, `0x00` in INTERP): no value
  column is nullable, so "Parquet null" does not exist.
- **Optional `__view_<col>` columns** with a readable Arrow type (date, decimal, text) for human tools.
  **They enter no digest** and the verifier ignores them.
- **Row order:** extract by `__row_ordinal`; B by `(__src_row, __src_idx)`.

### 10.2 `WriterProperties` (enumerated)

| Property | Value |
| --- | --- |
| Writer version | Parquet 1.0 (v1 data pages) |
| Compression | ZSTD level 3 |
| Dictionary | Enabled; *fallback* to PLAIN |
| Statistics, column/page index, Bloom filters | **Disabled**: the `min`/`max` of a value column is PHI and also varies between versions |
| Rows per group | 65,536 |
| Data page limit | 1 MiB |
| `created_by` | `crucible <engine_version>` |
| Key-value metadata | Only `crucible.layout = crucible.parquet_layout.v1` |
| Declared sort columns | None |

⚠️ The exact names of these options in the `parquet` crate are unverified (`docs/14` §10).

### 10.3 Two levels of reproducibility (H-130)

| Level | What is compared | Normative | What for |
| --- | --- | --- | --- |
| **Content** | `col_digests`, `coverage_counts`, counts, recomputed from the canonical bytes | **Yes** | Auditors, `verifier-py`, re-baseline, comparison across engine versions |
| **File** | `file.plain_b3` of the plaintext Parquet | No | Integrity: the file has not changed since it was written |

Two versions of the engine (or of the Parquet library) may write different files with the same content:
that is **not** a failure. Different content is (`docs/14` §9).

### 10.4 One age stream per row group, with an index (H-200)

> **Origin (H-200).** Decrypting a whole `.age` file into memory does not scale: 1 M rows × 50 text
> columns is 1 GB or more per block, and a worker gets 2 GiB. Halving the batch after `WORKER_OOM` cannot
> shrink a file that must be read whole.

- An encrypted Parquet file (`*.parquet.age`) is a **sequence of independent age streams**, one per
  **row group**, plus one for the bytes before the first row group and one for the footer (Parquet
  metadata). The plaintexts of the streams, concatenated in order, are the Parquet file byte for byte, so
  `file.plain_b3` (§10.3) does not change meaning.
- A **sidecar index** (no PHI), next to the file as `<file>.parquet.idx.json`, is part of this layout. For
  each stream it records: kind (`head`, `row_group`, `footer`), row-group ordinal, first row and row count,
  byte offset and length in the encrypted file, plaintext length, and the BLAKE3 of the plaintext.
- A reader decrypts the footer and then **only the row groups it needs**; memory is bounded by the row
  group (65,536 rows, §10.2), not by the file.
- **Admission control counts file bytes** from the index (plaintext lengths), not rows (`docs/14` §4.2,
  `docs/01` §7.2).
- The index is verified before use: each stream's plaintext hash must match, and the concatenation must
  hash to `file.plain_b3`.
- ⚠️ unverified: whether the `parquet` crate exposes row-group byte ranges on write in the pinned version
  (`docs/14` §10).

---

## 11. Casebook, archive and portfolio artifacts (round 5)

> **Origin (H-223, H-226, H-227, H-228, H-232, H-249).** The Vault EDC target (`docs/23`) and the portfolio
> (`docs/24`) add eight documents (the seventh, the design change, by H-249; the eighth, the lineage closure, by H-251). They follow §0: canonical JSON, a `schema` field, hashes over the
> plaintext, no time except in events. Examples use the reference study XP-301; its figures are stated
> only in `docs/10` §0.3, and the numbers here are illustrative.

### 11.1 Loss and exclusion register (`crucible.loss_register.v1`, H-228)

Everything from the source that does **not** reach the target as data, item by item. It is a **mandatory**
artifact for the EDC sinks, shown item by item at sign-off 2 and signed with it (`LOSS_REGISTER_SIGNED`).
It carries **no cell values**: only addresses, counts, digests and decisions. The values stay in the legacy
archive (§11.2).

```jsonc
{
  "schema": "crucible.loss_register.v1",
  "project_id": "prj_xp-301",
  "run_id": "run_2",                     // XP-301 production run (docs/10 §0.3.5)
  "extract_hash": "b3:…",
  "plan_hash": "b3:…",
  "contract_hash": "b3:…",               // canonical cde.json of the pinned casebook version (§11.6)
  "audit_archive": "b3:…",               // hash of the crucible.audit_archive.v1 manifest that holds the values
  "entries": [
    {
      "entry": 1,                        // position, from 1, no gaps
      "category": "data_item",           // closed list below
      "reason_code": "INTENTIONAL_DROP", // docs/03 §5
      "source": { "dataset": "DM", "column": "AGE" },
      "target": { "form": "DM", "item_group": "DM", "item": "AGE" },   // the item it would have gone to, or null (AGE is set by rule R01)
      "count": 6000,                     // cells, rows, queries or records affected
      "content_digest": "b3:…",          // keyed digest of the affected source content
      "outcome": "dropped",              // dropped | ARCHIVED_ONLY | NOT_SENT | carried_as_attribute
      "source_outcome": "NO_INFORMATION",   // data_item and data_row with no target: NO_INFORMATION | SPONSOR_DECLINED (docs/03 §2.3, H-249); null for other categories
      "triage": { "class": "REDUNDANT",  // EMPTY | REDUNDANT | TECHNICAL (docs/03 §2.4)
                  "function": "age in completed years at the SCR event date from DM.BRTHDAT",   // REDUNDANT only: the declared function
                  "rows_checked": 6000, "counter_examples": 0, "proof_hash": "b3:…" },
      "decision": { "kind": "triage", "ref": "b3:…", "event": "evt_coord-1204" },   // kind: triage | sponsor_declined | template_exclusion | override | intervention | rows_reviewed | accept_unloaded | policy (H-249); who and when are in the event (D2)
      "archive_ref": { "file": "odm.xml.age", "join_index_digest": "b3:…" },   // archive file and the join-index rows that hold the values
      "text": "Legacy age is a function of the birth date and the Screening date on every row; Vault sets AGE by rule R01."
    },
    {
      "entry": 2,
      "category": "query",
      "reason_code": "QUERY_NOT_TRANSFERABLE",
      "source": { "dataset": "queries", "scope": "form_level" },
      "count": 312,
      "content_digest": "b3:…",
      "outcome": "ARCHIVED_ONLY",
      "decision": { "kind": "override", "ref": "b3:…" },
      "archive_ref": { "join_index_digest": "b3:…" },
      "text": "Form-level legacy queries; the target accepts event- and item-level queries only."
    },
    {
      "entry": 3,
      "category": "audit_trail",
      "reason_code": null,
      "source": { "dataset": "odm.xml", "element": "AuditRecord" },
      "count": 2904118,
      "content_digest": "b3:…",
      "outcome": "ARCHIVED_ONLY",
      "decision": { "kind": "policy", "ref": "H-228" },
      "archive_ref": { "join_index_digest": "b3:…" },
      "text": "The legacy audit trail is not replayed into the target; it is kept as a certified archive."
    }
  ],
  "totals": { "by_category": { "data_item": 1, "query": 1, "audit_trail": 1 }, "by_reason_code": { "INTENTIONAL_DROP": 1, "QUERY_NOT_TRANSFERABLE": 1 },
              "by_source_outcome": { "NO_INFORMATION": 1, "SPONSOR_DECLINED": 0 } }   // H-249
}
```

- **`category` (closed list, H-228; what each covers: `docs/23` §7.2).**

  | `category` | Covers |
  | --- | --- |
  | `data_item` | A source column that is not carried: `NO_INFORMATION` with its triage class and proof, or `SPONSOR_DECLINED` with the sponsor's sign-off reference (H-249) |
  | `data_row` | Whole rows that end as `ARCHIVED_ONLY` (only `SPONSOR_DECLINED` datasets, H-249) or `NOT_MAPPED` with a `NO_INFORMATION` proof, or rows skipped by a signed `SKIP`, which is allowed only for rows proven `NO_INFORMATION` (`EMPTY`, `DUPLICATE_ROW`, `TECHNICAL`; `docs/03` §2.5, H-250) |
  | `codelist_value` | A source codelist value that is not carried: `SPONSOR_DECLINED` after a rejected codelist extension (H-249) |
  | `query` | Legacy queries that cannot be carried (`QUERY_NOT_TRANSFERABLE`) |
  | `query_authorship` | Original authors and times of carried queries (the target attributes them to the migration user) |
  | `audit_trail` | The legacy audit trail, not migrated by the target; always one entry |
  | `signature` | Original signer and date of legacy signatures (carried as attributes without them) |
  | `provenance` | Provenance fields not set in the target, while their input path is unconfirmed (I17) |
  | `source_deletion` | Source forms and items flagged deleted and excluded by the loader |
  | `attribute` | Statuses the chosen sink cannot carry (for example any attribute with `sink_edc_api`) |
  | `unloaded` | `DEST_REJECTED` or `HELD` rows accepted unloaded at close (`ACCEPT_UNLOADED`); always `SPONSOR_DECLINED` with the sponsor's sign-off reference (H-250) |

- **No actor or time in the document** (D2, as for overrides, §4): who decided and when come from the event
  in `decision.event`.
- **`source_outcome`, `triage` and `decision.kind` (H-249).** A `data_item`, `data_row` or
  `codelist_value` entry with no target holds `source_outcome` `NO_INFORMATION` (with `triage`: class, the
  declared function for `REDUNDANT`, rows checked, counter-examples = 0 and `proof_hash`; `decision.kind =
  triage`) or `SPONSOR_DECLINED` (with `decision.kind = sponsor_declined`, `decision.ref` = the
  `crucible.design_change.v1` hash, and the `EXTERNAL_SIGNOFF_ATTACHED` event of the sponsor's decision). A
  column that is `CLINICAL` cannot have `decision.kind` `override` or `template_exclusion`: `audit verify`
  rejects it.
- **`outcome = ARCHIVED_ONLY` for non-data items (H-249).** For `query`, `audit_trail`, `signature` and
  similar non-data categories, `ARCHIVED_ONLY` only says that the item is kept in the certified archive. As
  a `final_row_status` of source **data** rows it applies only to `SPONSOR_DECLINED` data (`docs/03` §6.3).
- **`design_change_requested` is withdrawn (H-249, supersedes H-241).** The earlier kind kept clinical data
  as `dropped`/`ARCHIVED_ONLY` while a request to the study designer was pending, and a rejected request was
  re-decided as `ACCEPT`. Now a pending design change is not a register entry: it is a `NEW_ITEM` in the
  `crucible.design_change.v1` (§11.7), and it **blocks** sign-off 2 until it is applied or the sponsor
  declines it.
- `text` is fixed per template exclusion or written by the decider. The UI warns not to write cell values
  in it.
- **Totals balance with the coverage matrix** (`docs/04` §7): every `dropped` column and every
  `ARCHIVED_ONLY`, `NOT_MAPPED` or skipped row of the run has exactly one entry; `audit verify` checks it.
  `by_source_outcome` balances with the source outcome counts of `docs/04` §7 (H-249).
- Path: `runs\<run_id>\loss_register\<n>.json` (§8). Not encrypted: it carries no values. The close act
  binds its hash (§3.6).

### 11.2 Legacy audit archive (`crucible.audit_archive.v1`, H-228)

The legacy audit trail, queries, signatures and annotations, kept as a **certified dynamic archive** that
can be re-joined with the migrated data (EMA guideline §6.10 and §6.12; FDA Q&A Q5 and Q8; `docs/23` §6,
§11). It is **not** replayed into the target: the public documentation says that pre-migration audit trail
is not migrated (`docs/23` §6).

It is a folder (`projects\<project_id>\archive\<extract_hash>\`, §8) with a manifest:

```jsonc
{
  "schema": "crucible.audit_archive.v1",
  "project_id": "prj_xp-301",
  "extract_hash": "b3:…",
  "source_profile": "generic_odm",       // docs/03 §14.2
  "phase": "post_load",                  // pre_load (after GATE 3) | post_load (join index completed after GATE 5.5)
  "files": [
    { "path": "odm.xml.age",            "kind": "odm_1_3_2",  "plain_bytes": 0, "plain_b3": "b3:…" },
    { "path": "queries.parquet.age",    "kind": "queries",    "plain_bytes": 0, "plain_b3": "b3:…" },
    { "path": "attributes.csv.age",     "kind": "attributes", "plain_bytes": 0, "plain_b3": "b3:…" },
    { "path": "signatures.parquet.age", "kind": "signatures", "plain_bytes": 0, "plain_b3": "b3:…" },
    { "path": "join_index.parquet.age", "kind": "join_index", "plain_bytes": 0, "plain_b3": "b3:…" }
  ],
  "files_root": "b3:…",                  // Merkle root of files[].plain_b3 in path byte order (§1.2.1)
  "study": "XP-301",
  "target_identity": "prod",             // identity whose readback completed the join index; null in pre_load
  "odm": { "version": "1.3.2", "file_oid": "…", "vendor_extensions": ["…"] },   // namespaces kept verbatim
  "counts": { "audit_records": 2904118, "signatures": 0, "annotations": 0, "queries": 9870, "query_messages": 0 },
  "join_index": {
    "rows": 0,
    "keys": ["odm_path", "source_addr", "structural_key", "idempotency_key", "final_row_status", "audit_record_count", "first_audit_ts", "last_audit_ts"],
    "completed_by_run": "run_3",          // run whose GATE 5.5 last filled final_row_status (XP-301: the corrective child of run_2); null in pre_load
    "unjoined": 0                          // source records with no target identity, each also in the loss register
  },
  "certification": { "method": "hash_and_sign", "verifier": "crucible-engine" }   // who read the archive back: crucible-engine | verifier-py
}
```

- **The ODM file** is ODM 1.3.2 `ClinicalData` with `AuditRecord`, `Signature` and `Annotation`, as
  exported by the source or rebuilt by the source adapter from the profile's audit fields (`docs/24` §4.2).
  When the source export is itself ODM, its bytes are kept unchanged and its hash recorded; a rebuilt file
  is marked so in `files[].kind`.
- **Queries and signatures** go in separate Parquet files: ODM 1.3.2 has no `Query` element (ODM v2.0 has one), and a flat signature table is easier to check. A vendor
  query extension present in the source is kept verbatim in the ODM file as well.
- **The join index** is the key of H-228(a): one row per source record, with the source record id (ODM OID
  path with repeat keys), the source address, the **structural key** (H-225), the idempotency key and,
  after GATE 5.5, the `final_row_status` from the readback. With it, the audit trail of any target value can be
  found in the archive and vice versa.
- **Certified copy.** The manifest is signed; its hash is in `AUDIT_ARCHIVED`, the loss register (§11.1)
  and the close act (§3.6). `certification.verifier` names who read the archive back: today the engine
  decrypts every file after writing it and compares it with the extract; `verifier-py` does not re-read it.
  Whether this satisfies a sponsor's definition of a certified copy is the sponsor's decision, recorded as
  an external sign-off (H-202).
- The archive is PHI: every data file is `.age`. Retention: `docs/14` §4.1.

### 11.3 Mapping template (`crucible.mapping_template.v1`, H-227)

A versioned mapping for a source profile and a standard (CDASH-aligned) form set. Identified as
`<profile>/<name>@<version>` (`docs/24` §4.3). Carries **no PHI**: codelist value maps hold only controlled
terms of the design, never a free-text value seen in a study.

```jsonc
{
  "schema": "crucible.mapping_template.v1",
  "template": "generic_odm/cdash-core",
  "version": 3,
  "predecessor": "b3:…",                 // hash of version 2, or null
  "source_profile": "generic_odm",
  "form_set": ["DM", "VS", "LB", "AE", "CM", "EX", "MH", "DS"],
  "rulepack_seed": "b3:…",               // PHI-free rules and patterns of the profile (docs/13)
  "structure": {                         // per (source dataset, form) pair, same shape as the plan's pairs[].structure (§2, H-225); a pair may declare "row_scope": "decided_supplemental" (H-266)
    "VS→VS": { "site":  { "source": ["VS.SITEID"],   "ops": [ { "op": "trim" } ] },
               "subject": { "source": ["VS.SUBJID"], "ops": [ { "op": "trim" } ] },
               "event": { "source": ["VS.EVENTOID"], "ops": [ { "op": "map_enum", "table": "visit_to_event" } ] },
               "sequences": [] }
  },
  "study_bindings": ["visit_to_event", "visit_to_event_group"],   // tables each study supplies at GATE 2; never stored here
  "items": [
    {
      "entry": "VS.WEIGHT",
      "source": { "dataset": "VS", "column": "WEIGHT", "match": ["VSORRES_WEIGHT", "WEIGHT_KG"] },   // matching hints
      "target": { "form": "VS", "item_group": "VS", "item": "VSORRES_WEIGHT" },
      "ops": [ { "op": "trim" }, { "op": "cast", "to": "decimal", "scale": 1, "rounding": "HALF_EVEN" } ],   // docs/21 vocabulary only
      "unit": { "source": ["VS.WEIGHTU"], "ops": [ { "op": "map_enum", "table": "unit_weight" } ], "unit_codelist": "UNIT_WEIGHT" }   // the <item>:unit cell (docs/05 §1.6.3)
    }
  ],
  "unions": [ { "form": "LB", "sources": ["LB", "LBLOC"] } ],
  "codelist_maps": [ { "item": "DM.SEX", "map": { "M": "M", "F": "F", "Male": "M", "Female": "F" } } ],
  "approved_exclusions": [               // H-249: only NO_INFORMATION columns, re-proved by the triage in every study
    { "source": { "dataset": "DM", "column": "AGE" }, "reason_code": "INTENTIONAL_DROP", "triage": "REDUNDANT",
      "function": "age in completed years at the SCR event date from DM.BRTHDAT",
      "loss_register_text": "Legacy age is a function of the birth date and the Screening date; Vault sets AGE by rule R01." }
  ],
  "design_additions_seen": [             // H-249: approved and applied design changes of earlier studies (docs/24 §4); hints only, never applied
    { "source": { "dataset": "DM", "column": "ETHNIC_OTHER_TEXT" },
      "added": { "form": "DM", "item_group": "DM", "item": "ETHOTH", "label": "Ethnicity, other, specify", "type": "Text" },
      "design_change": "b3:…", "studies": 1 }
  ],
  "evidence": [ { "project_id": "prj_…", "plan_hash": "b3:…" } ]
}
```

- `template_hash` = hash of this document (§0.1). A study pins it in `project.json` (`docs/22` §1.1); each
  mapping taken from it records `{id, entry}` in the plan (§2).
- **`approved_exclusions` and `design_additions_seen` (H-249).** An approved exclusion is a hint, not a
  decision: the triage re-proves the class on 100 % of the rows of each study, and a column that turns out
  `CLINICAL` is never excluded by the template. A design addition seen lets a later study from the same
  source profile ask the designer for the item **before** its study is built; CRUCIBLE never applies it.
- Promotion: `template.promote`, `PROMOTE_TEMPLATE`, `TEMPLATE_PROMOTED` (§1.1). A new version never changes
  a pinned study silently (`docs/24` §4.6).
- Path: `templates\mapping\<profile>\<name>\<version>.json` (§8).

### 11.4 Migrator package manifest (`crucible.migrator_package.v1`, H-223)

The manifest of a package written by `sink_edc_migrator_package` (`package.write`, event
`PACKAGE_WRITTEN`). The package follows the layout documented publicly for the vendor's EDC Migrator: one
UTF-8 CSV per form definition, an events CSV, `queries.csv`, `attributes.csv` and the YAML mapping files
(`docs/23` §5.1, which fixes the folder layout and the checks). **The exact column schemas of the CSV
templates are ⚠️ unverified** (the public pages point to downloadable templates, I16); CRUCIBLE holds them as
a versioned **template schema** in configuration, never hard-coded, and records its hash here. The manifest
is written as `crucible_manifest.json` at the root of the package.

```jsonc
{
  "schema": "crucible.migrator_package.v1",
  "project": "prj_xp-301",
  "run_id": "run_2",                     // XP-301 production run; run_3 is its corrective child (docs/10 §0.3.5)
  "study": "XP-301",
  "identity": "prod",                    // test | prod
  "package": 1,                          // n under runs\<run_id>\package\<identity>\ (§8)
  "contract_hash": "b3:…",
  "plan_hash": "b3:…",
  "policy_hash": "b3:…",                 // Merkle root of the pairs' policy_hash values, in pair byte order (§1.2.1)
  "exec_hash": "b3:…",                   // Merkle root of the included tranches' exec_hash values, in tranche-id byte order
  "signoff2_root": "b3:…",               // Merkle root of the sealed tranche manifests approved at sign-off 2 (§3.5)
  "template_schema": { "version": "…", "hash": "b3:…" },   // declared CSV/YAML column layout (⚠️ I16)
  "files": [
    { "path": "data/VS.csv",            "role": "form_data",  "form": "VS", "rows": 61212, "bytes": 0, "b3": "b3:…" },
    { "path": "data/events.csv",        "role": "events",     "form": null, "rows": 66000, "bytes": 0, "b3": "b3:…" },
    { "path": "data/queries.csv",       "role": "queries",    "form": null, "rows": 9558,  "bytes": 0, "b3": "b3:…" },
    { "path": "data/attributes.csv",    "role": "attributes", "form": null, "rows": 0,     "bytes": 0, "b3": "b3:…" },
    { "path": "mapping/global.yaml",    "role": "mapping",    "form": null, "rows": null,  "bytes": 0, "b3": "b3:…" }
  ],
  "files_root": "b3:…",                  // Merkle root of files[].b3 (plaintext) in path byte order (§1.2.1)
  "counts": {                            // per hierarchy level (illustrative; XP-301 figures in docs/10 §0.3)
    "sites": 48, "subjects": 6000, "event_groups": 0,
    "events": { "occurred": 61212, "did_not_occur": 4788 },
    "forms": 0, "item_groups": 0, "item_values": 0,
    "queries": { "open": 0, "answered": 0, "closed": 0 },
    "attributes": { "ILB": 0, "ILB_REASON": 0, "DMR": 0, "SDV": 0, "FREEZE": 0, "LOCK": 0, "ESIG": 0 }
  },
  "limits": {                            // public limits (docs/23 §5.1, §10)
    "largest_file_bytes": 0,             // vs < 4 GB
    "load_number": 1,                    // vs 7 loads per study (counted from the ledger)
    "cumulative_bytes": 0                // vs 100 GB per study
  },
  "lint": { "utf8": true, "hyphen_minus_only": true, "hierarchy_complete": true, "itemgroup_sequence_present": true,
            "values_in_design": true, "queries_valid": true, "template_schema_valid": true, "deterministic": true },
  "loss_register": "b3:…",               // §11.1
  "audit_archive": "b3:…",               // §11.2
  "keys": "b3:…"                         // digest of the idempotency keys in the package, for the ledger
}
```

- `rows` is a **count**, never a value. The manifest carries no cell values and goes in the evidence; it is
  stored next to the encrypted package files under the data root (§8).
- The package files are PHI: `.age` under the data root. The plaintext hand-over copy goes to the location
  declared by the identity and is written by the broker, the only component that writes data out of the
  data root (§9.1). Who loads it and how the hand-over is confirmed: `docs/23` §5.1.
- **The package is not the load.** The vendor's load operation runs it (`docs/23` §1.2). CRUCIBLE takes
  `final_row_status` from the GATE 5.5 readback and value-level reconciliation (H-230), not from the
  vendor's count reports, which are imported as evidence files by hash.
- A package that fails any `lint` item or exceeds a `limits` item is **not written** (`docs/23` §5.1;
  `LOADER_LIMIT` block class, `docs/24` §2.3).
- How the provenance fields (Source System, Source ID, Source User, Source Type, Source System Created
  Date) reach the Migrator is ⚠️ unverified (I17); the template schema declares where they go.

### 11.5 Portfolio (`crucible.portfolio.v1`, H-232)

The queue, the capacity settings and the waves (`docs/24` §3, §8). **No PHI**: identifiers, states, dates,
counts. Written only by the engine host; changed only through the `portfolio.*` methods (§7.2.1).

```jsonc
{
  "schema": "crucible.portfolio.v1",
  "studies": [
    {
      "project_id": "prj_xp-301",
      "source_profile": "generic_odm",
      "template": "generic_odm/cdash-core@3",
      "priority": 3,
      "wave": "W2",
      "depends_on": [],                   // [{ "project_id", "state" }]
      "target_cutover": "2027-03-15",
      "hold": null,                       // or { "reason": "…" }
      "study_state": "MAPPED",            // last derived value (docs/03 §11.7); the chains are authoritative
      "blocked_from": null
    }
  ],
  "capacity": {                           // keys and defaults: docs/24 §3.2–§3.4
    "max_parallel_runs": 4,
    "cpu_workers": 12,
    "memory_gib": 48,
    "disk_reserve_gib": 200,
    "api_budget_share": "0.5",            // share of the burst limit per 5-minute window; decimal as a string (§0)
    "max_share": "0.5",
    "park_after_minutes": 30,
    "batch_max_studies": 10
  },
  "design_guard": { "max_new_items_per_study": 10 },   // H-249: above it the study is BLOCKED with DESIGN_GAP_TOO_LARGE (docs/23 §3.4)
  "waves": [ { "wave": "W2", "window": { "from": "2027-03-01", "to": "2027-04-15" } } ]
}
```

- **One active run per project** stays the rule; the capacity scheduler decides how many projects run in
  parallel (`docs/01` §6, `docs/24` §3).
- `study_state` here is a cache for the dashboard. The authoritative value is derived from the chains
  (`docs/24` §2.4); `audit verify` checks that they agree.
- Path: `portfolio\portfolio.json` (§8). Changes: `CONFIG_CHANGED` and `STUDY_ENQUEUED` in the `portfolio`
  chain (§1.1).

### 11.6 Contract source `cde.json` (H-226)

The **study design at one casebook version**, as CRUCIBLE's **normalised view** of the vendor's Casebook
Design Export. The vendor's CDE JSON schema is **⚠️ not public in detail** (`docs/23` §3.1, §12): CRUCIBLE
does not copy it. The CDE reader maps the documented subset (`docs/23` §3.2) into the shape below and
**rejects** any construct it does not know. The vendor file is kept unchanged as `cde.vendor.json` next to
it (§8), so the normalisation can be repeated and checked.

```jsonc
{
  "schema": "crucible.cde.v1",
  "study": "XP-301",
  "casebook_version": "1",               // pinned casebook version (string, as the target labels it)
  "cde_hash": "b3:…",                    // hash of cde.vendor.json, the file as received
  "sds_hash": "b3:…",                    // or null
  "event_groups": [                      // in design (schedule) order
    { "name": "WK08", "label": "Week 8", "repeating": false, "max_repeats": null, "order": 5,
      "events": [ { "name": "WK08", "label": "Week 8", "order": 1, "forms": ["VS", "LB"] } ] }
  ],
  "forms": [
    { "name": "VS", "label": "Vital Signs", "repeating": false, "max_repeats": null,
      "item_groups": [
        { "name": "VS", "label": "Vital Signs", "repeating": true, "max_repeats": null, "order": 1,
          "items": [
            { "name": "VSTIM", "label": "Time", "type": "Time", "required": false,
              "length": null, "precision": null, "codelist": null, "unit_codelist": null,
              "unknown_parts": false, "order": 2 },
            { "name": "VSORRES_WEIGHT", "label": "Weight", "type": "UnitCodelist", "required": false,
              "length": null, "precision": { "digits": 4, "scale": 1 }, "codelist": null,
              "unit_codelist": "UNIT_WEIGHT", "unknown_parts": false, "order": 9 }
          ] }
      ] }
  ],
  "codelists": [ { "name": "SEX", "codes": [ { "code": "M", "label": "Male", "order": 1 }, { "code": "F", "label": "Female", "order": 2 } ] } ],
  "unit_codelists": [ { "name": "UNIT_WEIGHT", "units": [ { "code": "KG", "label": "kg", "order": 1 } ] } ],
  "rules": [ { "name": "…", "kind": "Derivation", "reads": [["…"]], "writes": [["…"]] } ]   // from the SDS when supplied (H-229); otherwise []
}
```

- The shape is the `StudyDesign` structure of `docs/05` §1.6.2 serialised in JCS (the **canonical CDE**),
  with `capabilities` left out (they are declared by the sink, `docs/05` §1.6.6). `docs/05` §1.6 is the
  normative definition of each field; this section only fixes the file.
- **`contract_hash`** = `BLAKE3(canonical CDE ‖ SDS hash or empty ‖ api_version)`, per identity
  (`docs/05` §1.0, §1.6.1; `docs/23` §3.1). A new casebook version is `CONTRACT_DRIFT`.
- `type` uses CRUCIBLE's names for the item types of the public "Setting Data by Item Type" rules
  (`docs/23` §4); the mapping from the vendor's type names is part of the reader and is ⚠️ unverified
  until the spike (I18, `docs/23` §12).
- The new schema name `crucible.cde.v1` is the version tag of this normalised file; the vendor file
  carries no CRUCIBLE schema tag.
- **The design is never changed silently or by CRUCIBLE itself** (H-226, narrowed by H-249): `cde.json` is
  read only, and no data method writes to the target design. A new casebook version arrives only through an
  approved design change applied by a design sink (§11.7, `docs/23` §3.6); CRUCIBLE then reads the new
  export as a new `cde.json` and re-baselines.
- Path: `runs\<run_id>\contract\<identity>\cde.json` (§8). V_vault ships its design in this same shape
  (`docs/25` §2).

### 11.7 Design change (`crucible.design_change.v1`, H-249)

A **proposal to add items** (or a new form for a whole source dataset, or new codes to a codelist) to the
study design, with the evidence that no existing item can carry the data, the review decision on each
item and the result of its application (`docs/23` §3.3–§3.6). One document per source dataset. It carries
**no cell values**: only addresses, counts, digests and the proposed design properties. Example: XP-301,
`DM.ETHNIC_OTHER_TEXT` → new item `ETHOTH` (`docs/10` §0.3.1); numbers that depend on the generated data
are marked as coming from the C_massive `EXPECTED.json` (`docs/25` §5).

```jsonc
{
  "schema": "crucible.design_change.v1",
  "change_id": "DC-C-01",                // DC-<set or study>-<nn>, the project's counter (H-254)
  "project_id": "prj_xp-301",
  "study": "XP-301",
  "kind": "new_items",                   // new_items | new_form | codelist_extension
  "source_dataset": "DM",
  "base": {                              // the design the proposal was made against
    "casebook_version": "1",
    "contract_hash": "b3:…",             // per identity; test and prod must agree (docs/23 §3.1)
    "cde_hash": "b3:…"
  },
  "items": [
    {
      "position": 1,                     // from 1, no gaps; reviewed one by one in this order
      "source": { "dataset": "DM", "column": "ETHNIC_OTHER_TEXT" },
      "triage": {                        // docs/03 §2.4; checks run on 100 % of the rows
        "class": "CLINICAL",
        "checks": { "EMPTY": false, "REDUNDANT": false, "TECHNICAL": false },
        "reclassified_by_person": false, // true only if a person moved it towards CLINICAL
        "rows_checked": 6000,
        "proof_hash": "b3:…"
      },
      "observed": {                      // counts only, no values
        "non_empty": 214,                // XP-301 (docs/10 §0.3.1)
        "distinct": 0,                   // (from C_massive EXPECTED.json)
        "max_length": 0,                 // (from C_massive EXPECTED.json)
        "closed_set": false,
        "subjects": 214, "sites": 0,     // sites: (from C_massive EXPECTED.json)
        "content_digest": "b3:…"
      },
      "search": {                        // exhaustive search (docs/23 §3.4 step 1)
        "items_scored": 75,              // every item of every form of the base design
        "transformations_tried": ["map_enum", "concat", "to_json"],   // closed vocabulary, docs/21
        "top5": [                        // the five closest items and why each was rejected
          { "form": "DM", "item_group": "DM", "item": "ETHNIC", "score_bp": 0, "rejected_because": "codelist" },   // scores: (from C_massive EXPECTED.json)
          { "form": "DM", "item_group": "DM", "item": "RACE", "score_bp": 0, "rejected_because": "codelist" },
          { "form": "MH", "item_group": "MH", "item": "MHTERM", "score_bp": 0, "rejected_because": "form" },
          { "form": "AE", "item_group": "AE", "item": "AETERM", "score_bp": 0, "rejected_because": "form" },
          { "form": "CM", "item_group": "CM", "item": "CMTRT", "score_bp": 0, "rejected_because": "form" }
        ],                               // rejected_because: hard_gate | score_below_min | codelist | length | form | cardinality
        "evidence_hash": "b3:…"
      },
      "proposed": {
        "placement": { "form": "DM", "item_group": "DM", "new_form": false },
        "item": "ETHOTH",                // design naming convention and CDASH; checked against every existing name
        "name_collision": false,
        "label": "Ethnicity, other, specify",
        "type": "Text",                  // docs/23 §4 item types
        "length": 0,                     // from the observed values: (from C_massive EXPECTED.json)
        "precision": null,
        "codelist": null,                // only for a closed set: { "name", "cdisc_ct": "C…" | null, "codes": [...] }
        "unit_codelist": null,
        "required": false,               // always false
        "rules": []                      // always empty: rules and edit checks belong to the designer
      },
      "review": [                        // one entry per decision on this item (DESIGN_CHANGE_APPROVED)
        { "decision": "APPROVED",        // APPROVED | EDITED | REJECTED
          "actor": { "sid": "S-1-5-21-…", "name": "DOM\\asanz" },   // Supervisor; never the proposer
          "edited": null,                // for EDITED: the changed properties
          "destination": null,           // for REJECTED: { "item": … } or "SPONSOR_DECLINED"
          "event": "evt_project-311" }
      ]
    }
  ],
  "proposed_by": { "sid": "S-1-5-21-…", "name": "DOM\\jbolado", "event": "evt_project-305" },   // Operator
  "external_signoffs": [                 // required before export; ATTACH_SIGNOFF (H-202)
    { "reference": "DM-XP301-04-DC1", "role": "sponsor_data_owner", "document_hash": "b3:…" }
  ],
  "design_sink": "design_change_spec",   // design_change_spec | design_sink_internal | vaultsim (docs/03 §14.2b)
  "applied": {                           // null until DESIGN_CHANGE_APPLIED
    "casebook_version": "2",
    "contract_hash": "b3:…",             // of the new design snapshot
    "verification": {
      "result": "EXACT",                 // EXACT | MISMATCH
      "added": ["DM/DM/ETHOTH"],         // exactly the approved additions with the approved properties
      "missing": [], "unexpected": [], "altered": []
    },
    "event": "evt_project-330"
  }
}
```

- **Actors in the document.** Unlike other artifacts, a design change names the actors of the proposal and
  of each review decision, because the segregation (proposer ≠ approver) is part of what is reviewed by the
  sponsor. The values are copied from the events, which stay authoritative (D2); `audit verify` checks that
  they agree.
- **Per item, never batched.** Each item has its own `DESIGN_CHANGE_APPROVED` event with re-authentication
  (`docs/03` §12.3). A change is complete when every item is `APPROVED`, `EDITED` or `REJECTED` with a
  destination, and the sponsor's sign-off is attached.
- **`kind = new_form`.** A whole source dataset with no target form (for example `QS` in A_control,
  `docs/25` §3) gives one new form with one item group; `placement.new_form = true`, and the form's name,
  label, repeating flag and the events that hold it are proposed in a `form` object next to `items`.
- **`kind = codelist_extension`.** For a source codelist value with no code (`CODELIST_CODE_UNKNOWN`) and no
  existing code with the same meaning; each item is a new code (`code`, `label`, `cdisc_ct`) of an existing
  codelist. It replaces `value_set_extension` for the EDC sinks.
- **Verification.** `design_change.verify` compares the new design snapshot with `base` plus the approved
  items. Any missing, unexpected or altered element is `MISMATCH`: nothing is re-baselined and the study is
  `BLOCKED` until the designer fixes the design.
- Path: `projects\<project_id>\design_change\<change_id>.json` (§8). Not encrypted: it carries no values.
  The close act binds its hash (§3.6).

### 11.8 Lineage closure (`crucible.lineage.v1`, H-251)

The two lineage closures of `docs/04` §4.9 (B ↔ A, before the load) and §5.13 (A → B → V, after the
readback) each write one manifest and a set of per-cell **lineage records**. The root of each closure is
the Merkle root (§1.2) over its records in key order. The engine and `verifier-py` compute the root
independently; they must be equal.

**Lineage record** (one per cell; Parquet columns, keyed digests only, no values):

```jsonc
{
  "b_cell": { "object": "LB", "key_hash": "b3:…", "item": "LBORRES" },      // null for an A cell with no B cell
  "a_cells": [ { "dataset": "LBLOC", "key_hash": "b3:…", "column": "LBORRES" } ],  // ≥ 1 for a B cell
  "rule": "R-LB-007",                // plan rule or operation that produced the B cell (docs/21); policy or intervention id when it applies
  "b_digest": "b3:…",                // keyed digest of the B value re-derived from the RAW of A with the signed plan
  "outcome": "CONSUMED",             // A side: CONSUMED | NO_INFORMATION | SPONSOR_DECLINED (docs/03 §2.3, §2.5)
  "proof": "b3:…",                   // NO_INFORMATION: triage proof_hash; SPONSOR_DECLINED: sign-off event id; else null
  "v_key": "XP301-001-0001/SCR/LB/1/LB/1/LBORRES",   // abv only: structural key in V (docs/23 §2.1)
  "v_digest": "b3:…",                // abv only: keyed digest of readback_normalize(value read from V)
  "v_class": "EQUAL"                 // abv only: EQUAL | RULE_EFFECT (with rule id); anything else blocks the close
}
```

**Manifest:**

```jsonc
{
  "schema": "crucible.lineage.v1",
  "project_id": "prj_xp-301",
  "run_id": "run_2",
  "closure": "ab",                   // ab (docs/04 §4.9) | abv (docs/04 §5.13)
  "plan_hash": "b3:…",
  "contract_hash": "b3:…",
  "readback": null,                  // abv: hashes of the readback files (docs/23 §8.3)
  "cells": { "a": 0, "b": 0, "v": 0 },              // every cell, never sampled
  "outcomes": { "CONSUMED": 0, "NO_INFORMATION": 0, "SPONSOR_DECLINED": 0 },
  "v_classes": { "EQUAL": 0, "RULE_EFFECT": 0 },     // abv only
  "unexplained": 0,                  // must be 0
  "root_engine": "b3:…",
  "root_verifier_py": "b3:…",        // must equal root_engine when verifier-py ran; null until then (W0)
  "root": "b3:…"                     // lineage_root_ab or lineage_root_abv
}
```

- **Shadow columns are excluded** from the B cells (`docs/04` §3.3); they are lineage, not data.
- **Values never appear.** Digests are keyed, as the content digests of the tranche manifest (§3.1); the
  records are encrypted at rest like other run artifacts.
- `lineage_root_ab` is part of what sign-off 2 signs (`APPROVAL_SIGNED` of `approve.gate4` carries it).
  `lineage_root_abv` is required by the close act (§3.6). A reload by a child run recomputes the `abv`
  closure over the reference-run state (`docs/22` §6.3).
- Path: `runs\<run_id>\lineage\<closure>\` (§8).


## 12. Target stream (`vaultsim.stream.v1`, L1)

CRUCIBLE's own stream format between the engine host and the target test double (`vaultsim`,
`docs/25` §2.9). It is **not** a Vault API shape and never claims to be one. It carries either
one load package (`kind: "package"`: the package files `data/*.csv` plus the optional
`crucible_manifest.json`) or one study-data extract (`kind: "extract"`: `<FORM>.csv` per form,
`events.csv`, `queries.csv`, `attributes.csv`, `audit_export.csv`). In this mode `vaultsim`
never reads a package from nor writes an extract to disk: the stream is read, every hash is
checked, and only then is the load applied or the extract returned (L1, `ROADMAP_TO_PRODUCTION.md`
§3).

### 12.1 Framing

The stream is a sequence of byte frames with LF (`0x0A`) line endings, UTF-8, no BOM:

1. **Manifest line** — one JSON object on a single line, terminated by LF:

   ```json
   {"schema":"vaultsim.stream.v1","kind":"package","files":[{"name":"crucible_manifest.json","bytes":123,"sha256":"<64 lowercase hex>"},{"name":"data/DM.csv","bytes":456,"sha256":"<64 lowercase hex>"}]}
   ```

   Keys are fixed: `schema`, `kind` (`"package"` or `"extract"`) and `files`; every entry has
   `name`, `bytes` (exact payload length) and `sha256` (lowercase hex SHA-256 of those bytes).
   `files` is the exact set of frames, in stream order.
2. **One frame per manifest entry**, in order:
   * header line: `@@vaultsim.stream.v1 file <name> bytes=<N> sha256=<hex>` followed by LF;
   * exactly `<N>` bytes of the file content (CSV in UTF-8, LF line endings);
   * footer line: `@@vaultsim.stream.v1 end <name>` followed by LF.
3. **End line**: `@@vaultsim.stream.v1 eof` followed by LF, then the end of the stream.

File names are relative, forward-slash separated, limited to `[A-Za-z0-9][A-Za-z0-9._/-]*`, with
no leading `/`, no empty component, no `.` or `..` component and no duplicates. For the
`package` kind, allowed names are `crucible_manifest.json` (optional) and `data/<name>.csv`
(including `data/events.csv`, `data/queries.csv`, `data/attributes.csv`); anything else is
refused. The manifest and each frame header/footer must agree; a payload whose SHA-256 differs,
a truncated stream, a wrong `kind` or trailing bytes is refused as a whole. The package hash
recorded in `load_log` is computed exactly as in the file mode: SHA-256 over the sorted
`data/*.csv` entries as `data/<name>\n<sha256>\n`.

### 12.2 Command line (`vaultsim`)

```text
python -m vaultsim load --stdin --db <vault.db> [--rules on|off] [--inject <file>] [--migration <id>]
python -m vaultsim extract <db> --stdout
```

- `load --stdin` reads one `kind: "package"` stream from standard input and prints on standard
  output the same JSON as the file mode (`load_no`, `package_hash`, `counts`, `rule_effects`).
  Exit code `0` = loaded; `2` = stream or package refused, nothing loaded (transaction rolled
  back), message on stderr beginning `package refused:`. The optional `crucible_manifest.json`
  frame gives `study` and `migration_id` with the same effect as in the file mode.
- `extract <db> --stdout` writes one `kind: "extract"` stream to standard output and nothing
  else; exit code `0` = extracted, `2` = vault or argument error. Files and bytes are identical
  to the file mode of the same vault.
- The file-based forms `load-package <pkg> --db <db>` and `extract <db> --out <dir>` remain for
  compatibility and are marked `[legacy]` in `--help`.

### 12.3 Loopback HTTP (`vaultsim serve`, 127.0.0.1 only)

`vaultsim/http_api.py` exposes the same streams on the loopback test double (requires the
session from `POST /api/{v}/auth` in `Authorization: <sessionId>`):

| Method and path | Request / response |
| --- | --- |
| `POST /api/{v}/vaultsim/load?rules=on\|off&migration=<id>` | `Content-Type: application/vnd.vaultsim.stream.v1`; body = one `package` stream (at most 60 MiB, `MAX_BODY`). `200` with `{"responseStatus":"SUCCESS","load_no":…,"package_hash":…,"counts":…,"rule_effects":…}`; `400` `INVALID_STREAM` or `PACKAGE_REJECTED` (nothing loaded); `415` `UNSUPPORTED_MEDIA_TYPE` |
| `GET /api/{v}/vaultsim/extract` | `200` with `Content-Type: application/vnd.vaultsim.stream.v1` and one `extract` stream as body |

Other statuses: `401 INVALID_SESSION_ID` without a session, `413 BODY_TOO_LARGE` over the body
limit. These two paths are vaultsim's own extension, not endpoints of the Vault API.

### 12.4 Engine-side use

The engine host is expected to serialise a package into one `package` stream (adding its files
in a fixed order: `crucible_manifest.json` when the package has one, then `data/*.csv` sorted by
name), pipe it to `vaultsim load --stdin`, and read the extract stream from
`vaultsim extract <db> --stdout`; it must not leave package CSVs or extract CSVs in clear on
disk. The exact integration contract (command, format, exit codes) is recorded in
`COORDINATION.md` (block-23 session, L1 vaultsim side).
