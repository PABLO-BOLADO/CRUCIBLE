# 18 — Glossary

> **Changes of the second and third rounds (H-98 and `docs/19` §7).** Three errata are corrected (the chain
> roots are ordered by **chain name**, not by `worker_id`; the targeted re-plan invalidates **tranches**, not
> blocks; the list of "three barriers" is the one in `docs/08` §6.1) and the new vocabulary is added: project
> and run, `pending_decision`, amendment, hold versus quarantine, dry run, `v_lookup`, ledger, close act,
> named pipe, run account, anchored root and Auditor 1 commitment, among others. The names of enums,
> capabilities and events are those of `docs/03` and `docs/20` §1.1; if this glossary and those documents
> differ, they prevail.
>
> **Changes of the fourth round (`docs/19` §11).** New terms: engine host, idempotency domain, reference
> run, *not_resent*, delta load, cutover, go/no-go, source freeze and fingerprint, hypercare, external
> sign-off, ledger segment, `SUPERSEDED`, Record Migration Mode, No Triggers, purge hold and validation
> package. Entries changed by round 4 carry their origin note. The run account, SPC and the statistical
> discriminator are gone (H-174, H-210e).
>
> **Changes of the fifth round (`docs/19` §12).** The target is Vault EDC casebook data (H-222) and CRUCIBLE
> becomes a migration factory (H-232). New section **Vault EDC and portfolio terms** at the end: casebook
> model, study design contract, source profiles and mapping templates, loss and exclusion register, audit
> archive, rule effects, sinks, portfolio, the reference case XP-301 and the four test sets. Examples now use
> study XP-301 (`docs/10` §0.3); the earlier example tables are retired.

---

## A · B · V

**A** — The original source: the study's legacy database. It is only read, never modified. It is read
**once per extract** to create the extract.
**B** — The intermediate database. It has **the shape of the destination** (the casebook hierarchy and items of
the study design for Vault EDC; objects and fields for other destinations) but lives locally, in immutable Parquet per tranche (`docs/20` §10). It is where things are verified
before touching the destination.
**V** — The real destination: **Vault EDC** casebooks (H-222); Vault objects through the secondary sink. In the generic case, any system with a contract. It is read
read-only (contract, sample and exhaustive searches) in GATE 2 and 4; it is written only in GATE 4.5
(rehearsal, in the test identity) and GATE 5 (production), plus the deletions of `reset-test` (test identity
only) and `purge-dest` (H-211).

---

## Project and run (`docs/22`)

**Project** — One complete migration from A to V, with what survives between attempts: the key K, the
idempotency domain, the destination identities, the accepted contracts, the rulepacks, the extracts, the
ledger and the close act. States (`project_state`): `OPEN` · `CLOSED`. A closed project returns to `OPEN`
only through `PROJECT_REOPENED` (H-176).

**Idempotency domain** (`idempotency_domain`) — Study × target vault, recorded in `project.json`. The
idempotency key `K_idem` belongs to the domain, not to the project: a later project or wave of the same
domain **imports** it from escrow, so it upserts the same records instead of duplicating them. K cannot be
rotated (H-175).

**Run** — One effective plan applied to one extract: a fixed extract, a plan (with its amendments and
re-plans) and the execution of GATE 2 to 5.5 with their sign-offs. It is pinned to the engine version that
created it (`engine_version`; another, incompatible version gives exit code 9). States (`run_state`):
`ACTIVE` · `ABANDONED` · `CLOSED` · `SUPERSEDED` (H-180). A run that wrote to production cannot be abandoned.

**`SUPERSEDED`** — Terminal `run_state` of a run that wrote to production with discrepancies, reached when
a child run's GATE 5.5 covers all of its keys with discrepancies. Event `RUN_SUPERSEDED`. Before it, such a run
could never end: `CLOSED` needs a clean GATE 5.5 and `ABANDONED` is forbidden after a production write
(H-180).

**Child run** — A new run with `--parent-run`, for a **corrective reload**. What the parent loaded is
already closed evidence. The child **carries** the parent's interventions and `ROWS_REVIEWED` decisions with
the `CARRIED_FORWARD` / `STALE_EVIDENCE` verdicts (H-182).

**Reference run** — For each (pair, key), the **last run that wrote it** according to the ledger. The close
act takes each key's `final_row_status` from its reference run; the newest `CLOSED` run is used only for keys
not in the ledger (H-181).

**Ledger** (of the project) — The cumulative record of **everything CRUCIBLE has written in each identity
of V**, run after run, without values. GATE 5.5 closes against it. Not to be confused with the
`crucible-ledger` crate, which holds the audit chains and signatures (`docs/01` §2). Stored as **ledger
segments** under `project/ledger/<identity>/` (H-201); the column `parent_run` is renamed
`previous_writer_run`.

**Ledger segment** — One append-only file `project/ledger/<identity>/seg-<n>.parquet.age` per
`DEST_RESPONSE` batch, hash-chained to the previous segment and listed in `manifest.json`. Segments are
compacted into one version at GATE 5.5, `purge-dest` and `reset-test`. This replaces rewriting the whole
ledger on every response, which was O(n²) (H-201).

**`reset-test`** — Deletes from the sandbox what the `test` ledger says CRUCIBLE wrote, to rehearse again from
scratch. Capability `PURGE_TEST`. Each re-rehearsal in a run starts with a scoped `reset-test --run` of that
run's own earlier test writes (H-185).

**Ledger reset** — `crucible ledger reset --identity test --reason sandbox-refresh` (event `LEDGER_RESET`),
with a `remote_id` re-check. After a sandbox refresh from production the `test` ledger is stale, because the
refresh copies configuration but not users and changes record IDs (H-220).

**Re-extraction** — Reading A again. Always **complete** (an interruption discards the partial extract,
`EXTRACT_ABORTED`) and **project-scoped**: `crucible extract --project <p> --config <cfg> [--previous
<extract_hash>]`; there is no separate `reextract` verb (H-177). A run on the new extract is always a
**new run**. Interventions are redirected by `key_hash`; the extract diff is per key (`ADDED`, `REMOVED`,
`CHANGED`, `UNCHANGED`), and removals are listed as "in V, absent from A" (`docs/22` §4).

**Impact matrix** — What each change invalidates depending on the moment (before or after each sign-off).
The config is split into `[semantics]`, which enters the plan, and `[runtime]`, which does not (`docs/22`
§5). The source declaration belongs to the extract, not to `[semantics]` (H-196).

**Close act** — The artifact that closes the project (`crucible.close_act.v1`): final state of each row
(`final_row_status`), purge hold and list of what is retained. It requires the two `APPROVE_CLOSE` signatures
(Supervisor **and** Release); the second emits `PROJECT_CLOSED`. Once both exist the act is **immutable**: a
later problem is handled by `PROJECT_REOPENED`, a corrective child run and a new act with `sequence: 2` and
`supersedes: <hash of act 1>`, signed again by both; the original act stays valid as a historical record
(H-176). It carries `external_signoffs[]` (H-202).

**`final_row_status`** — Final state of each row of A after the load: `LOADED_CREATED` · `LOADED_UPDATED` ·
`LOADED_UNCHANGED` (H-213) · `HELD` · `DEST_REJECTED` · `NOT_SENT` · `NOT_MAPPED` (H-193) · `ARCHIVED_ONLY`
(H-228; only `SPONSOR_DECLINED` data since H-249) (`docs/03` §6.3).
The sum **per pair** gives its rows (H-193).

**Correction window (now a purge hold, H-176)** — Days after the act during which nothing with PHI is
purged. It no longer allows withdrawing a signature: once both signatures exist, the act is immutable and a
correction goes through `PROJECT_REOPENED`. Reopening after the hold is allowed only if the extract was
retained; otherwise the new act declares what can no longer be verified.

**Delta load** — A run created with `run new --scope delta`: it sends only the `ADDED` and `CHANGED` keys
of the extract diff; `UNCHANGED` keys count as *not_resent*; `REMOVED` keys follow `docs/22` §4.4. Snapshot
semantics do not change. It is Veeva's own practice: bulk load early, delta at cutover (H-186).

***not_resent*** — Third term of the load invariant `|B rows| = sent + held + not_resent`: a key already in
the ledger with the same `b_row_digest`, which a child run or a delta load does not send again (H-181).

**Cutover** — The switch from the legacy system to V in production: legacy freeze, final extract, delta
load, go/no-go, load window, rollback criteria and communications log. Runbook and screen in `docs/22` §9
(H-189).

**Go/no-go** — The recorded cutover decision: checklist and decision by Release, after sign-off 2 (event
`GO_NO_GO_RECORDED`, artifact `crucible.cutover.v1`, capability `APPROVE_CUTOVER`). It shows the load window
against the measured throughput and API time and the calendar check (H-189, H-208). It is not a gate.

**Source freeze** — The legacy freeze declared in the extract manifest as **`source_freeze_ref`** (who, when,
reference) (H-187).

**Source fingerprint** — A cheap fingerprint of A (row counts per table and, where the source allows, a max
update stamp or a checksum query) that GATE 5.1 re-checks through the read-only method `source.fingerprint`
(event `SOURCE_FINGERPRINT_CHECKED`). A mismatch stops the load with `EXTRACT_MISMATCH` and points to a new
extract plus a delta run (H-187).

**Hypercare** — The period after go-live, during the purge hold, in which issues raised by users are traced
(issue → `remote_id` → triage → child run) on the Hypercare screen (H-209). Corrective reloads in it are
protected by `DEST_MODIFIED_SINCE_LOAD` (H-188).

**External sign-off** (`external_signoffs[]`) — A sign-off by someone who is **not** a tool role (QA, the
clinical data owner, the business UAT): reference, role and hash of the attached document, recorded in the
sign-off 2 evidence and in the close act. Event `EXTERNAL_SIGNOFF_ATTACHED`, capability `ATTACH_SIGNOFF`
(Supervisor or Release) (H-202, H-209).

**Validation package** — `crucible evidence export --profile validation`: IQ, OQ and PQ evidence, the
URS→FS→test traceability matrix with requirement IDs `REQ-<area>-<n>` (`docs/16` §7), and migration plan and
report templates (`docs/15` §8, H-202).

---

## Protocol terms

**Gate** — A quality gate. If it is not met, the process **does not move forward**. There are 9: GATE 0
(preflight; project-level before the first extract, run-level at `run start`, H-178), GATE 1 (extract, index
and profile), GATE 2 (mapping and sign-off 1), GATE 3 (transformation + Auditor 1), GATE 3.2 (blind Auditor 2;
the statistical discriminator was removed, H-210e), GATE 4 (reconciliation), GATE 4.5 (rehearsal and
sign-off 2), GATE 5 (load), GATE 5.5 (readback).

**Disposition** — Three distinct enums (`docs/03` §2): the **column disposition** (what the plan decides
for a column of A: `mapped`, `split`, `dropped`, …), the **A cell disposition** (`a_cell_disposition`:
`consumed`, `dropped`, `deferred`, `quarantined`, `rejected`, `exploded_empty`, `pending_decision`; a 4-bit
partition per cell, < 150 MB at 10⁹ cells) and the **B cell origin** (`b_cell_origin`: `derived`,
`constant`, `split_part`, `exploded`, `reference`).

**`pending_decision`** — Disposition of the cells of a T5 row **while nobody has decided**. A T5 row does not
become `rejected` automatically: only by an explicit decision, which can be taken in batch
(`crucible review-rows`, one `ROWS_REVIEWED` event). Sign-off 2 is not signed with pending rows
(`reason_code = PENDING_DECISION`). Child rows of a pending parent wait for the parent's decision and need
none of their own (H-183).

**Cascade inheritance** — Child rows inherit the parent's disposition automatically: `rejected` /
`quarantined` with reason codes `PARENT_REJECTED` / `PARENT_QUARANTINED`. They do not count toward
`manual_review_count`; sign-off 2 lists them grouped by parent (H-183).

**Tranche** — The rows of **one block of one source object, towards one destination object**, that share a
**risk profile**: `<destination>/<source>/<block>/<profile>`, e.g. `LB/LBLOC/bP/T5` (shortened to
`DM/b1/T3` when there is no union; examples use study XP-301, H-222). T1 = clean, T5 = uninsertable. The assignment comes from the GATE 2
**dry run** and GATE 3 re-verifies it. It is the unit of work of the Kanban and the unit of file of B.

**Block** — A physical partition of the extract of a source object, of exactly `rows_per_block` rows (the
last one may be smaller), numbered in base-36 (`b0` … `bZ`, `b10`, …). It contains several tranches. It is
**sealed** when all of its tranches have the verdict of both auditors; GATE 4 works on sealed blocks. It is
also the unit of load.

**Tranche profile** — The predicate that assigns each row to T1–T5. Strict precedence T5 > T4 > T3 > T2 > T1.
T6 (multiplexed) is an orthogonal per-row flag, with no tranche of its own. Mechanical T4/T5 boundary: **T5**
if any mapped field's final value is `ERROR`, breaks a hard contract constraint or has an unresolved
reference; **T4** if it breaks only a rulepack soft rule (a range) (H-192).

**T3 (resolved ambiguity)** — A row with a format ambiguity (`dmy`/`mdy`) **covered by an approved policy**.
It does not count toward `manual_review_count`. The same ambiguity **without** a policy is T5 and does count.
(Before, T3 and T5 had the same condition and T3 was unreachable.)

**Ambiguous without effect** — A date with day = month ≤ 12 (`05/05/1979`): both readings give the same
result. It does not count in the ambiguity census nor in the queue.

**Tens threshold** — `manual_review_count` (`docs/04` §8.3) ≤ `max_manual_review_records` (50): the T5 rows
that require an individual decision. It is **predicted** in GATE 2 (dry run) and **observed** in GATE 3.2,
without counting the rows touched by interventions or inherited by cascade (H-183); they must match. If it
exceeds the threshold, the problem is in the **plan**, not in the data, and the process goes back to GATE 2.

**Dry run** — GATE 2 runs the compiled plan **in counting mode over the whole extract**, without writing B.
It gives the predicted `manual_review_count` and the profile assignment, and it stores a per-row bitmap
`(category, pattern_id)`, so deciding a policy only recomputes its pattern. Not to be confused with the
**GATE 4.5 rehearsal**, which does write, in the sandbox.

**Rehearsal** — GATE 4.5: the load into the test identity, with readback. The coordinator job re-runs GATE
3–4.5 automatically for re-queued tranches; an optional **full rehearsal** (`k = 1`) reports measured
records per hour as the production ETA (H-185).

**Exact coverage** — A count (not an estimate) of the cells the plan transforms without intervention,
computed by applying the rulepack to **each distinct value with its count** (`docs/04` §8.2). The accounting
invariant of **all** cells is the coverage matrix (`docs/04` §7.1).

**Bidirectional coverage matrix** — The central guarantee. It proves two things at once: **A→B** (nothing
from the source is lost: `a_cell_disposition` partition) and **B→A** (nothing in B appears without an
explained origin: `b_cell_origin` partition, with constants, `split` parts and `explode` rows).

**Multiplexer** — When one row of A produces N rows in B (operation `explode`, e.g. a field with a list).
Each row of B is identified by its origin, `<destination>#<source>:<row of A>.<index>`
(`CM#CM:4471.2`), with no global counter, so that blocks are processed in parallel.

**RAW layer / INTERP layer** — The two canonical cell encodings (`docs/02`, D15). RAW: what was in A,
lossless and independent of the rulepack. INTERP (the interpreted layer): what it means in B (NULL, empty,
destination types). `SENTINEL` is an **intermediate** kind: by default `null_map` turns it into NULL and it
does not reach B.

**Sign-off 1 and sign-off 2** — The two human touchpoints: sign-off 1 approves the plan at the close of
GATE 2 (Supervisor, `APPROVE_GATE2`); sign-off 2 approves the load after the GATE 4.5 rehearsal (Release,
`APPROVE_GATE4`). Each requires its `EVIDENCE_ACKNOWLEDGED` events and shows the chain root for anchoring.
Sign-off 2 signs the Merkle root of the exact set of sealed tranche manifests; GATE 5.1 only checks that each
tranche manifest belongs to that signed set (H-210a). It requires 0 patterns `OPEN` (H-192).

**Amendment** — A group of **policies decided in GATE 3** (artifact `crucible.amendment.v1`, events
`AMENDMENT_PROPOSED` and `AMENDMENT_APPLIED`). Since round 4 the amendment has **no separate signature**:
`amend apply` is mechanical and sign-off 2 shows it item by item; `AMENDMENT_APPROVED` was removed (H-210b).
The `policy_hash` is **per** table→object **pair**, so only the pattern's tranches are re-queued. Before,
each policy required its own sign-off and the run had no way out.

**Per-pair `policy_hash`** — The hash of the policies of one table→object pair. A new policy changes the one
of its pair, not that of the whole plan. Ledger rows carry it (H-196).

**`exec_hash`** — Hash of the interventions that affect a tranche, recorded in its manifest together with
the `plan_hash`. An intervention changes only its tranche's `exec_hash` and re-queues it.

---

## Lineage and verification terms

**Witness** — The intermediate value stored to be able to prove that a computation was done right, without
storing the final value.

**Digest** — The hash of a canonicalized value. **Keyed**, not plain: a plain digest of a low-entropy value
(`"yes"`/`"no"`, a date) is reversed by enumeration in seconds.

**Canonical cell** — The deterministic, byte-for-byte encoding of a value before hashing it: **type prefix
(1 byte) + payload**. RAW layer `0x10`–`0x19`, INTERP layer `0x00`–`0x0B`. Without it, two implementations
cannot agree and all auditability is decorative. Normative in `docs/02` Part A. In Parquet, each column
carries the canonical bytes in a `BINARY` column (`crucible.parquet_layout.v1`, `docs/20` §10), encrypted as
one age stream per row group, indexed in the layout (H-200).

**NFC** — Unicode normalization. Applied **only in the INTERP layer**, before hashing, and its version is
recorded in the manifest. There, NFD and NFC of the same text give the same digest; in the RAW layer, they
do not.

**JCS** — JSON Canonicalization Scheme (RFC 8785). Implemented in-house (~80 lines) so that a signed
manifest can be verified without depending on a library. Integers up to 2⁵³ − 1; larger ones go as strings.

**Merkle** — A hash tree that proves a set of artifacts is the same without comparing them one by one. Also
in-house; its exact construction is in the normative annex `docs/20` §1.2.

**Fragmented hash chain** — Instead of a single sequential chain (incompatible with parallel execution),
**each chain writer has its own chain** (`coord`, `broker`, `w00`, `w01`, …), and a Merkle of the roots
**ordered by chain name** seals the set (`docs/01` §6.1). Each event also carries `caused_by` to preserve
causality. (Before, this glossary said "by `worker_id`".)

**Torn tail** — The last line of a chain cut by a power-off. It is moved aside to `.torn` and
`CHAIN_TAIL_TORN` is recorded; it is never silently rewritten.

**Anchored root** (external anchor) — At each sign-off, at the close act and at each backup (H-197), the UI
shows the **root of the audit chain** at that moment (64 hex characters and a 12-character short code) and the
signer **writes it down outside the machine** (paper record, email to quality, RFC 3161 timestamp). Event
`CHAIN_ANCHORED`. Without an anchor, whoever controls the machine could truncate or redo the chain without
anyone noticing.

**`EVIDENCE_ACKNOWLEDGED`** — An event recording that a human confirmed an evidence item (a date, a sign-off
2 block), with the hash **of the canonical datum** shown to them, not of what was painted. The engine requires
all of a sign-off's events before accepting the signature, also through the CLI.

**Manifest** — The signed file that declares hashes, counts and schema version of an artifact. Verifying it
is what `crucible audit verify` does. The **re-baseline manifest** (`crucible.rebaseline.v1`) binds an
already done tranche to a new `plan_hash` when it is proven by digest that its output does not change; it is
evidence shown at sign-off 2, out of the load path (H-210a).

**Signature** — Ed25519 over the manifest with JCS. Verification with `verify_strict` (rejects malleable
signatures). In the MVP **the tool** signs, not the person (`docs/14` §1.3); even so, the actions in the
"reauth" column of `docs/03` §12 require re-authentication verified by the host (H-198), and the signature
screen shows a fixed text with the account, the role, the hash and the time.

---

## Addressing terms

**Cell address (A1)** — How a human cites a cell: `LB!C301877`. Column in bijective base-26 letters
(1-based), row = `row_ordinal + 1`. **No block**, so that citations survive changes of `rows_per_block`. The
row is that of the sorted extract; the UI shows the physical position in the original file next to it.

**`CellAddr`** — The machine address: `{object: u16, row: u64, col: u16}`. 12 bytes. **It is never stored: it
is derived.** It is what goes into the digests.

**`row_ordinal`** — The index of the row within its object in the extract, 0-based. Deterministic by the
total order: declared key, or the full RAW row, or `read_seq` on a tie (`docs/04` §1.0.2).

**Natural key** — The business identifier of a row (`USUBJID`, `VISITNUM`, `LBSEQ`). An auditor searches
by natural key, not by ordinal. It is indexed in `cellindex/keymap/` **only by keyed `key_hash`**, without the
text (so that the index does not leak PHI).

**`extract_hash`** — The identifier of the extract. **An address is only valid within its extract**: if A is
re-extracted, the same address may point to another row, and the system rejects it with an explicit message.

**Shadow column** — The `__src_*` columns that B carries next to the real ones, so as never to lose the
origin: `__src_object`, `__src_row` and `__src_idx` identify the row of A, and `__src_<letter>` holds the RAW
value of each consumed column (`__src_C = "03/04/1987"`). The origin of each **cell** is given by the plan,
not by a column. They are never sent to the destination.

**Short form of a hash** — In the UI, `b3:` + the first 12 hex characters + `…`; a click copies the 64. It is
the same format as the anchor's short code.

---

## Mapping and transformation terms

**`TargetContract`** — The machine-readable description of the destination: identity, objects, fields,
relationships, capabilities. **It describes; it does not implement.** There is one **per identity**
(rehearsal and production). The Vault API version is pinned in `Identity` and enters `contract_hash`
(H-203).

**`Sink`** — The trait that writes to the destination, and also **reads** what already exists (sample,
existence with `Sink::lookup` / `Sink::exists`, which are exhaustive, and readback). There are four
implementations: file, SQL, generic, Vault. Since round 5 the Vault implementations are
`sink_edc_migrator_package`, `sink_edc_api`, `sink_edc_internal` (interface) and the secondary
`sink_vault_objects` (H-223, H-240); see **Sink (round 5)** below.

**`resolve_ref`** — The operation that fills a Reference field. In B it stores **the parent's key**
(`REFERENCE`), never an id of V; at load time it is translated into the parent's idempotency key in B or into
the record that already exists in V (`docs/04` §2.7). It may take a **constant** input, resolved `in_v`
(H-195).

**`v_lookup`** — `v_lookup/<object>/<field>.parquet.age`: the searches for parents that already exist in V,
**frozen in GATE 2** with their hash in the plan. GATE 3 and the auditors read it without network; GATE 4.5
and 5 re-check in the destination and, if a parent is no longer there, they hold the row
(`REF_UNRESOLVED_IN_V`).

**`union_tag`** — The tag of each table of an `object_union` (by default, its name). It enters the
idempotency key, the B path, the tranche id and the row identity, so that `LB` and `LBLOC` (unioned into the
`LB` form of XP-301) with the same key do not produce the same record.

**Idempotency key** — `cr1-` + 32 lowercase base32 characters (36 in total), derived with `K_idem` (of the
idempotency domain, H-175) from the destination object, the `union_tag`, the natural key and the `explode`
index. Stable across plans: reloading updates, it does not duplicate. It is written into the object's
declared `idempotency_field`, which the contract snapshot verifies; nothing assumes `external_id__v`
(H-214).

**Egress-broker** — The only process with network access. The firewall blocks all outbound traffic of the
other executables; the broker applies the host allow-list, validating the **TLS certificate name**. It reads
the sample of V and loads, with encrypted on-disk batches (`crucible.dest_batch.v1` / `dest_response.v1`,
`docs/20` §9); the engine host, its coordinator jobs and its worker threads have no network (`docs/01` §6.3,
H-174, H-210c). Toward Vault objects (`sink_vault_objects`) it uses REST bulk `/vobjects` with at most 500 records per batch
(H-213, H-240); toward Vault EDC it calls the public Clinical Data API (`sink_edc_api`). The Migrator package
sink writes files and needs no network.

**Rulepack** — The versioned set of rules (date formats, numbers, units, sentinels, enums, ranges),
content-addressed. **Rules are data, not code.** Its hash enters the plan. Rulepacks live encrypted under the
data root (`projects\<p>\rulepacks\`, H-179), not in the repository.

**IR** — Intermediate Representation. The plan compiled into a flat list of steps per column, in topological
order. **Own IR over Arrow**, not delegated to DuckDB/DataFusion/Polars: the inherited engine introduces
order destruction, non-deterministic partitioning and upsert serialization.

**Operation code** — One of the 17 operations of the closed vocabulary (single list in `docs/04` §2.11,
semantics in `docs/21`). **There is no free-text field for SQL or for code.**

**`plan_version`** — The version of the approved plan. If it changes, the tranches with another `plan_hash`
become `STALE` (except a re-baseline with proof). Overrides are carried over with an explicit verdict (see
below).

**Targeted re-plan** — Re-running GATE 2 **only** for the affected mappings. **All tranches** of the
table→object pairs whose mapping changed are invalidated; each one is kept (`REBASELINED`) only if it is
**proven** by digest that its output does not change, with a `crucible.rebaseline.v1` manifest; the others
are regenerated. (Before, this glossary said "invalidating only the blocks with non-null values", which was
the incorrect rule of H-76.)

**`CARRIED_FORWARD`** — The override is still valid: its mapping exists and its evidence did not change.
**`STALE_EVIDENCE`** — The mapping exists but the evidence changed: it goes back to the queue.
**`STALE_MAPPING`** — The mapping no longer exists: it is archived. **It is never silently discarded.**

---

## Quality and audit terms

**Auditor 1** — The **lineage** auditor: it checks that what is in B corresponds to what was in A, using
digests, coverage and totals. Its verdict stays unrevealed until Auditor 2 emits its own.

**Auditor 1 commitment** — What Auditor 1 publishes while Auditor 2 works: the event `VERDICT_A1_COMMIT`
with `H(verdict ‖ nonce)`, without the verdict. The verdict is held **unrevealed in the coordinator chain**;
the per-run age recipient was dropped (H-210d). After `VERDICT_A2` it is revealed (`VERDICT_A1`) and anyone
can check that it matches the commitment. That way Auditor 2 cannot know it, even sharing the data key.

**Auditor 2** — The **blind** auditor: it **does** read the plan (its JSON, with its own interpreter), but
**not** Auditor 1's verdict nor the transformer's code; it re-derives B from the extract + plan + `v_lookup`.
It runs **always and in parallel** with Auditor 1: if it waited for its green, it would know its verdict from
the fact of running. The blindness test rests on it.

**Arbitration** — When the two auditors disagree: golden corpus → **narrow to the minimal cell** → minimal
repro → classify (`SOURCE_DATA`, `TRANSFORMER_BUG`, `INTERPRETER_BUG`, `PLAN_BUG`, `UNKNOWN`). Only
`PLAN_BUG` and `UNKNOWN` reach the human (capability `ARBITRATE`). It does not give opinions: it locates.

**3-test discriminator** — *Removed from scope (H-210e).* It was the statistical mechanism (contingency
test, CUSUM change point, cross-column correlation) meant to decide whether a repeated failure was **data**
or **rule/mapping**. It never decided anything: the hard level-1 hash check decides, and a repeated failure
in a column shows as one defect pattern. A systematic failure in a column is still a broken rule, not 10,000
bad data.

**Defect pattern** — The cells that share `(column, reason_code, shape signature)`. The human decides
**policies over patterns**, never rows. It is what makes intervention scale. Sign-off 2 requires 0 patterns
`OPEN` (H-192).

**Override** — A human change to a mapping or a decision. It never overwrites an artifact: it is added and
the original artifact stays intact.

**Three-way decision** — In GATE 3.2: broken rule → regenerate in GATE 3; inadequate plan (manual review >
threshold) → targeted re-plan in GATE 2; data defect (≤ threshold) → human decision queue. Plus the
immediate stop on a broken invariant (`docs/04` §3.2.5).

**SPC** — *Removed from scope (H-210e).* Statistical Process Control watched the defect rate with control
charts whose parameters were pre-registered in `config/spc.toml`. It never decided anything; the file and
its floating-point verification exceptions are gone.

**Mutation protocol** — The proof that the auditors work: Auditor 1's code is mutated (≥ 95 % of mutants
detected), Auditor 2's (≥ 90 % detected by the cross-check), and **25 fault classes** are injected into the
data (25/25 detected) (`docs/08` §7). **An auditor not proven by mutation is an auditor nobody knows works.**

**Shared blind spot** — The risk that a systematically wrong rule (`dmy` date read as `mdy`) passes the
checks because **both auditors make it the same way**. The only valid list of defences is the one in
`docs/08` §6.1: **three barriers** (golden corpus per rule, ambiguity census that forbids auto-approval, and
visual confirmation of 20 examples per date column at sign-off 1) and **two backup checks** (external oracle
in GATE 4.5 and `verifier-py`). (Before, this glossary called it "NP5" and listed three other barriers.)

**Egress attestation** — The proof that nothing has left the machine: verified firewall rules (outbound
blocked except for the broker), a record of each broker connection by hash, an unsynchronized data root,
zero listening sockets and signed binaries. It does not count sockets per process, which would require
privileges.

---

## Load terms

**Quarantine** — A decision about a **row of A** (by policy or by intervention): the row does not reach B
(`a_cell_disposition = quarantined`) and stays in `B/held/` with its reason. Releasing it uses the
intervention action `RELEASE_QUARANTINE` (H-182); after the load, that is a **corrective reload**.

**Load hold** (`load_hold`) — State of a row of B **because of the state of V**, which does not change its
T1–T5 profile: `DEST_COLLISION` (its key is already in V), `REF_UNRESOLVED_IN_V` (the parent in V
disappeared), `PARENT_NOT_LOADED` (V rejected the parent), `DEST_MODIFIED_SINCE_LOAD` (V changed since
CRUCIBLE wrote it, H-188). GATE 4 and 5 assign it, it is recorded in `load/holds/` and it closes in the
invariant `|B rows| = |sent| + |held| + |not_resent|` (H-181). At load time one does not say "quarantine".

**`DEST_MODIFIED_SINCE_LOAD`** — `load_hold` (and reason code) set before a corrective reload when V differs
from the ledger's `b_row_digest` after `readback_normalize`: someone edited the record in V since the load.
The field-by-field diff at the correction's sign-off 2 shows the **current V value** (H-188).

**Corrective reload** — Correcting what was already loaded: new plan → GATE 3–4.5 only for what is affected →
correction sign-off 2 with a field-by-field diff → `upsert` with the same idempotency key
(`CORRECTIVE_RELOAD`). It is done in a child run.

**Purge in V** (`purge-dest`) — Deleting records from the destination. **Irreversible**: Vault has no
recycle bin for object records, and the ledger is the only record of what was deleted (H-218). Capability
`PURGE_DEST`, always with a dry run of the list and, in the UI, the vault name typed. Two-person rule: Release
executes, Supervisor confirms (`purge-dest confirm`, event `PURGE_CONFIRMED`) (H-194).

**`accept-unloaded`** — Accepting at close the rows left `DEST_REJECTED` or `HELD`: `crucible accept-unloaded`,
event `UNLOADED_ACCEPTED`, one reason per row, capability `ACCEPT_UNLOADED` requiring **both** Supervisor and
Release. The default path stays "fix through a child run" (H-184).

**Record Migration Mode** — A Vault mode for object records: it bypasses validation except type, length and
uniqueness, allows any lifecycle state, skips entry actions and status cascade, and lets you set Created By,
Created Date and Last Modified; it needs the "Record Migration" permission
(<https://platform.veevavault.help/en/gr/761685/>). In CRUCIBLE it is a **declared, per-object plan choice**
(`migration_mode` in `ObjectCapabilities`) shown at sign-off 1; the permission is checked at run-level GATE 0
and in the rehearsal (H-212). It applies to the secondary sink `sink_vault_objects` only (H-240).

**No Triggers** — A Vault option, usable only together with migration mode, that skips system, standard,
SDK and Action triggers. In CRUCIBLE it is a separate flag `no_triggers` in `ObjectCapabilities`, **off by
default** and approved explicitly at sign-off 1 (H-212).

---

## Operation terms

**Actor** — Whoever executes an action that changes state: the client's **Windows account** (SID), which the
engine host obtains from the named pipe connection (`SecurityIdentification`, H-174) and which cannot be typed
by hand. The actor's capability is checked in the engine, not in the UI (`docs/14` §1.3).

**Engine host** — The single long-lived engine process **per installation**, behind the well-known pipe
`\\.\pipe\crucible`. It owns all project-level state (`project.json`, the project ledger, ID counters, the
project lock) and is their only writer; it runs one **coordinator job** per active run as a task inside the
host. In the MVP it is a detached process started by the user, under that user's account; the target is a
Windows service with a virtual account (H-174).

**Run account** — *Dropped (H-174).* In round 3 it was the MVP Windows account that launched the coordinator
and held the KEK. Now the engine host runs under the account that started it (MVP) or a virtual service
account (target) (`docs/14` §1.3, §4.3).

**Named pipe** — The local channel between the engine host and its clients (Tauri UI, CLI): JSON-RPC, with a
DACL that admits only the role accounts (and the administrators group, with only `ROLES_ADMIN`, H-207) and
rejection of remote clients (`docs/20` §7). One well-known pipe per installation (H-174). It replaces stdio:
closing the UI does not stop the run, and several clients see the same thing at once. There are no sockets.

**Coordinator** — The **coordinator job** that orchestrates one run, as a task inside the engine host (H-174):
sole writer of the run's state and sole dispatcher. It lives decoupled from the UI. It is not a role. At most
one active coordinator job per project (`run.lock`, H-178).

**Capability** — What a role (Operator, Supervisor, Auditor, Release) can do. Single matrix in `docs/03` §12.
**A disabled button is not a control.** The third round adds `APPROVE_EXTENSION`, `APPROVE_CLOSE`,
`PURGE_TEST` and `MATERIALIZE_KEY`; the fourth adds `REOPEN_PROJECT`, `ACCEPT_UNLOADED`, `APPROVE_CUTOVER`
and `ATTACH_SIGNOFF`.

**Re-authentication** — Fresh credentials verified **by the host**, not by the client (H-198). The only list
of the actions that require it is the "reauth" column of `docs/03` §12. The UI locks on inactivity and hides
PHI (`SESSION_EXPIRED`).

**Intervention** — Forcing a tranche, block or cell into a state, with a closed-enum `reason_code` and a
mandatory reason. Supervisor only. It produces a `MANUAL_INTERVENTION` event with `before_hash` and
`after_hash`, changes its tranche's `exec_hash`, **does not break determinism** and appears in the report.
After sign-off 1 it does **not** invalidate it (it is reported at sign-off 2); after sign-off 2, it
invalidates it.

**Rollback actions** — Withdrawing a sign-off (or a close-act signature, only **before both signatures
exist**, H-176), abandoning a run, cancelling a job and re-extracting. Each with its capability, its event
(`APPROVAL_WITHDRAWN`, `RUN_ABANDONED`, `JOB_CANCELLED`) and the text of what it invalidates before confirming
(`docs/22` §7). After the act is signed by both, the way back is `PROJECT_REOPENED` (H-176).

**My work** — The UI tray with what is waiting for each role (decisions, amendments, pending rows,
arbitrations, sign-offs) and since when.

**Inspection mode** — A read-only view for a GxP inspection: from a record of V to its row of B and its cell
of A (`goto --remote-id`), and each sign-off rebuilt as it was signed.

**Materialization** — Projecting B into a queryable SQL database (`--as sqlite`; Postgres out of the MVP). It
is a **view**, not the truth: the Parquet files stay canonical. It contains PHI: same encryption and retention
rules. Revealing its key is `MATERIALIZE_KEY` and leaves the event `MATERIALIZE_KEY_REVEALED`.

**`purge`** — Deleting B (and the coverage and the defects) after the purge hold (H-176), **keeping the
evidence**: chains, manifests, reports, ledger and act. What stays verifiable depends on whether the
**encrypted extract** is retained: without it, signatures, chains and counts are verified, but not the data
digests (`docs/22` §6.6). WebView2 data is not under the data root: it lives in each user's profile (H-199).
(Before, it said "the RAW is still in A"; A is a legacy system that goes away.)

**Backup** — Scheduled encrypted copies off the volume (the `.age` files copied as they are), each with a
chain-head snapshot and an external anchor (event `BACKUP_TAKEN`); restore verifies chains, anchors and the
ledger hash chain and reconciles the ledger against V (event `RESTORE_VERIFIED`) (`docs/14` §12, H-197).

**Artifact retention** — How long each artifact lives. The single retention table is `docs/14` §4.1; this
glossary does not restate it (H-205). Not to be confused with the load hold (`load_hold`).

---

## Vault EDC and portfolio terms (round 5, `docs/19` §12)

### Casebook model (`docs/23` §2)

**Casebook** — The data of one **subject** in a Vault EDC study: everything recorded for that subject, organised
in the hierarchy **Site > Subject (casebook) > Event Group > Event > Form > Item Group > Item**. It is the
primary target of CRUCIBLE (H-222).

**Event group** — A group of events in the study schedule (for example a treatment cycle). It may repeat; each
repetition has an `event_group_seq`.

**Event** — One visit or time point of the schedule (for example Screening, Week 4). It has a date, or a
"did not occur" record.

**Form** — One CRF page inside an event, defined by a **form definition** of the study design. A log form (for
example AE, CM) may repeat; each repetition has a `form_seq`. The Migrator package has one CSV per form
definition.

**Item group** — A group of items inside a form. It may repeat (for example one row per lab test); each
repetition has an `item_group_seq`, required even when the group does not repeat.

**Item** — One data value of a form (for example systolic blood pressure). The mapping target of a source
column (H-225). Its type, codelist, unit codelist, precision and length come from the design.

**Sequence** — The repetition number of a repeating event group, form or item group (`event_group_seq`,
`form_seq`, `item_group_seq`). CRUCIBLE derives it **deterministically**: source order key, then the design's
order (H-225). Together with site, subject, event group, event, form, item group and item it forms the
structural key of a value.

**`HIERARCHY_INCOMPLETE`** — `reason_code` (T5) for a record whose hierarchy is incomplete (for example a lab
row whose visit does not exist). The vendor loader silently drops partial hierarchies, so CRUCIBLE must catch
them first (H-225).

### Study design contract (`docs/23` §3)

**Study design** — The definition of a study built in Vault's study designer: schedule, forms, items,
codelists, rules. It is the **contract** of a Vault EDC project, at a given casebook version. CRUCIBLE never
changes it silently or by itself (H-226); a new form, item or codelist value exists only through an approved
**design change** (H-249).

**CDE** (Casebook Design Export) — The JSON export of the study design (contract source `cde.json`).
`contract_hash` is computed over the canonical CDE. Its detailed schema is ⚠️ unverified (I18).

**SDS** (Study Design Specification) — An optional workbook export of the study design. When available, it is
the source of the **rule list** used to classify rule effects (H-229).

**D16 — no information loss, no addition without proof** (H-249) — Every source column, dataset and codelist
value ends in exactly one **source outcome**: `MAPPED`, `NO_INFORMATION`, `NEW_ITEM` or `SPONSOR_DECLINED`
(`docs/03` §2.3; `docs/00` §5).

**Triage** (H-249) — Deterministic classification over 100 % of the rows of a source column left with
`NO_TARGET_ITEM`: `EMPTY`, `REDUNDANT` (a declared function of mapped columns, verified on every row),
`TECHNICAL` (the source profile's closed list) → `NO_INFORMATION`; otherwise `CLINICAL` (`docs/23` §3.5). A
person may reclassify only towards `CLINICAL`.

**Design change** (H-249, replaces the "design change request" of H-241) — The last-resort path to a new
item, form or codelist code for `CLINICAL` data that no existing item can carry: exhaustive search with the
five closest items as evidence; proposal `crucible.design_change.v1` (`docs/20` §11.7) submitted by an
Operator (`DESIGN_CHANGE_PROPOSED`); review one item at a time by a Supervisor with `APPROVE_DESIGN_CHANGE`
(re-authentication, never batched, never the proposer; `DESIGN_CHANGE_APPROVED`) plus the sponsor's external
sign-off; application by a **design sink** as a new casebook version and verification of the exact additions
(`DESIGN_CHANGE_APPLIED`); then re-baseline, GATE 2 and sign-off 1 again (`docs/23` §3.4). XP-301: item
`ETHOTH`, casebook version 2.

**Design sink** (H-249) — How an approved design change reaches the target: `design_change_spec` (primary:
a specification the study designer applies in the vendor's tool), `design_sink_internal` (interface,
⚠️ unverified), `vaultsim apply-design-change` (test sets) (`docs/23` §3.6).

**`SPONSOR_DECLINED`** (H-249) — The only outcome that leaves clinical source data out of the target: the
sponsor, as data owner, declined the proposed design change in a signed external decision. The data stays in
the legacy archive (`ARCHIVED_ONLY` for a whole dataset) and is listed in the register.

**`DESIGN_GAP_TOO_LARGE`** (H-249) — The study proposes more than `max_new_items_per_study` (default 10) new
items: it is `BLOCKED` until a person reviews the design version, template and dataset-to-form mapping.

**Declared load dependency** — A plan decision that a record depends on another record of the same subject
beyond the hierarchy; the dependent is held (`PARENT_NOT_LOADED`) when the other is rejected. XP-301:
post-Baseline `LB` `CREAT` item groups on the Baseline `VS` form (`docs/23` §2.3, H-243).

### Templates (`docs/24` §4)

**Source profile** — A bundle per legacy system: a source adapter, a default rulepack and a mapping template.
Profiles: `rave` · `inform` · `generic_odm` · `generic_csv`. Vendor export layouts are configuration in the
profile, never hard-coded (H-224, I19).

**Mapping template** — A versioned library mapping (`crucible.mapping_template.v1`) per source profile and per
standard form set (CDASH-aligned). GATE 2 proposes the mapping from the template first, then by scoring for
what the template does not cover; sign-off 1 reviews the **diff against the template**. Promoted like a
rulepack (capability `PROMOTE_TEMPLATE`, event `TEMPLATE_PROMOTED`); a change re-evaluates every study that uses
it (H-227).

### Losses, archive and reconciliation (`docs/23` §6–§9)

**Loss and exclusion register** — The mandatory artifact `crucible.loss_register.v1` listing everything that is
not carried into Vault, with its reason and decision. It is shown item by item and signed at sign-off 2 (event
`LOSS_REGISTER_SIGNED`) (H-228). Since H-249 source data is listed only as `NO_INFORMATION` (with the proof
of its triage class) or `SPONSOR_DECLINED`; non-data items (queries, audit trail, signatures, attributes)
keep their reasons. Rows of a whole `SPONSOR_DECLINED` dataset end as `final_row_status = ARCHIVED_ONLY`.

**Audit archive** — The legacy audit trail kept as a **certified dynamic archive** (`crucible.audit_archive.v1`:
ODM 1.3.2 with `AuditRecord`s plus a join key index; event `AUDIT_ARCHIVED`). It is not replayed into Vault
(H-228).

**Join key** — The link between a source record ID in the audit archive and the identity of the value in Vault
(its structural key), so audit trail and data can be re-joined after the migration (H-228).

**Rule effect** — A post-load difference caused by a Vault rule (a derived value, a system query), not by the
migration. Reconciliation classifies it as `RULE_EFFECT` from the SDS rule list; without it, it is flagged for
review, never silently accepted (H-229).

**Value-level reconciliation** — After the load, the study data extract and the audit trail export are read
back and compared **item by item** with B (after `readback_normalize`), plus counts per hierarchy level and
attribute counts (locked, frozen, signed). Every difference is a migration difference or a rule effect (H-230).

### Sinks (`docs/23` §5)

**Sink (round 5)** — The pluggable load step (H-223, H-240):

| Sink | What it does |
| --- | --- |
| `sink_edc_migrator_package` | Writes the loader package publicly documented for the vendor's EDC Migrator (UTF-8 CSV per form definition, event CSV, `queries.csv`, `attributes.csv`, YAML mapping files) with its manifest `crucible.migrator_package.v1` (event `PACKAGE_WRITTEN`). The existing load operation keeps working unchanged |
| `sink_edc_api` | Loads directly through the public Clinical Data API, for small loads and top-ups, within its documented limits |
| `sink_edc_internal` | An **interface only**, for an internal loader the vendor may plug in. Rule deactivation and provenance fields need internal capabilities |
| `sink_vault_objects` | The secondary sink for non-casebook Vault objects through `/vobjects` (renamed from the earlier Veeva sink); H-212–H-216 apply to it only |

### Portfolio (`docs/24`)

**Portfolio** — The set of studies migrated by one installation (`crucible.portfolio.v1`). Each study is a
project; the engine host runs several projects in parallel under a **capacity scheduler** (CPU, memory, disk,
API budget, the loader's per-study limits). One active run per project stays the rule. Capability
`PORTFOLIO_ADMIN` (Operator) manages queue, priorities and capacity (H-232).

**Study state** — The state of a study in the portfolio: `INTAKE` · `PROFILED` · `MAPPED` · `SIGNED_OFF_1` ·
`REHEARSED` · `SIGNED_OFF_2` · `CUTOVER` · `RECONCILED` · `CLOSED` · `BLOCKED`. Events `STUDY_ENQUEUED`,
`STUDY_STATE_CHANGED` (H-232).

**Green lane** — Batch sign-off: a signer may approve several studies in one session only if each has **zero
open exceptions**; it still produces **one signature per study** over that study's own evidence (event
`BATCH_SIGNOFF_SESSION`) (H-233). GxP sign-offs need at least one other named identity per study (H-234).

**Wave** — A group of studies cut over in the same period. Each study keeps its own site data-entry freeze,
final extract, delta, go/no-go and cutover (`docs/22` §9, H-231).

### Reference case and test sets (`docs/25`)

**XP-301** — The reference case: a synthetic phase III study (48 sites, 6,000 subjects) migrated from a legacy
EDC export (`generic_odm` + SAS datasets) into a Vault EDC design. It is what the C_massive generator produces.
Full numbers only in `docs/10` §0.3 (H-222).

**V_vault** — The target test set: a small, realistic Vault EDC study design (CDE-like JSON, codelists, unit
codelists, schedule, rules list) plus a few existing casebooks. Sources are mapped onto it; it never gets new
items (H-236).

**A_control** — The realistic control source: the open CDISC pilot study shape re-expressed by script as a
legacy-EDC export package; pilot data used unmodified with attribution (H-236).

**B_poor** — A small synthetic study with catalogued defects (at least one case per reason code) and a defect
manifest with the expected outcome of each (H-236).

**C_massive** — A large synthetic study of medium quality (≈ 8 M item values, defect rate 1–3 %), generated
from a fixed seed; it is study XP-301 (H-236).
