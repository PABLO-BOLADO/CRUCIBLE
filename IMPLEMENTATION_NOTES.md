# IMPLEMENTATION_NOTES

Open points, deviations and decisions of the implementation. Every entry names
the document and the section it comes from. `docs/` is never edited: when the
specification is silent or ambiguous, the choice made here is recorded and the
owner decides.

Status legend: **OPEN** (waiting for the owner), **DECIDED** (implemented, with
the reason), **CONFIRMED** (a fact of the specification verified against the
platform).

---

## 0. Standing constraints from the owner

### O-01 — the test data available (2026-12-07; **lifted** on the same day)

The owner first restricted Phase 2 to `testdata/B_poor/` and `testdata/C_massive/`
and then **lifted the restriction**: "Todos disponibles ya: V_vault (vault
residente), A_control, B_poor, C_massive, vaultsim y RESIDENT_EXPECTED.json.
Queda levantada la restricción anterior sobre A_control y V_vault."

What remains in force, verbatim in intent:

- **The test data is read-only.** No command that regenerates it may be run
  (`python -m crucible_testdata all` and the like are for the owner).
- `EXPECTED.json`, `MANIFEST.json` and `RESIDENT_EXPECTED.json` are golden.
- A test that needs a set is **written and marked pending** when the set is not
  on disk, never silently skipped.

What that means in the code now:

| Where | Consequence |
| --- | --- |
| `crates/crucible-pipeline` (Phase 2) | The B_poor half of test 80 and GATE 1 run in the `fixtures` step; the A_control halves and the C_massive scale half run there too (test 80 is green over the three sets, 104 s for C_massive). Their `source/` directories are regenerated and not committed (docs/25 §6.1), so the tests stay `#[ignore]`d and the step reports SKIPPED with the reason when a set is absent. |
| `crates/crucible-load/tests/test_79_edc_design_contract.rs` (Phase 1) | Runs against the regenerated V_vault and is green. |
| `crates/crucible-engine/tests/test_68_gate0_project_level.rs` | Reads the committed `testdata/V_vault/cde.json` for `contract.snapshot`. |
| `cargo xtask ci` | The step `tests` runs the whole workspace; `fixtures` runs the ignored tests over the three sets. |

---

## 1. Open questions for the owner

### Q-01 — docs/20 has no artifact for `preflight` or for `audit verify` (docs/20 §1, §11)

Phase 0 has to produce a sealed preflight manifest and an audit verification
report, but docs/20 defines no schema for either. **Implemented:** two schemas
of our own, `schemas/preflight.v1.json` (`crucible.preflight.v1`) and
`schemas/audit_verification.v1.json` (`crucible.audit_verification.v1`), both
listed in `compat.toml`. They are deliberately not called "manifest" so that a
later docs/20 artifact with the same purpose does not collide.
**Question:** do you want these two artifacts added to docs/20, or should they
be folded into an existing one (for example `run_manifest`) when Phase 2
arrives?

### Q-02 — `TargetContract` has no method signatures (docs/05 §1)

docs/05 §1 describes the contract (identity, design, objects, fields,
relations, capabilities) and §1.6 the canonical CDE, but it does not give the
trait's methods. **Implemented:** `crucible_core::contract::TargetContract`
with `identity_prod`, `identity_test`, `design`, `objects`, `fields`,
`relations`, `capabilities`, plus `is_well_formed` and `contract_hash`
(docs/05 §1.6.1). **Question:** is this the intended surface, and should
`contract_hash` take the API version as a parameter (it does today)?

### Q-03 — the `Sink` trait's types (docs/05 §2)

docs/05 §2 gives the exact method signatures of `Sink` but names twelve types
it does not define (`TargetKey`, `CmpForm`, `RemoteId`, `LoadMode`,
`BlockOut`, `Record`, `WriteReport`, `Rejection`, `RateHeaders`,
`ExistingRecord`, `ReadBack`, `Sample`, `Seq`, `ChangeLog`) and does not say
which error type the methods return. **Implemented:** all of them in
`crucible_core::sink`, with `crucible_core::error::CrucibleError` as the error
type and `SinkKind` taken from the taxonomy. **Question:** confirm the error
type and, if you have them, the field lists of `WriteReport` and `Rejection`.

### Q-04 — `SourceAdapter` has no method set (docs/01 §3, docs/25)

The source side is named but not specified. **Implemented (Phase 2):** the set
GATE 1 needs, in `crucible_core::source`:

- `SourceAdapter::profile()`, `objects()` and **`open(object) -> Box<dyn RowStream>`**;
- `RowStream::next_row(&mut self, findings) -> Result<Option<SourceRow>>`, a
  **stream** in delivery order — a row-oriented `read_rows` that materialises
  an object cannot carry 10⁹ cells;
- `SourceRow { read_seq, phys, cells }`: the `row_ordinal` is **not** assigned
  by the adapter, it belongs to the extract after the sort by total key
  (docs/04 §1.0.2);
- `CellFinding { read_seq, col, reason }`: a finding about a cell, reported
  next to the row, with a closed reason code and never a value.

**Question:** confirm the method set, and whether the extract should also be
able to ask an adapter for a *column* stream (a block of one column) for the
profile of a very wide object.

### Q-30 — the extract manifest has no schema (docs/20 §3, docs/04 §1.7)

docs/20 §3 defines `crucible.tranche_manifest.v1`, `block_manifest`,
`run_manifest`, `rebaseline`, `amendment`, `close_act` and `cutover` — and no
extract manifest, although docs/20 §8 gives its path
(`extracts\<extract_hash>\manifest.json`) and docs/04 §1.7 lists what it must
carry (declared source, `source_freeze_ref`, source fingerprint,
`rows_per_block`, Unicode version, `extract_hash`, Merkle root, totality
invariants, the source profile, the hash of every package file, the counts of
the legacy audit archive). **Implemented (Phase 2):**
`crucible.extract_manifest.v1` with exactly those fields, in
`schemas/extract_manifest.v1.json`; every field is a count, a digest, an
identifier or a declaration, never a value. **Question:** add it to docs/20
§3, or fold it into an existing artifact?

### Q-31 — `project.json` has no schema (docs/22 §1.1, docs/20 §8)

docs/22 §1.1 lists what a project contains and docs/20 §8 its path; no JSON
Schema exists. **Implemented (Phase 2):** `crucible.project.v1` with
`idempotency_domain`, `target_application`, `sink`, `source_profile`,
`mapping_template`, `identity_test`, `identity_prod`, the accepted
`contract_hash` values per identity and `state`. **Question:** confirm.

### Q-32 — the pre-classification rules are not specified (docs/04 §1.6, docs/03 §6.1)

docs/03 §6.1 gives the four values (`P_SHAPE_RECOGNIZED`,
`P_SHAPE_AMBIGUOUS`, `P_SHAPE_UNKNOWN`, `P_EMPTY_OR_NULL`) and docs/04 §1.6
says GATE 1 "does not form tranches" and pre-classifies per row "to estimate
the work of GATE 2"; no document says what makes a shape recognised.
**Implemented (Phase 2):** a declared, deterministic rule over the RAW layer
only (a row is `P_EMPTY_OR_NULL` when every cell is null or empty;
`P_SHAPE_RECOGNIZED` when every non-empty cell's `raw_kind` is in a declared
closed set for the column; `P_SHAPE_AMBIGUOUS` when a column mixes shapes;
`P_SHAPE_UNKNOWN` otherwise). **Question:** confirm the rule, or name the one
the Explorer should use; it never forms a tranche and never enters a digest
(H-08).

### Q-33 — the closed set of declared encodings (docs/02 §A.3.1 rule 5, docs/04 §1.0.1)

The encoding is declared and never guessed, and a text that does not decode is
`RAW_BYTES` with `ENCODING_INVALID`. `encoding_rs` is not in the offline cache,
so `crucible_core::encoding` implements a **closed set**: `utf-8`, `ascii`,
`windows-1252`, `iso-8859-1`. A declared encoding outside it is refused
(`INVALID_ARGUMENT`), never approximated. **Question:** which other encodings
must the MVP read (for example `utf-16le`, `ibm850`, `koi8-r`)? A vendored
`encoding_rs` would settle it.

### Q-37 — the ODM as the data supplier is not implemented (docs/04 §1.8)

docs/04 §1.8 describes the ODM adapter as producing "one source dataset per
item group definition", with the structural columns from the ODM context and
`__phys` as the element path (docs/02 §B.11). In every test set the profile
declares the **XPT** file as the supplier of each dataset (`package.json`
`file`), so the ODM is read for the side streams and the record sets only.
**Implemented (Phase 2):** the XPT-supplies path; the ODM-supplies path is
**not** written, because no test set declares a dataset without an XPT file
and the anti-over-engineering rule of docs/15 §1.2 forbids writing it "just in
case". **Question:** is there a source package where the ODM is the supplier
and the XPT is absent? If so the path is Phase 6 work, not Phase 2.

### Q-38 — XPORT v8 and `sas7bdat` are not read (docs/04 §1.8, docs/15 §2)

docs/04 §1.8 names "XPT v5/v8 or `sas7bdat`"; docs/15 scopes Phase 2 to
"**SAS XPT v5** and CDISC ODM 1.3.2". **Implemented:** XPORT v5 only; a file
whose NAMESTR size is not 140 is refused with a message that says so.
**Question:** confirm that v8 and `sas7bdat` are out of the MVP.

### Q-39 — how an ODM item group is attributed to a dataset (docs/04 §1.8)

`package.json` declares the datasets and the `ItemOID` of each column, but not
the `ItemGroupOID` that names the item group in `odm.xml` (B_poor uses the
dataset name; XP-301 uses `IG_LBLOC`, docs/02 §B.11). **Implemented:** the
item OIDs of an `ItemGroupData` must belong to **exactly one** declared
dataset; several or none is a refusal, never a guess. An item group with no
item at all falls back to the declared name of its `ItemGroupOID`.
**Question:** confirm, or declare the `ItemGroupOID` per dataset in
`package.json` (which would make the rule trivial).

### Q-40 — the extract directory cannot be named `b3:…` (docs/20 §8, docs/02 §B.7)

docs/20 §8 names the directory `extracts\<extract_hash>\`, and the textual
form of a digest is `b3:<base64url>` (docs/20 §0) — which contains a colon and
is therefore **not a legal Windows path component**. **Implemented:**
`extracts\<hex of extract_hash>\`, with the textual `extract_hash` in the
manifest. **Question:** confirm, or name the encoding you want (`b3_…`?).

### Q-41 — the candidate-key threshold of the keymap (docs/02 §B.8)

docs/02 §B.8: the keymap is written "only for columns identified as candidate
keys (uniqueness ≥ threshold) or declared", without naming the threshold.
**Implemented:** exact uniqueness over the object (every value distinct) and a
comparison form for every value (docs/02 §A.9); the declared key is always
written. **Question:** name the threshold, or confirm exact uniqueness.

### Q-42 — the coverage of A at GATE 1 (docs/03 §2.1, docs/04 §7.4, docs/15 §2)

docs/15 puts "coverage of A" in Phase 2, but GATE 1 has no plan, so no cell can
be `consumed`, `dropped` or `deferred`. **Implemented:** the packed matrix is
written with the reserved code `0` for every cell ("not classified yet"), and
the manifest carries the counts; GATE 3 rewrites it with the real dispositions.
**Question:** confirm, or should GATE 1 write no matrix at all?

### Q-43 — the quantiles of the profile (docs/04 §1.5)

docs/04 §1.5 lists "quantiles" among the per-column statistics without defining
them. **Implemented:** exact quantiles at 25/50/75/95/99 % over the
**comparison form** of the value (docs/02 §A.9), computed in integers from the
exact distribution of comparison forms; a column with a value that has no
comparison form (a float, binary, null) has **no** quantiles and says so.
**Question:** confirm the definition and the ranks.

### Q-44 — the space of `tmp\` when a sort key is declared (docs/04 GATE 0 #14, H-126)

GATE 0 #14 requires free space ≥ 4 × the estimated size of A. When a sort key
is declared, phase a spills each run in **both** orders (D-45), so `tmp\` needs
twice the sorted runs. **Implemented:** that is what it uses; the disk-space
assertion of GATE 0 #14 is evaluated in Phase 2d with the same factor.
**Question:** confirm the factor of 4 covers it, or raise it.

docs/20 says "each schema lives as JSON Schema in `schemas/<name>.v<N>.json`"
but does not name a dialect. **Implemented:** the 2020-12 dialect vocabulary in
the files, and a validator (`crucible_core::schema`) that supports only the
keywords the schemas use; an unknown keyword is rejected at compile time, so a
schema can never silently lose a constraint. **Question:** confirm 2020-12 and
whether `verifier-py` should use the same in-house subset or a full library.

### Q-06 — signed payload format (docs/14 §11, docs/19 §5, docs/20 §0.1)

The signature covers the artifact, but the exact bytes are not specified.
**Implemented:** `artifact_hash = BLAKE3(JCS(document without "signature"))`,
and the signature is Ed25519 over
`SIGNATURE_DOMAIN ‖ 0x00 ‖ artifact_hash bytes` with
`SIGNATURE_DOMAIN = "crucible artifact signature v1"`.
**Question:** confirm the domain string and the `0x00` separator, and whether
the signature should also bind the project id and the run id.

### Q-07 — BitLocker probe (docs/14 §2, docs/19 §8)

docs/14 asks for a BitLocker check on the data root but does not say how.
**Implemented:** `manage-bde -status <volume>`, parsed in
`crucible_engine::platform`. The output is locale-dependent, so the parser
recognises the English and the Spanish forms (`fully encrypted` /
`totalmente cifrado`, `fully decrypted` / `totalmente descifrado`,
`not encrypted` / `no cifrado`, and `100.0%` / `100,0%`); anything else is
`UNAVAILABLE`, which **fails** the gate instead of guessing.
**Question:** is `manage-bde` acceptable, or should the probe use
`GetVolumeInformation`/WMI (needs a different dependency)?

### Q-08 — GATE 0 assertion #5 before any project key exists (docs/04 §2)

GATE 0 #5 checks that the digest key unwraps, but on a fresh installation no
project key exists yet (`project create` is Phase 2). **Implemented:** with no
project key the assertion verifies the derivation vector and passes; with a
project key the host unwraps it, derives the key-check value and compares it
with the stored one — `Pass` when equal, `Fail` when they differ or when
either value is missing. The key itself never leaves `keys`.
**Question:** should a project whose key cannot be unwrapped be a `Fail` of
GATE 0 (as implemented) or a distinct reason code?

### Q-09 — WER probe (docs/14 §5.1)

The panic path requires Windows Error Reporting to be disabled for dumps.
**Implemented:** the probe reads `Disabled` under
`HKCU\Software\Microsoft\Windows\Windows Error Reporting` and the
`ExcludedApplications` subkey, and reports `DISABLED`, `ENABLED` (with the
executables that are not excluded) or `UNAVAILABLE`. **Question:** which
exact values do you want enforced (machine policy, user policy, or both)?

### Q-11 — `roles.toml` syntax (docs/14 §1.3)

docs/14 §1.3 names `roles.toml` and its location (under the data root) but not
its syntax. **Implemented:**

```toml
schema = "crucible.roles.v1"

[[actor]]
sid = "S-1-5-21-…"
roles = ["Operator", "Supervisor"]
```

**Question:** confirm the syntax and whether a group SID (for example the
administrators group) may appear as an `sid`.

### Q-13 — Authenticode verification deferred (docs/14 §2, docs/19 §8)

The engine must verify the signature of the client and of itself; there is no
code-signing certificate in this installation, so the signing profile is
`dev_unsigned` (`allow_dev_unsigned = true` in `config/crucible.toml`).
**Implemented:** the verification path exists and is reported, but no binary
is verified; every report states the profile. **Question:** will you provide a
certificate before Phase 8 (UI), or does the product stay `dev_unsigned`?

### Q-14 — location of `state.db` (docs/01 §6.2, docs/20 §8)

docs/01 §6.2 and docs/20 §8 speak of `state/state.db` as a cache "under a
run" without fixing the file's place before runs exist. **Implemented:** one
SQLite (WAL) database per project at
`<data_root>/projects/<project>/state/state.db`; the run-level cache arrives
with runs. **Question:** per project or per installation?

### Q-15 — the committable part of `testdata/` (docs/25 §6, §7; docs/14 §4.5)

docs/25 §7 says the generator and its seed are the source of truth and that a
large file may be left out of git. The repository's hooks (G10) accept under
`testdata/` only files listed in a test set's manifest. **Implemented (owner
decision of 2026-12-07):** the manifest-listed, committable subset **is**
committed, in two commits — `6c48b75` (generator, pytest suite, vaultsim, top
level) and `e605e4d` (the four sets). 160 files, 2.0 MB, no data artifact.

What stays out of git, rebuilt from generator + seed: `A_control/source`,
`A_control/upstream`, `C_massive/source`, every `inspect.db`, `gen/ct`,
`V_vault/vault.db` and the Python environment.

What the committed files contain:

- **A_control** — metadata only: counts, digests, column names, the CT release
  and the attribution paragraph. **No cell value of the CDISC pilot data is in
  the repository**, which is what `testdata/README.txt` and docs/25 §9 state
  ("used unmodified as input, no altered copy is redistributed").
- **B_poor** and **C_massive** — synthetic: their decisions and expected
  outcomes carry synthetic cell values and synthetic subject ids (`XP301-…`),
  never real patient data.
- **V_vault** — the study design (forms, items, codelists, schedule) and the
  variants.

**Still open:** the owner item "confirm the licence reading for A_control"
(docs/15 §7.2) has **not** been ticked by this commit. It is the owner's
checkbox, not the implementer's.

**New question (Q-17):** `V_vault/vault.db` (2 MB, the simulated vault with 20
casebooks) is listed in `V_vault/MANIFEST.json` and `testdata/README.txt`
calls it "committed", but the repository's `*.db` rule keeps it out of git.
Should the rule be relaxed for that one file, or should `README.txt` say that
the vault is rebuilt?

### Q-16 — the JSON shape of the CLI's `--json` output (docs/14 §1.2, docs/20 §7)

docs/14 §1.2 says `--json` emits "the same schema as the `result` of the
JSON-RPC method", which is what is implemented: the CLI prints the method's
`result` exactly as the host returned it (or `{"error": …}`), so the CLI output
and the engine's answer can never diverge. What is **not** specified is the
envelope: the exit code and the reason code travel in the JSON-RPC error
object, not in the printed document. **Question:** do you want an envelope
(exit code, reason code, address) around the result, or is the bare result
what you want?

### Q-19 — `derived_by` is not in `StudyDesign` (docs/05 §1.6.2, docs/25 §2.8)

The CDE-like format of docs/25 §2.8 gives an item a `derived_by` rule id, and
docs/15 test 79 requires that "a mapping onto a derived item (`VSORRES_BMI`)
does not compile", but the `ItemDef` of docs/05 §1.6.2 has no such field.
**Implemented:** `ItemDef.derived_by: Option<String>`, required (possibly
null) by `schemas/cde.v1.json`. **Question:** confirm the field, and whether
the derived flag should also be derived from the SDS rules list (a rule of kind
`Derivation` writes its target) instead of from the design file.

### Q-20 — the CDE file's own `rules[]` (docs/05 §1.6.5, docs/20 §11.6, docs/25 §2.6)

docs/05 §1.6.5 and docs/20 §11.6 say the design's rules list **comes from the
SDS** and is empty without one; docs/25 §2.6 says the rule list "is in
`cde.json` (`rules[]`) and in the SDS sheet `Rules.csv`", and the `no_sds`
variant ships the same `cde.json` without the SDS. **Implemented:** the reader
validates `cde.json`'s `rules[]` (ids unique, kinds known, targets in the
design) and **does not carry it**; the design's `rules` come from the SDS
(`Rules.csv`), so the `no_sds` variant has no rules and `sds_hash = null`,
which is what makes its rule effects "flagged for review" (test 86). The
vendor file keeps the executable form (`function`, `params`) that `vaultsim`
runs. **Question:** confirm that reading.

### Q-21 — enum names in the generic contract file (docs/05 §1.1-§1.4 vs §3.2)

The type definitions of docs/05 §1.1-§1.4 name the enum values `File`, `Sql`,
`Http`, `Entity`, `Document`, `PerBlock`, `String`, `Picklist`; the YAML
example of §3.2 writes `kind: http` and `kind: Entity`. **Implemented:** the
JSON generic contract uses the names of the type definitions, exactly.
**Question:** should the lowercase spellings of the example be accepted too?

### Q-22 — `sds_hash` of a directory of sheets (docs/05 §1.6.1, docs/25 §2.8)

docs/05 §1.6.1 speaks of "the hash of the SDS file"; the test sets ship the SDS
as a directory of eight CSV sheets. **Implemented:**
`sds_hash = BLAKE3(JCS({ "<sheet name>": "<b3 of the sheet bytes>" }))` over
every `*.csv` of the directory. A vendor workbook is hashed as the file it is.
**Question:** confirm, or name the canonical form you want for a workbook.

### Q-23 — SQLite type mapping (docs/05 §3)

docs/05 §3 names `information_schema`; SQLite has none, so the adapter reads
the introspection pragmas. Two choices the plan leaves open: a column with
**no declared type** is `String` (SQLite gives it BLOB affinity, and `Binary`
accepts no mapping from A in v1), and a `REAL` column is `Decimal`.
**Question:** confirm both.

### Q-24 — the closed set of codelist sources (docs/25 §2.8, docs/23 §3.4)

The CDE-like file of V_vault uses four `source.kind` values: `cdisc_ct` (with
`codelist_code` and `release`), `iso_3166_1_alpha3`, `sponsor` and, from
docs/23 §3.4, `study`. **Implemented:** exactly those four; anything else is a
reader error, and a code or release on a source that has none is a reader
error too. **Question:** confirm the set.

### Q-25 — the Veeva spike could not be executed (docs/15 §3)

Phase 1 includes the Vault EDC spike against a sandbox. There is no sandbox
and no network in this environment, so **no `spike/fixtures`, `spike/LIMITS.md`
or `spike/VERDICT.md` exists**, and every unknown of docs/09 §9 stays open; the
limits of docs/23 §5 and §10 stay provisional. The MVP does not depend on it
(docs/15 §3: "it does not block the MVP"). **Question:** do you have a
sandbox and credentials for a later run, or should the mock path of docs/15 §3
be built from the public API reference?

### Q-26 — the event group and event of a rule's item path (docs/05 §1.6.2, §3.1)

`ItemPath` is `(event_group, event, form, item_group, item)`, but a rule
applies within a subject's casebook, so the event group and the event are not
determined by the rule; docs/05 §3.1 uses `*` and says the wildcards "are
notation of this example only". **Implemented:** `*` is the documented
placeholder for "any", and the path is serialised as the five-element array of
docs/20 §11.6. **Question:** confirm `*`, or name the alternative.

### Q-28 — the Parquet dependency is not available offline (docs/14 §10, docs/20 §10)

docs/14 §10 lists `arrow` / `parquet` as the columnar dependency and docs/20
§10 fixes the Parquet layout of every data artifact; Phase 2 writes the extract
and B as Parquet. **Neither crate is in the offline cargo cache** (333 crates,
none of them `arrow`, `parquet` or `age`), and the rules of this engagement
forbid the network. **Question:** is the dependency made available (a vendored
copy under `vendor/`, or permission to fetch it), or does CRUCIBLE write a
minimal Parquet writer and reader of its own?

**Implemented (D-20):** the second, and the risk named above is answered by a
real reader: `crucible-core::parquet` writes the subset of docs/20 §10 and
**pyarrow 26 reads its files with the expected values, column by column**
(`cargo xtask parquet-pyarrow`, which reports SKIPPED with the reason when no
Python with pyarrow is named in `CRUCIBLE_PYARROW_PYTHON`). What the in-house
writer does not write: dictionary pages, compression, statistics, column
indexes, `OPTIONAL` columns (everything is `REQUIRED`). **Still open:** does the
owner prefer `arrow`/`parquet` vendored instead? The subset is enough for every
artifact of docs/20 §10 that Phase 2 writes, but it is a decision of the owner,
not of the implementer.

### Q-29 — `age` is not available offline (docs/14 §10, H-200)

H-200 fixes "one age stream per Parquet row group" for the artifacts that carry
cell values (extract snapshot, profile, B). `age` is not in the offline cache;
`ring`, `curve25519-dalek`, `chacha20` and `sha2` are, so the v1 format could
be implemented over them (X25519 recipient, ChaCha20-Poly1305 payload, HKDF,
HMAC-SHA256 header MAC, bech32 recipient encoding), but nothing on this machine
would read the result except CRUCIBLE itself. **Implemented in Phase 2:** the
artifacts are written **unencrypted** behind a `Cipher` abstraction whose
default implementation is the identity, so the format and the call sites are
already the encrypted ones. **Question:** (a) implement age v1 in house over
the cached primitives, (b) vendor `age`, or (c) ship the MVP unencrypted at
rest, which for a product that handles clinical data is a deviation the owner
must accept in writing.

### Q-27 — the schema tag inside the canonical CDE (docs/20 §11.6)

docs/20 §11.6 shows the normalised file with `"schema": "crucible.cde.v1"`
and calls the canonical CDE "the `StudyDesign` structure serialised in JCS
with `capabilities` left out". **Implemented:** the tag **is** part of the
canonical bytes, so the file written to disk is the canonical CDE and
`contract_hash` can be recomputed from the file. **Question:** confirm.

### Q-45 — where the declarations of `project create` come from (docs/14 §1, docs/22 §1.1)

`crucible project create --project <p> --config <cfg>` takes no other argument,
and docs/14 §2 lists only `[semantics]`, `[runtime]` and `[source]`. Yet
docs/22 §1.1 requires `project.json` to record `idempotency_domain`,
`target_application`, the sink, `source_profile`, the pinned `mapping_template`
and the two identities. **Implemented:** a `[project]` section in the same file
(`crucible.config.v1`), validated before the project is created. **Question:**
confirm the section, or name the artifact the declarations should come from.

### Q-46 — the location of A is declared nowhere (docs/04 §1.0.1)

The declaration table of docs/04 §1.0.1 has no row for **where A is**, and
docs/14 §2's `[source]` has no path either. **Implemented:** `[source].path`
(a package directory for a source profile, a file for a single-file connector).
It is **not** part of `source_hash`: the same source at another location is the
same extract. **Question:** confirm the key and that it stays out of
`extract_hash`.

### Q-47 — the run's pins before a plan exists (docs/20 §3.3, docs/22 §2.1)

docs/22 §2.1 pins a run to one extract and to the engine version that creates
it; docs/20 §3.3's run manifest needs `run_hash`, which needs a plan.
**Implemented:** the pins live in the `RUN_CREATED` event of the project chain
(`run_id`, `extract_hash`, `parent_run`, `scope`, `engine_version`), which is
where docs/20 §0.2 keeps the project counters; `run_manifest.json` arrives with
the plan (Phase 4). **Question:** confirm, or name the artifact the pins should
live in.

### Q-48 — `goto` is project scope in docs/20 §7.2.2 and run scope in docs/14 §1

docs/20 §7.2.2 lists `goto` among the project-scope methods; the CLI table of
docs/14 §1 lists `crucible goto …` (with `--run`) under run scope.
**Implemented:** run scope, because the run is what pins the extract and the
refusal of docs/02 §B.7 names "the current run". **Question:** confirm.

### Q-49 — `runs\<run>\contract\<identity>\contract.json` has no schema (docs/20 §8)

docs/20 §8 gives the path; no document gives its content. **Implemented:**
`crucible.contract_snapshot.v1` (`schemas/contract_snapshot.v1.json`): the
identity and its hash, `contract_hash`, the pinned API version, the casebook
version, the sink, the vendor CDE file and the normalised `cde.json` with their
sizes and plain digests, the SDS by hash, and the counts of the design.
**Question:** confirm the fields.

### Q-50 — the package format's `label` and `lab` are not in docs/25 §6.2

The regenerated sets declare `datasets[].label` (A_control) and a column role
`lab` (C_massive) that docs/25 §6.2 does not describe. **Implemented:** the
reader accepts both (D-61, D-62); any other unknown key is still refused.
**Question:** is there a closed list of column roles and dataset keys the
package format should declare?

### Q-51 — the dialect does not list `\x{H…}` (docs/21 §0.4)

docs/21 §0.4 enumerates literals, `.`, classes with explicit ranges, alternation,
groups, quantifiers, anchors and the three ASCII classes, and says that anything
else makes the rulepack fail to load. The regenerated rulepacks write code
points as `\x{2010}` (B_poor's `ascii-hyphen`). **Implemented:** the parser
accepts `\x{H…}` (and the escapes `\n \r \t \f \v` and the punctuation escapes a
literal needs) and refuses everything else that is not listed. **Question:**
confirm the extension, or name the form the rulepacks should use.

### Q-52 — whole-value matching and the unanchored `detect` of a text rule (docs/21 §0.4, docs/13 §3)

docs/21 §0.4: "Matching is always **against the whole value** (implicitly
anchored)", and §0.4.1's translator wraps every pattern in `^(?:…)$`. The
regenerated rulepacks write their date `detect` patterns with explicit `^…$`,
but the text rule `ascii-hyphen` has an unanchored class: read as a whole-value
match it would only fire on a value that is exactly one hyphen.
**Implemented:** a `detect` pattern anchored at both edges is matched against
the whole value; a pattern that is not anchored is a **containment** test;
`regex_extract` is always whole-value (D-66). **Question:** confirm, or should
the text rules declare their mode explicitly?

### Q-53 — how a field with `tz_semantics = UTC` gets its instant moved (docs/21 §3)

docs/21 §3 says that `cast(to = instant)` keeps the offset and that "if the
field declares `tz_semantics = UTC`, the value is moved to offset 0
afterwards", but the parameter table of §3 has no parameter for it.
**Implemented:** the optional parameter `utc` of `cast`; the plan compiler
(Phase 3b) sets it from the contract field. **Question:** confirm the
parameter, or name the operation that should do it.

### Q-54 — how `map_enum` and `resolve_ref` learn the destination (docs/21 §7, §16)

docs/21 §7 says the reason code of a missing value depends on whether the
destination is a picklist or an EDC codelist, and §16 that a required
destination field with a `NULL` key is an error; neither says how the
operation learns it. **Implemented:** the optional parameters
`map_enum.target` (`picklist` · `codelist`) and `resolve_ref.required`; the
plan compiler fills them from the contract. **Question:** confirm.

### Q-55 — B_poor's rule `002-date-dd-mon-yyyy-un`: declared tokens wider than its regex (docs/13 §3.2, docs/25 §4.1)

The rule declares `unknown_tokens = ["UN", "UNK"]` for day and month, but its
`detect` regex admits only `UN` in the day position, so `UNK UNK 2019` is not
detected by that rule. **Implemented:** the engine follows the regex: the
value is `TYPE_MISMATCH` (vector `date-partial-unk-day-is-not-detected`).
**Question:** is this a deliberate defect of the set, or should a rule's
declared `unknown_tokens` widen its detection?

### Q-56 — no rule kind for ISO 8601 timestamps (docs/21 §5, docs/13 §3)

docs/21 §5 defines the semantics of a timestamp text (explicit offset kept,
zoneless value in `zone`, `on_gap`/`on_fold`, leap second refused) but
docs/13 §3 declares no `parse.kind` for it; B_poor's rulepack declares
`sas_datetime` (with `epoch`, `unit`, `zone`), which docs/13 §3 does not list
either. **Implemented:** `parse_timestamp.rules` accepts the built-in ids
`iso8601` and `sas_datetime_1960`, and honours rulepack rules of the kinds
`date`, `sas_date` and `sas_datetime` as the rule declares them (D-73).
**Question:** name the rule kind for ISO 8601 timestamps, and confirm that a
rulepack may declare `sas_date`/`sas_datetime` rules.

### Q-57 — where an enum table lives (docs/13 §4, docs/21 §7)

docs/21 §7 says "a table in `enums.toml`" and adds that "mapping tables can
come from a mapping template (`docs/13` §11)"; B_poor's `enums.toml` is empty
and says in a comment that its tables are in the template. **Implemented:**
`map_enum` looks a table up in the plan's tables first and in the rulepack's
`enums.toml` second; the plan compiler (Phase 3b) merges both and must refuse
a table that exists in both with different entries. **Question:** confirm the
precedence.

### Q-58 — the reason code of a GATE 2 refusal (docs/03 §5.1, §5.3, §13)

docs/03 §5.1 lists the mapping reason codes of GATE 2 and none of them says
"this mapping cannot be built" or "the plan does not compile"; `PLAN_INADEQUATE`
is listed in §5.3, for the audit. **Implemented:** every compile refusal of
docs/04 §2.8 carries `PLAN_INADEQUATE` unless a more specific code of §5.1
applies (`READ_ONLY_FIELD`, `REQUIRED_MISSING`, `TYPE_MISMATCH`,
`PICKLIST_VALUE_ABSENT`, `INTENTIONAL_DROP`, `CODELIST_CODE_UNKNOWN`), and the
host answers with `PRECONDITION_FAILED` (exit 8). **Question:** name the code
GATE 2 should use, and confirm the exit code.

### Q-59 — the destination fields of a `split` (docs/20 §2, docs/21 §10)

docs/20 §2 gives one `target` per mapping and docs/21 §10 says `parts` is the
"exact number of destination fields" without naming them; docs/04 §2.8 then
checks that "a `split` whose part is mapped elsewhere" is an error, which
presupposes that the parts have destinations. **Implemented:** the optional
`part_targets` of a mapping lists them in output order and `target` is the
first; the check compares them with every other mapping of the object.
**Question:** confirm the field name, or name the form docs/20 §2 intends.

### Q-60 — the test 11 threshold (docs/15 §4 test 11, docs/04 §8.4 P2)

Test 11 says "a rule that does not cover 5 % → rejected in GATE 2" and no
document names the threshold or says whether 5 % is the uncovered or the
covered share. **Implemented:** `rule_coverage_min_bp = 9500` in `[semantics]`
(G-23): a proposed operation chain must cover at least 95 % of the cells of
its column, measured exactly from the profile's distinct-value counts; below
it the mapping is not proposed and the column stays `deferred`.
**Question:** confirm the reading and the number.

### Q-61 — the formulas of the seven score components (docs/04 §2.5)

docs/04 §2.5 names the components and their weights (value 3 500, domain
2 000, type 1 500, pattern 1 000, distribution 1 000, cardinality 500, nulls
500; name 0) and the integer formula, but not how each `sₖ` is computed.
**Implemented:** `value` = Jaccard of the column's comparison forms against the
picklist and the sample of V; `domain` = 10 000 when both declare the same
fingerprint class, 0 when they differ; `type` = 10 000 for a direct conversion
of the matrix of docs/05 §5, 5 000 when it needs an operation, 0 when it is
forbidden (which also vetoes the pair); `pattern` = the share of the column's
cells whose shape the field accepts; `distribution` = how the longest text and
the most decimals fit the field's length and precision; `cardinality` = the
distinct count against the declared cardinality; `nulls` = 10 000 minus the
null rate for a required field, 10 000 otherwise. A component that cannot be
computed is dropped and the weights are renormalized as §2.5 says.
**Question:** confirm the formulas, or give the ones the plan intends; they
must be pinned by vectors before `verifier-py` reproduces a score.

### Q-62 — the margin of a mapping (docs/04 §2.6)

docs/04 §2.6 defines the margin as "`S_best − S_second`, in basis points"
without saying whether the second best is another field of the same column or
the score of the same field in another assignment. **Implemented:** the second
best **field of the same column**; a column without destination has margin 0.
**Question:** confirm.

### Q-63 — sign-off 2 signs without checking the refusal conditions (docs/04 §4.5.1)

**Resolved by the corrections of the second blind audit (2026-12-14).**
`open_items.rs` counts, from the files of the run, the rows with no decision, the
declined datasets and columns with no recorded act of the sponsor, and the source
columns that hold information and have no destination and no decision. `gate.signoff2`
refuses with `PENDING_DECISION` and names them. GATE 3 may run again before sign-off 2
to apply a late decision. The text below is the finding as it was written.

**Found by the blind audit of 2026-12-14 and verified in the code.** docs/04
§4.5.1 lists four conditions that make sign-off 2 impossible: no `pending_decision`
row (H-100, "`approve.gate4` counts them in the engine and, if any remain,
rejects with code 2 and `reason_code = PENDING_DECISION`"), 0 patterns `OPEN`
(H-192), no `quarantined` row, no `SKIP` that is not proven `NO_INFORMATION`
and no `SPONSOR_DECLINED` row waiting for the sponsor (H-250), and no source
column `NEW_ITEM` without `DESIGN_CHANGE_APPLIED` (H-249). `gates::signoff2`
(`crates/crucible-engine/src/gates.rs`) checks only the stage, that
`b/tranches.json` has a root, and that `CHECKED` holds `lineage_root_ab`; the
only `pending_decision` check in the engine is the checklist item `host.rs`
builds for the cutover record, which a GO does not refuse on. **Proposed
correction (not applied in block 23: it changes the gate's behaviour and
`gates.rs` is being verified by the final runs):** count the four conditions in
`signoff2` from the sealed artifacts (`HELD` reasons of GATE 3, the
`decisions.json` of the run, the `design_changes` of the plan) and refuse
before `machine.advance` with `PreconditionFailed` / `PENDING_DECISION`. None
of the three sets has a pending, quarantined, `OPEN` or unapplied item after
their scripted decisions, so no figure would move; the proof of the refusal
needs a new negative test. **Question:** confirm that the engine is the place
for these refusals (and that the `cutover` checklist stays evidence only).

### Q-64 — the load happens inside `gate.verify`, authorised by `AuditVerify` (docs/04 GATE 5)

**Resolved (2026-12-14).** `gate.verify` needs `AUDIT_VERIFY` **and** `LOAD`,
because it is the step that writes to the destination. The text below is the finding
as it was written.

**Found by the blind audit of 2026-12-14 and verified in the code.**
`host.rs::gate_load` (`Capability::Load`) calls `gates::gate5`, which writes the
production package and advances to `LOADED`; the destination is written later,
by `gates::gate55` (`load_and_read_back` → `load-package`), reached through
`host.rs::gate_verify` (`Capability::AuditVerify`). A role that holds only
`AuditVerify` can therefore write to the destination, and one that holds only
`Load` writes nothing. **Proposed correction (not applied: it
touches `host.rs` and `gates.rs`):** either
`gate.verify` requires `Load` as well (the smallest change: `roles.check` for
both capabilities), or the load moves into `gate5` and `gate55` only reads
back. **Question:** which of the two the specification means; the role table
of docs/14 §1 is the owner's call.

### Q-65 — `root_verifier_py` is the engine's own root (docs/04 §4.9, H-251)

**Found by the blind audit of 2026-12-14 and verified in the code.**
`lineage::close_ab_streamed` and `close_abv_streamed` write
`root_verifier_py: root.clone()` — the field named "the root the independent
verifier computed" carries the engine's root — and `lineage::check_roots` has
no production caller (its two tests are the only ones). `verifier-py` does
implement the independent closure (`crucible_verifier/lineage.py`,
`verify_evidence`) and test 113 runs it, so the root is comparable; what is
missing is running the verifier inside GATE 4 / GATE 5.5 and refusing a
mismatch, or writing `null` when the verifier did not run. **Proposed
correction (not applied in block 23):** the field says what it is — either the
verifier runs and its root is compared with `check_roots` before the manifest
is sealed, or the manifest carries `root_verifier_py: null` until it does.
**Question:** which — a null field is honest, a field that claims independence
by copying the engine is not.

### Q-66 — the B ↔ A closure calls every unconsumed cell `NO_INFORMATION` without a proof (docs/04 §4.9, H-250)

**Found by the blind audit of 2026-12-14 and verified in the code.**
`crates/crucible-pipeline/src/gate4/lineage.rs::push_cells_of_a` gives a cell of
A the outcome `NO_INFORMATION` whenever the pair's `consumed` set does not hold
it, and the engine passes the set of items the plan writes: a column a signed
`SKIP` / `SPONSOR_DECLINED` decision kept out of B, a column the triage dropped
and a column no mapping consumed all end as the same outcome, with no triage
class or decision digest in the leaf. **Proposed correction (not applied in
block 23: it adds data to the lineage manifest and moves its root and the
figures that hash it — `expected.lineage`, the close act's
`lineage_root_ab`/`abv`):** the leaf's outcome comes from the signed decision
or the drop declaration of the column, and a cell with no proof stays
`UNEXPLAINED` (which the closure refuses), as docs/04 §4.9 requires ("zero
unexplained cells"). **Question:** confirm that the lineage root is expected to
move; the test sets' `EXPECTED.json` would have to be regenerated by their
owner.

### Q-68 — the second list of the blind audit, verified (2026-12-14)

Checked in the code while the C_massive run of block 23 is under way; none is
applied here (each moves a gate, a root or a set's `EXPECTED.json`), all are
proposals for the owner:

1. **A text that still holds a Unicode hyphen is dropped without a defect.**
   `transform.rs::wire_encode` answers `None` for a text with U+2010–2015,
   U+2212, U+FE58, U+FE63 or U+FF0D (docs/23 §4.1), and the caller skips the
   item when `wire_encode` is `None` (`if let Some(text) = text`), so the cell
   leaves B silently. Verified: the sets do hold such hyphens (`B_poor`'s
   `defects.json` BP-04, converted by the rulepack rule `ascii_hyphen`, and
   `defects.json` BP-03 / `U+2212`; `C_massive/source/odm.xml`), and in all
   three sets a rule or an operation converts them today, so no figure moves.
   **Proposed:** `violates_contract` (or the caller) refuses the value with a
   defect so the row is held, never dropped without a reason.
2. **A signed plan is not compared again in GATE 3.** `gate3` reads the plan
   file the run wrote in GATE 2; `plan_hash` is in the manifest of the package,
   which is the mitigation. **Proposed:** GATE 3 recomputes the `plan_hash` of
   the plan it reads and refuses a difference with the one in `PLANNED`.
3. **`explode_elements` has no production caller** (only its unit tests in
   `ops.rs`): the operation `explode` compiles and is never applied by the
   transformation. Verified. **Proposed:** apply it in the item loop or refuse
   an `explode` op at compile time until it is applied.
4. **The readback of a `DateTime` refuses the trailing `Z`.** Verified:
   `readback.rs::parse_instant` splits the time on `:` and parses the last
   part as a number, so `2025-01-31T10:00:00Z` is `None`. The double sends no
   `Z`; a real Vault does. **Proposed:** accept an optional trailing `Z` (and
   a fraction), as GATE 4 already does for the wire text.
5. **A chain line that cannot be read in the middle is treated as a torn
   tail**: `chain.rs::verify_bytes` sets `torn` at the first unreadable line
   and sets aside every byte after it, and `recover` rewrites the file with
   `fs::write` (not an atomic rename). Verified. **Proposed:** an unreadable
   line that is not the last one is an `InvariantBroken` (a corrupt middle is
   not a torn write), and the rewrite is atomic.
6. **Chain sequence under concurrent calls.** `Chain::append` takes the next
   `seq` from the `head` it read when the chain was opened, and
   `host.rs::append_project_event` opens, appends and drops it with no lock
   between the open and the append: two concurrent `dispatch` calls can write
   the same `seq`. Verified in the code; the host serialises its pipe in the
   current single-client use, so it is latent. (Same file as Q-64.)
   **Proposed:** hold the state mutex across open → append.
7. **`verify_extract`** checks every file the extract manifest lists and the
   Merkle root, and re-reads `package.json`/`odm.xml` only as manifest inputs
   of GATE 1: it does not re-verify the source package files or the side
   streams (`sidestreams/queries.csv` …) against the manifest when it is
   called. Verified as stated; the extract holds their digests in its
   manifest, so **proposed:** add them to the `files` list it walks.
8. **`main` is 39 commits behind `wip/blocks-20b-22`** at the time of this
   note (verified with `git rev-list --count`). Merged only when the four
   final runs of block 23 are green (the block's own rule).
9. **`README.md` test counts** are the owner's (not edited here: `README.md`
   is documentation).

**Applied on 2026-12-14** with the corrections of the second blind audit: item 1 (a text
with a Unicode hyphen holds its row with `ENCODING_INVALID`, in both auditors), item 2
(GATE 3 executes only the plan, the bindings and the inputs that sign-off 1 signed),
item 4 (the readback reads an instant with `Z` and with a fraction), item 5 (an
unreadable line that is not the last one is a broken chain and nothing is rewritten),
item 6 (one lock across open and append) and item 7 (the extract verification covers
the side streams). Item 3 stays open, and it fails closed: a mapping that ends with
`explode` gives `PLAN_INADEQUATE` and its rows are held.

### Q-69 — GATE 0 of the run and the contract snapshot (docs/04 GATE 0)

`gate.plan` runs GATE 0 at the level of the run and refuses when the machine stopped
being safe after the extract. Assertion #6 (`identity_contracts`) is recorded in the
manifest and does **not** stop the plan: it needs `contract.snapshot`, which the
interface does not offer, and no run of the test sets performs it. **Question:** should
the plan be refused until the run holds the accepted contract of each identity?

### Q-70 — what the corrections of the second blind audit leave open (2026-12-14)

1. The text of the approval of a design change lives in the request file; the event
   names its digest.
2. docs/04 §4.5.1 asks for an acknowledgement of the loss register at sign-off 2. The
   host does not ask for it: the register is written and signed at the close.
3. The join index of the archive has one line per row of B with its legacy identity and
   its target key. It has no final row status and no Vault record identifier.
4. `KEY_CONFLICT` and `ORPHAN_REFERENCE` are raised only by `resolve_ref`; see F-3 and
   F-5 of block 23. **Closed 2026-12-15**: see "Third blind audit".
5. A source row that is entirely blank at the end of an all-character XPT dataset cannot
   be told from the padding of the transport format and is not read.
6. `verifier-py` checks the lineage of a value with several sources on the first one.
7. Runs of earlier builds cannot be closed or verified by this one: their acts carry no
   signature and they have no `side_streams.json`.

### Q-67 — a casebook missing from the destination fails the close with no cell-level cause (docs/22 §6.3)

**Found by the blind audit of 2026-12-14 and verified in the code.**
`final_status::casebook_state` answers `Absent` when the after-snapshot has no
entry for the casebook, `PairRows::attribute` counts nothing for it, and
`gates.rs::settled_rows` has already incremented `b_rows` for the row: the
partition check then fails with `close: <pair> wrote N rows of B and the
destination accounts for M`. It fails closed (no wrong figure is reported), so
this is a diagnosis gap, not a wrong count. **Proposed correction (not applied
in block 23):** attribute the `Absent` rows to their own counter and name the
casebook in the refusal, so the operator sees which casebook did not reach the
destination. **Question:** confirm, or state whether an `Absent` casebook is
an outcome of its own in docs/03 §6.3.

---

## 2. Decisions taken without needing the owner

| # | Decision | Why | Where |
| --- | --- | --- | --- |
| D-01 | `cargo xtask ci` runs the policy of `deny.toml` **in house** when the `cargo-deny` binary is absent, reading `deny.toml` itself so the two cannot drift. The step prints that it did so. | `cargo-deny` is not installed and installing it needs a network fetch; a skipped step would be dishonest (docs/15 §2.2). | `crates/xtask/src/main.rs` |
| D-02 | `deny.toml` allows `MIT-0` and `BSD-1-Clause`. | They arrive through `constant_time_eq` (blake3) and `fiat-crypto` (curve25519-dalek ← ed25519-dalek); both are permissive, neither is restricted (docs/14 §9). | `deny.toml` |
| D-03 | `deny.toml` has `[licenses.private] ignore = true`. | The workspace's own crates are `UNLICENSED` and `publish = false`; there is nothing to check for them. | `deny.toml` |
| D-04 | The internal path dependencies carry `version = "0.1.0"`. | `wildcards = "deny"` in `deny.toml`; a path dependency without a version is a `*` requirement. | `Cargo.toml` |
| D-05 | `xtask` depends on `serde_json`, `blake3` and `toml`. | They are already workspace dependencies of the product; the recorded hashes are then the product's own BLAKE3. xtask is never linked into an executable that touches data. | `crates/xtask/Cargo.toml` |
| D-06 | Two steps of `cargo xtask ci` report **SKIPPED with the reason**: `vectors(verifier-py)` and `pdfa`. | `verifier-py` is Phase 5 (docs/15 §2) and no PDF/A report exists before Phase 5; veraPDF is not vendored (I10, docs/17). | `crates/xtask/src/main.rs` |
| D-07 | `schemas/ops.v1.json` is **not** written in Phase 0; it is written in Phase 3a, with the operations (D-74). | docs/20 defines it for the operations of Phase 3/4; writing an empty schema would be a false claim of coverage. | `schemas/` |
| D-08 | `parquet_layout.v1.json` has no `schema` property with a `const`; it carries `layout` instead. | It is an index of the Parquet layout, not a sealed artifact; the test allows exactly this one exception. | `schemas/parquet_layout.v1.json` |
| D-09 | `panic = "abort"` only in the release profile. | docs/14 §5.1 requires it for the shipped executables; the dev profile keeps unwind so the panic-hook tests can observe a panic (test 59). | `Cargo.toml` |
| D-10 | The CLI has exactly two commands, `preflight` and `audit verify`. | Phase 0 scope (docs/15 §2); every other method arrives with its phase and is refused with `METHOD_NOT_FOUND`. | `crates/crucible-cli/src/main.rs` |
| D-11 | The engine host is started **detached** by the CLI when it is not running. | One host per installation is the single writer of the project state (docs/01 §6.0); a CLI that needs the host must not require a service install in Phase 0. | `crates/crucible-cli/src/main.rs` |
| D-12 | GATE 0 evaluates #1, #2, #4, #5 and #11 as blocking. #9 is recorded as `Deferred` (blocking, evaluated at `run start`, Phase 2). #3, #6, #7, #8, #10, #12, #13, #15 and #16 are `Deferred` to Phase 7 and #14 to Phase 2. | Those are the only assertions whose inputs exist in Phase 0 (docs/04 §2). | `crates/crucible-engine/src/preflight.rs` |
| D-13 | The canonical CDE includes the `schema` tag (Q-27). | The file on disk is then the canonical CDE, and `contract_hash` is recomputable from it. | `crates/crucible-core/src/contract.rs` |
| D-14 | `crucible-core` gains a `csv` module: an RFC 4180 reader with a **declared** dialect (separator, quote, line ending, header, trimming). | Two crates that must not know each other read CSV — the SDS rules sheet (`load`) and, from Phase 2, the CSV source adapter (`pipeline`); one implementation cannot drift. docs/01 §3.1 does not list it. | `crates/crucible-core/src/csv.rs` |
| D-15 | The generic contract is read from **JSON only**; YAML is not accepted. | docs/14 §10 lists no YAML parser and the plan's inventory is the limit on dependencies. | `crates/crucible-load/src/generic.rs` |
| D-16 | The **Parquet** schema adapter and the **Excel** adapter of docs/05 §3 are not written in Phase 1. | The first needs a Parquet reader (Phase 2), the second the Excel source (Phase 6); the anti-over-engineering rule of docs/15 §1.2 forbids writing them "just in case". | `crates/crucible-load/src/file.rs` |
| D-17 | `sha2` is a dev-dependency of `crucible-load`. | docs/14 §10 lists it ("Hash (archive)"); the test compares the SHA-256 of the canonical design with the one the generator recorded. | `crates/crucible-load/Cargo.toml` |
| D-18 | The crate-graph step of `cargo xtask ci` uses an explicit table of allowed edges; a workspace crate that is not in the table fails the step. | Adding a crate must mean declaring its edges (docs/01 §2). | `crates/xtask/src/main.rs` |
| D-19 | `crucible-load` reads SQLite through `rusqlite`, already a workspace dependency of the engine. | No new dependency; read-only flags. | `crates/crucible-load/src/sql.rs` |
| D-20 | `crucible-core` gains a `parquet` module: a writer and a reader of the subset of `crucible.parquet_layout.v1` (PLAIN encoding, `UNCOMPRESSED`, `REQUIRED` columns, DataPage v1, one row group per `rows_per_group` rows, one page per `data_page_limit` bytes), and `cargo xtask ci` gains the step `parquet-pyarrow`, which writes a sample and reads it back with a real Parquet reader. The step reports **SKIPPED with the reason** when `CRUCIBLE_PYARROW_PYTHON` is not set. | `arrow`/`parquet` are not in the offline cache (Q-28) and the network is forbidden; a writer that only its own reader understands would be worthless, so the check against pyarrow is part of CI and cannot be silently skipped. docs/01 §3.1 does not list the module, as for D-14. | `crates/crucible-core/src/parquet.rs`, `crates/crucible-core/examples/write_parquet_sample.rs`, `tools/parquet_pyarrow_check.py`, `crates/xtask/src/main.rs` |
| D-21 | An XPT numeric variable is captured as `RAW_FLOAT`, always: the IBM System/360 hexadecimal float is converted to binary64 (mantissa rounded to 53 bits by the IEEE round-to-nearest rule, then scaled by an exact power of two). A value whose mantissa needs more than 53 bits is rounded — the only lossy step, forced by the format. | docs/02 §A.3.1 rule 4f allows `RAW_FLOAT` "or `RAW_INT` if the connector reads an integer without loss"; choosing one type keeps the digest of a cell independent of the value, and every value written by a SAS or ReadStat writer round-trips exactly. | `crates/crucible-pipeline/src/source/mapping.rs` |
| D-23 | `crucible-core` gains an `encoding` module with the closed set `utf-8`, `ascii`, `windows-1252`, `iso-8859-1`; the five bytes `windows-1252` leaves undefined (`0x81`, `0x8D`, `0x8F`, `0x90`, `0x9D`) **do not decode** (the cell is `RAW_BYTES` with `ENCODING_INVALID`) instead of being mapped to C1 control characters. | docs/02 §A.3.1 rule 5: a text that does not decode with the declared encoding is `RAW_BYTES`. Mapping an undefined byte to a control character would invent a value the source never had. Q-33. | `crates/crucible-core/src/encoding.rs` |
| D-24 | The CSV parser works on **bytes** (`parse_records`), and `CsvDialect::trim_fields` trims the ASCII space and the tab at both ends of a field, never Unicode whitespace. The escape is the RFC 4180 doubling of the quote and is not a free parameter; the dialect therefore declares six components (separator, quote, escape fixed, line ending, header, trimming) where docs/04 §1.0.1 lists five. | A source adapter must decode each field with the declared encoding itself, so that one field that does not decode does not lose the file (docs/02 §A.3.1 rule 5); Unicode whitespace belongs to the plan's `trim` (docs/21 §0.3). | `crates/crucible-core/src/csv.rs` |
| D-25 | `__phys` of an XPT row is `observation <n> of <file>` with the digits grouped in threes by a space, and the file name **as the package declares it** (`DM.xpt`, not lower-cased). A CSV row is `line <n> of <file>`; an SQL row is `rowid <n> of <table>`; a Parquet row is `row <n> of <file>`. | docs/02 §B.11 gives the XPT and CSV forms (`observation 39 870 of vs.xpt`); the grouping is reproduced literally, and the file name is the declared one so that the position is traceable. docs/02 §B.11 has no SQL or Parquet row: the rowid and the row number are the physical positions. | `crates/crucible-pipeline/src/source/{sas,csv_export,sqlite,parquet}.rs` |
| D-26 | `read_seq` is the 0-based index of the row in the delivery order of its object. | docs/04 §1.0.2 uses `read_seq` to break ties between rows that are identical byte for byte; a per-object 0-based index is deterministic and does not depend on the order in which objects are read. | `crates/crucible-core/src/source.rs` |
| D-27 | The number of observations of an XPT file is derived from the file length, the row length and the 80-byte padding of the data area: `rows = remaining / row_len`, the leftover must be fewer than 80 blank bytes, and an all-blank tail that fits a shorter reading is padding, not an observation. | XPORT v5 stores no row count (docs/25 §4.1 says so explicitly); the rule is the one the generator's own reader uses and it reproduces every declared row count of B_poor. | `crates/crucible-pipeline/src/source/sas.rs` |
| D-28 | Any failure to read A in GATE 1 is `EXTRACT_ABORTED` (exit code 2, `defect_class = structural`, no extract kept), and two checks stop GATE 1 with `EXTRACT_MISMATCH`: an ODM record with no XPT row, and a file that does not hold the rows its own `package.json` declares. | docs/25 §4.1 BP-01 expects `EXTRACT_ABORTED` with exit code 2 for a cut file and BP-02 expects `EXTRACT_MISMATCH` from the XPT/ODM check; docs/03 §5.5 has no other code for "GATE 1 could not read A". The declared count is checked as well because a lab transfer has no ODM records and a truncation at a record boundary would otherwise pass in silence. | `crates/crucible-pipeline/src/{consistency.rs,source/sas.rs}` |
| D-29 | An ODM `ItemGroupData` is attributed to the dataset whose declared item OIDs it contains; several or none is a refusal; an item group with no item falls back to the declared name of its `ItemGroupOID`. | The profile declares the mapping from XPT names to ODM items; a naming convention (`ItemGroupOID` = dataset name) holds in B_poor but not in XP-301 (Q-39). | `crates/crucible-pipeline/src/source/odm.rs` |
| D-30 | `crucible-pipeline` depends on `quick-xml` 0.39 (default features off) to stream CDISC ODM 1.3.2. | docs/14 §10 lists no XML parser and the ODM must be streamed (a 1.3 GB file cannot be a tree); `quick-xml` is in the offline cache, needs no network and has no transitive dependency beyond `memchr`. | `crates/crucible-pipeline/Cargo.toml` |
| D-31 | The source type → RAW type mapping is one table per connector, versioned, applied in one place (`source::mapping::decode`) and pinned by `tests/vectors/source_types.jsonl`. | docs/02 §A.3.1 rule 4c asks for exactly that: "a fixed table per connector, versioned and with vectors". A connector may not deliver a source type its table does not declare. | `crates/crucible-pipeline/src/source/mapping.rs`, `tests/vectors/source_types.jsonl` |
| D-32 | The digest of a package file in the extract manifest is **plain** BLAKE3 (`b3:`), streamed. | docs/20 §10.3 makes file-level digests integrity, verified without `K`; the "never plain" rule of docs/02 §A.6 is about the digest of a **cell**, where enumeration would invert a low-entropy field. | `crates/crucible-pipeline/src/source/profile.rs` |
| D-33 | The dialect of the side streams of a `generic_odm` package (comma, RFC 4180 quoting, LF, header) is declared by the **profile**, not sniffed and not read from the file. | docs/25 §6.2 fixes it for the package format; a CSV **source** still takes its dialect from the user's declaration (docs/04 §1.0.1) and a mismatch is a refusal. | `crates/crucible-core/src/csv.rs`, `crates/crucible-pipeline/src/source/profile.rs` |
| D-35 | The SQLite adapter opens the file read-only, begins **one** transaction and reads inside it; the declared isolation (`SNAPSHOT` or `REPEATABLE READ`) is recorded and a SQLite read transaction gives both. | docs/04 §1.0.1: "the whole extraction happens inside one read-only transaction with snapshot isolation". | `crates/crucible-pipeline/src/source/sqlite.rs` |
| D-36 | The tests that need `testdata/B_poor/source` are `#[ignore]`d and run by the new step `fixtures` of `cargo xtask ci`, which reports **SKIPPED with the reason** when the package is absent; the halves that need A_control or C_massive are `#[ignore]`d with the reason O-01 and are not run by any step. | The test sets' `source/` is regenerated and not committed (docs/25 §6.1, `.gitignore`), so a test that reads it cannot be part of `cargo test`; an ignored test is counted as ignored, and the step says what it did. | `crates/crucible-pipeline/tests/test_80_*.rs`, `crates/xtask/src/main.rs` |
| D-37 | The sorted runs of phase a are written in an **in-house length-prefixed binary format**, not Parquet. | No document specifies the format of the runs (docs/20 §8 says only `tmp\<job_id>\*.age`); the merge must read a run **row by row**, and `core::parquet::read` holds a whole file in memory. | `crates/crucible-pipeline/src/extract/run.rs` |
| D-38 | The temporary directory of GATE 1 is `tmp\<job_id>\` (docs/20 §8), not `tmp\<extract>\` (the GATE 1 table of docs/04). | docs/20 §8 is the normative layout; a job id is unique per attempt, so two attempts never share a directory. | `crates/crucible-pipeline/src/extract/mod.rs` |
| D-39 | The digest of a block (a leaf of the extract's Merkle tree) is `leaf(JCS({object, block, first_row, rows, col_digests}))`, where `col_digests` are the keyed column × block digests of docs/04 §1.4. | docs/20 §1.2.1 says the leaves are "the digest of each block" without defining it; the keyed content digests are the normative level (docs/20 §10.3), so a leaf that contains them changes exactly when the content changes. | `crates/crucible-pipeline/src/extract/blocks.rs` |
| D-40 | The manifest lists at most 1000 duplicate groups per object; the counts are always exact. | A manifest "carries only counts, keyed digests and addresses" (docs/20 §3) and must stay bounded; the counts are what a human decides on. | `crates/crucible-pipeline/src/extract/mod.rs` |
| D-41 | GATE 1 writes the packed coverage matrix with the reserved code `0` for every cell (Q-42). | Nothing is classified before the plan exists; a reserved code is used rather than inventing a disposition. | `crates/crucible-pipeline/src/extract/blocks.rs` |
| D-42 | The cell index stores `raw_kind` as an integer 0–8 in the order of docs/03 §3 (`NULL`, `EMPTY`, `WHITESPACE`, `TEXT`, `NUMBER`, `DATE`, `BOOLEAN`, `BINARY`, `ERROR`). | The Parquet subset has no dictionary or enum type; the order of the closed enum is the natural code. | `crates/crucible-pipeline/src/extract/blocks.rs` |
| D-43 | The coverage matrix is stored **column-major** and run-length encoded. | The dispositions decided per column (consumed, dropped, deferred) then become one run per column and block; row-major would give one run per row for the same data and would not fit the budget of test 26. The encoder is measured at 10⁹ cells in the unit test. | `crates/crucible-pipeline/src/extract/blocks.rs` |
| D-44 | The exact tables of the profile (distinct values, shapes, tokens, comparison forms) are written in files of at most 1 000 000 rows each, and the manifest lists them. | `core::parquet::write` takes whole columns in memory; a bounded file keeps the memory of the writer bounded while the table stays exact (docs/04 §1.5.1). | `crates/crucible-pipeline/src/extract/mod.rs` |
| D-45 | When a sort key is declared, phase a spills each run in **both** orders (by declared key and by canonical row bytes). | Whether the declared key is unique is known only after the last row of A is read, and the order of docs/04 §1.0.2 depends on it; the merge cannot re-sort a run. | `crates/crucible-pipeline/src/extract/mod.rs` |
| D-46 | The extract directory is named by the hexadecimal form of `extract_hash` (Q-40). | `b3:<base64url>` is not a legal Windows path component. | `crates/crucible-pipeline/src/extract/mod.rs` |
| D-47 | The leaves of the extract's Merkle tree are ordered by object name (bytes) and then by block number. | docs/20 §1.2.1 orders the leaves "by block number"; block numbers restart per object (docs/02 §B.3), so the object name is the tie-break that makes the order total. | `crates/crucible-pipeline/src/extract/mod.rs` |
| D-48 | The Parquet golden vector of test 61 is stored in hexadecimal in `tests/vectors/parquet_golden.jsonl`. | The anti-data hook refuses `*.parquet` in the repository (docs/14 §3); the bytes are the reference, the file extension is not. | `tests/vectors/parquet_golden.jsonl` |
| D-49 | The Parquet reader refuses a file whose `crucible.layout` is not `crucible.parquet_layout.v1`, a file without that metadata, and any other key-value metadata. | docs/20 §0: "an unknown version is rejected"; docs/20 §10.2: the only key-value metadata is `crucible.layout`. | `crates/crucible-core/src/parquet.rs` |

| D-50 | `run.lock` is taken by the **coordinator job** (`run.start`, Phase 4), not by `run.create`. Phase 2 implements the file, the run-scope assertion #9 and the refusal; test 68 drives the lock through `crucible_engine::run::RunLock`, the API `run.start` will call. | docs/04 GATE 0 #9: "one active coordinator job per project"; a project may hold many runs, only one of them with a coordinator job running. | `crates/crucible-engine/src/run.rs` |
| D-51 | The run-level GATE 0 runs at **`run start`**, not at `run new`: `run.create` does not evaluate it, and `preflight.run --run <id>` exposes it now. | docs/22 §8.3 says so explicitly ("run-level GATE 0 checks #6, 9, 10 run here"); docs/04 and docs/22 §2.1 name `run start (crucible run new …)`, which conflates the two commands. The end-to-end sequence is the most concrete. | `crates/crucible-engine/src/host.rs` |
| D-52 | `project.json` is written as JCS **without** a signature; `PROJECT_CREATED` carries its hash; the host validates it against `schemas/project.v1.json` before every write. | docs/20 defines no schema for it (Q-31) and no signature; the chain is what makes the recorded hash evidence. | `crates/crucible-engine/src/project.rs`, `schemas/project.v1.json` |
| D-53 | GATE 0 #14 requires `4 × estimate + min_free_disk_bytes`; the estimate is the sum of the sizes of the regular files of the declared source directory. | docs/04 GATE 0 #14 asks for "4 × the estimated size of A"; docs/14 §2 gives the margin. Only **sizes** are read, so no byte of A is read before the gate is green (H-178). A source that cannot be listed fails the assertion; a project that declares no source defers it. | `crates/crucible-engine/src/host.rs`, `preflight.rs` |
| D-54 | The extract manifest is sealed by the host **in place** right after GATE 1 publishes it. | The seal adds only the `signature` field, which `extract_hash` ignores like every artifact of docs/20 §0.1: the content of the extract does not change, and sealing twice gives the same bytes. | `crates/crucible-engine/src/host.rs` |
| D-55 | `contract.snapshot` is recorded as a `PRECONDITION_CHECKED` event of GATE 0 #6, with the contract hashes in `data`. | docs/20 §1.1 has no event kind for a contract snapshot, and an artifact that changes project state with no chain entry would be unauditable. | `crates/crucible-engine/src/host.rs` |
| D-56 | `project.json` records the absolute path of the project's configuration; `extract` refuses another file and `preflight` reads it. | The project's declarations live in that file (Q-45) and GATE 0 #14 needs its `[source]`. | `crates/crucible-engine/src/project.rs` |
| D-57 | The source profile is declared **once**, in `[project].source_profile`, and recorded in the extract manifest. | docs/04 §1.0.1 and docs/22 §1.1 both name it; two declarations could diverge. | `crates/crucible-core/src/config.rs` |
| D-58 | The memory budget of one sorted run of GATE 1 is `profile_mem_bytes / 2`. | docs/04 §1.0.2 does not name it; the profile's own budget is the nearest declared value. | `crates/crucible-engine/src/host.rs` |
| D-59 | The run-scope GATE 0 re-evaluates the project-level assertions. | They are cheap, and a machine that stopped being safe between the extract and the run must not be able to run. The manifest keeps its sixteen assertions. | `crates/crucible-engine/src/preflight.rs` |
| D-60 | A refusal that carries `EXTRACT_MISMATCH` or `LOOKUP_UNRESOLVED` exits with **2**, not 1. | docs/03 §13 maps both reason codes to "gate stopped — a finding that requires a decision" (which run, which extract, which key). | `crates/crucible-core/src/error.rs`, `ids.rs` |
| D-61 | `datasets[].label` is accepted by the package reader and carried into the extract manifest's object entry. | The regenerated A_control declares it (Q-50); a declared annotation is not lost, and the XPT header keeps its own label. | `crates/crucible-pipeline/src/package.rs`, `extract/mod.rs` |
| D-62 | The column role `lab` is the seventh of the reader's vocabulary. | The regenerated C_massive declares it for the lab-transfer dataset (Q-50); an unknown role is still refused. | `crates/crucible-pipeline/src/package.rs` |
| D-63 | `K_idem` belongs to the domain: the first project of a domain creates its material, a later project of the same domain imports it; `DigestKeys::from_project_and_domain_key` takes it instead of deriving the domain from `K`. | docs/02 §A.7 and H-175: two projects of one domain must upsert the same records. Escrow is Phase 7 (G-16). | `crates/crucible-core/src/hash.rs`, `crates/crucible-engine/src/keys.rs` |
| D-64 | `preflight.run` succeeds as a method and carries the gate's own exit code in `result.exit_code`, which the CLI returns. | JSON-RPC has no "error with a result": the manifest must reach the caller, and the scripting contract of docs/14 §1.1 needs exit 8 when a blocking assertion fails. | `crates/crucible-engine/src/host.rs`, `crates/crucible-cli/src/main.rs` |

| D-65 | The transformer's native regular-expression engine is the `regex` crate (default features off: `std`, `perf`). | docs/21 §0.4.1 names "Rust `regex`" as the native engine of the translator; docs/14 §10 lists no regex engine, and the crate is in the offline inventory with no network dependency. The transformer never hands the rulepack's text to the engine: only the translated pattern. | `crates/crucible-pipeline/Cargo.toml`, `src/transform/regex_dialect.rs` |
| D-66 | A rulepack `detect` pattern anchored at both edges is matched against the whole value; an unanchored pattern is a containment test; `regex_extract` is always whole-value. | Q-52: docs/21 §0.4 says "always against the whole value" while the regenerated text rules need containment. The mode is a pure function of the pattern, so the three implementations cannot diverge. | `crates/crucible-pipeline/src/transform/regex_dialect.rs` |
| D-67 | The exact binary64 → decimal algorithm of docs/21 §0.5.1 uses an **in-house** arbitrary-precision unsigned integer (`BigUint`: `u32` limbs, schoolbook multiplication, binary long division). | The algorithm needs `m · 2^E · 10^d` with `E` up to 971, which does not fit in `u128`, and no big-integer crate is in the offline inventory of docs/14 §10. The implementation is covered by the mandatory vectors of §0.5.1. | `crates/crucible-pipeline/src/transform/biguint.rs` |
| D-68 | `cast(to = int)` is **exact** when the fraction is zero (`42.0` → `42`); when precision would be lost the plan must declare `rounding`, and without it the operation returns `ERROR` with `PLAN_INADEQUATE`. | docs/21 §3: the grammar of text → int admits a fractional part and `rounding` is "mandatory if precision can be lost"; a silent rounding would be an undeclared loss (docs/04 §2.11). An earlier version of this note said the operation refused every fraction; the vectors of docs/21 §3 showed that this contradicted the grammar and the behaviour was corrected before the commit. | `crates/crucible-pipeline/src/transform/ops.rs`, `tests/vectors/ops.jsonl` |
| D-69 | `cast` gains the optional parameter `utc` (Q-53). | docs/21 §3 requires the value to be moved to offset 0 for a field with `tz_semantics = UTC` and names no parameter; the plan compiler sets it from the contract. | `crates/crucible-pipeline/src/transform/ops.rs` |
| D-70 | `map_enum` gains `target` and `resolve_ref` gains `required` (Q-54). | The reason code of a missing enum value and the refusal of a `NULL` key depend on the destination, which only the contract knows. | `crates/crucible-pipeline/src/transform/ops.rs` |
| D-71 | A SAS datetime whose value has **sub-nanosecond** precision is refused (`OUT_OF_RANGE`). | `parse_timestamp` declares no rounding, so a value that cannot be represented exactly at nanosecond resolution is not truncated in silence; the RAW layer and the shadow keep it. | `crates/crucible-pipeline/src/transform/ops.rs` |
| D-72 | The unscaled decimal of a `constant` travels as **text** (`{"kind":"decimal","scale":2,"v":"250"}`), and so do the decimal values of `tests/vectors/ops.jsonl`. | An exact decimal of up to 38 digits does not survive every JSON path: `serde_json::Value` keeps what does not fit `i64`/`u64` as a binary64, and a UI parses JSON numbers as binary64. | `crates/crucible-pipeline/src/transform/ops.rs`, `schemas/ops.v1.json`, `tests/vectors/ops.jsonl` |
| D-73 | `parse_date` and `parse_timestamp` build **one candidate per rule** of the plan's list, in order; the first candidate wins unless a rule declared as conflicting (`ambiguity.conflicts_with`) gives a different value. A serial rule applies to a number only and a text rule to text, so a mixed list such as `["sas_date_1960", "date-dmy"]` works. The rulepack's `sas_date` and `sas_datetime` rules are honoured (epoch, unit, zone as declared), and a rule whose parse kind does not fit the operation is a plan error. | docs/21 §4: "each rule is tried in order; the first one whose `detect` matches the whole value wins". A serial rule that "matched" a text would otherwise abort the column, and a rulepack rule that declares its own epoch, unit or zone must not be second-guessed by a built-in of the same name. | `crates/crucible-pipeline/src/transform/ops.rs` |
| D-74 | `schemas/ops.v1.json` describes **one operation object** (the `op` of a plan step) as a `oneOf` over the 17 operations, each branch with `additionalProperties: false`; it carries no `schema` tag because it is embedded in a plan. The validator gained the root reference `#` (`key_ops` recurses). | The schema must be able to refuse a parameter that no operation declares, and an operation object is not a sealed artifact of docs/20 §0. | `schemas/ops.v1.json`, `crates/crucible-core/src/schema.rs`, `crates/crucible-core/tests/schemas_docs20.rs` |
| D-75 | A mapping is auto-approved only when its `expected_conformance_bp` is **10 000**. | docs/04 §2.13 item 3 says "expected conformance ≥ threshold" and names no threshold; the most conservative reading is that an auto-approved mapping leaves no cell uncovered (P2). | `crates/crucible-pipeline/src/plan/compile.rs` |
| D-76 | `trim.side` and `normalize_case.mode` are **optional** in the wire form, with the defaults of docs/21 §2 (`both`) and §6 (`ascii`); `schemas/ops.v1.json` follows. | docs/20 §2 and docs/13 §11 write `{ "op": "trim" }` without `side`; a mandatory parameter would make the documented examples invalid. | `crates/crucible-pipeline/src/transform/ops.rs`, `schemas/ops.v1.json` |
| D-77 | `plan_hash` is a **plain** BLAKE3 over the JCS of the plan without `pairs[].policies`, `pairs[].policy_hash` and `signature`; `policy_hash` is the plain BLAKE3 of `JCS({pair, policies})`. | docs/20 §2 defines both; the plan carries no cell value, so the keyed digest of docs/02 §A.6 does not apply (as for the extract manifest, D-32). | `crates/crucible-pipeline/src/plan/model.rs` |
| D-78 | A `resolve_ref` **does not compile for an EDC target**, and the reference-cycle check of docs/04 §2.8 walks only the edges whose objects are not loaded with `upsert`. | docs/21 §16: with an EDC target "a child is placed under its parent by the structural key, and a missing parent is `HIERARCHY_INCOMPLETE`, not `ORPHAN_REFERENCE`"; docs/04 §2.8: a cycle "between objects whose load mode is not `upsert`". | `crates/crucible-pipeline/src/plan/compile.rs` |
| D-79 | The compile refuses a chain that cannot produce the format of its destination field (docs/04 §2.8, docs/23 §4), including a `Time` or `Binary` field (G-25) and a date field whose `unknown_parts` does not match `partial`. | The value formats are normative and a plan that cannot produce them must fail before touching data. | `crates/crucible-pipeline/src/plan/compile.rs` |
| D-80 | `[semantics]` gains two **optional** keys: `rule_coverage_min_bp` (9500, Q-60) and `max_new_items_per_study` (10, docs/23 §3.4). A configuration that does not declare them keeps working. | docs/14 §2's example lists neither (G-24); a new setting must not break an existing configuration. | `crates/crucible-core/src/config.rs`, `config/crucible.toml` |
| D-81 | The assignment problem is the square `(c + f) × (c + f)` matrix: the `c` columns of A and one dummy row per field, the `f` fields and one dummy column per column of A. A column may take its own dummy for `s_min_assign_bp`; a dummy row takes the field it stands for at 0; every other pair is impossible. The solver is the shortest-augmenting-path form of the Hungarian algorithm over `i64`, and the canonical walk of H-83 fixes one column at a time, re-solving the remaining problem and keeping the first candidate that still reaches `S*`. | docs/04 §2.6 asks for Jonker–Volgenant "padded to square with dummy nodes" and for the canonical solution; one dummy column per column is what lets every column stay without destination. | `crates/crucible-pipeline/src/gate2/assign.rs` |
| D-82 | The type matrix of docs/05 §5 is a function `conversion(source, target)`; a column of mixed types is never a direct conversion, and `Binary` is forbidden in both directions. | docs/05 §5 is normative and says that "Binary is never mapped to a typed field"; the mixed case is not in the table and the conservative reading never lets it be direct. | `crates/crucible-pipeline/src/gate2/scoring.rs` |
| D-83 | The mapping-template reader accepts **both** wire shapes: the one `docs/20` §11.3 and `schemas/mapping_template.v1.json` declare (`structure` as an object keyed `"<dataset>→<form>"`, `items[]`, `form_set[]`, `rulepack_seed`, `approved_exclusions[]`) and the one `docs/13` §11.1 shows (`structure[]`, `entries[]`, `form_set` as a string, `rulepack` as `"<name>@<version>"`, `not_mapped[]`). The shape that was read is reported. | The two documents contradict each other and no H-number reconciles them; the **generated templates of `testdata/` use both** (`B_poor` writes the `docs/13` shape, `A_control` and `C_massive` write the `docs/20` shape), and the golden `EXPECTED.json` files are the reference. Reading both is reversible: neither shape is rewritten. | `crates/crucible-pipeline/src/gate2/template.rs` |
| D-128 | In the design checks of docs/04 section 4.8, the **unit component** of a unit item is validated against the unit codelist and its **value component** as a number at the item's scale; the value of a unit item is never looked up in a codelist. | The first version resolved the field to the unit field whenever the component was `:unit` and then compared *every* component of a `UnitCodelist` item against the unit codelist: the value `80` of `VSORRES_DIABP` was reported as `CODELIST_CODE_UNKNOWN`, 3 150 false defects over A_control. It is the D-117 lesson (a unit item has two components) applied to the checks. | `crates/crucible-pipeline/src/gate4/checks.rs` |
| D-129 | The GATE 4 report is canonicalised with `crucible_core::jcs`, so **every object key is ASCII**: a pair name is written `A -> B` (`ascii_key`), and `build` returns a `Result` instead of swallowing the JCS error. | JCS refuses a non-ASCII key (`JcsError::NonAsciiKey`) and the pair names carry a real arrow. The first version used `unwrap_or_default()` on the JCS error, which produced **empty bytes** and a report that looked valid; a digest of empty bytes is a silent lie. | `crates/crucible-pipeline/src/gate4/report.rs` |
| D-130 | The integration test of the report asserts `checks.clean()`: a run whose design checks find a defect cannot pass GATE 4. | The first version asserted only `rows > 0` and `coverage_failures.is_empty()`, so it passed **with 3 150 defects** — the same vacuous pass that test 98 had before its strict assertions. Every defect of these checks is a defect of ours (code 3, docs/04 section 4.8). | `crates/crucible-pipeline/tests/test_gate3_b_poor.rs` |
| D-131 | Test 97 no longer asserts that C_massive marks entries `scale_from_source`; it asserts the invariant (a decimal cast carries a scale **or** the entry is marked) and guards it with `decimal_casts > 0`. | The spelling is a property of the test set, not of the engine: the H-256 templates start every `RAW_FLOAT` column with a cast that carries the scale of the design item and mark nothing, so the old assertion failed against data the owner is regenerating. The invariant and its anti-vacuity guard are kept. | `crates/crucible-pipeline/tests/test_97_template_first.rs` |
| D-132 | `verifier-py` is a separate Python package under `verifier-py/`, written against the specification and checked against the pinned vectors; it shares no code with the crates and implements **BLAKE3 itself** (plain, keyed and `derive_key`), because no `blake3` module is installed and nothing may be fetched. | The verifier must be runnable by a third party on a machine with no network and no wheels. A shared helper would not be an independent implementation, and `hashlib` has no BLAKE3. | `verifier-py/crucible_verifier/blake3.py`, `hashes.py` |
| D-133 | The Phase 5 verifier covers the canonical encoding, the digests, the key derivation, the Merkle tree, the regex dialect, the **three operations** `identity`, `cast` and `parse_date`, the B <-> A closure and the report digest. The 95 vectors of the other fourteen operations are reported as `skipped`, never as a pass. | docs/15 section 2 puts the 17 operations in Phase 6. Reporting a skipped vector as verified would be a lie; the runner prints `checked` and `skipped` separately. | `verifier-py/crucible_verifier/vectors.py`, `ops.py` |
| D-134 | The engine writes a `crucible.lineage_evidence.v1` file next to the closure: the RAW cells of A, the rows of B and the plan's source map. The verifier recomputes every digest, every leaf and the root from it, and compares only the root. | docs/04 section 4.9 requires two independent computations of `lineage_root_ab`. Reading the engine's leaves would not be independent, and the extract and B are Parquet the verifier cannot read without pyarrow (Phase 6). A float travels as its **bits** and an exact decimal as text, so no conversion can change it. | `crates/crucible-pipeline/src/gate4/lineage.rs`, `verifier-py/crucible_verifier/lineage.py` |
| D-135 | The verifier prints the Unicode version it ships and the one the evidence declares, and `check_unicode_version` refuses when they differ; the vector run says so in a note instead of pretending. | docs/02 A.5b: the verifier never uses the interpreter's `unicodedata` without checking `unidata_version`. The engine pins `18.0.0` and this interpreter ships `15.0.0`; the vectors pin their expected bytes, so a divergence shows as a failed vector, but a real evidence package needs vendored tables (Phase 6). | `verifier-py/crucible_verifier/canonical.py`, `__main__.py` |
| D-136 | `cargo xtask ci` step 4 now runs `verifier-py` over the vectors **and** the five tests of `test_113_verifier_lineage.rs` with the same interpreter (`CRUCIBLE_VERIFIER_PYTHON`, or `python`). A named interpreter that does not start is a **failure**; only an unset variable and no `python` at all skips, with its reason. | The step used to be skipped as "Phase 5". A skip that passes silently would hide the whole verification; naming an interpreter that cannot start is an operator error, not an environment gap. | `crates/xtask/src/main.rs`, `crates/crucible-pipeline/tests/test_113_verifier_lineage.rs` |
| D-137 | The Phase 6 verifier implements **all seventeen operations** of docs/21 and reproduces the 193 vectors of `ops.jsonl`; the runner reports a vector it does not implement as `skipped`, never as a pass. | Phase 5 delivered `identity`, `cast` and `parse_date`; docs/15 section 2 puts the full verifier in Phase 6. The port follows the Rust semantics exactly, including the reason codes, the `Sentinel`/`Empty`/`Whitespace` classification and the exact decimal arithmetic. | `verifier-py/crucible_verifier/ops.py`, `rulepack.py`, `vectors.py` |
| D-138 | The **Excel and ODBC sources of Phase 6 are not implemented**: `calamine` and `odbc-api` are not in `Cargo.lock`, nothing is vendored and the machine has no network, so the crates cannot be fetched. The gap is recorded, not papered over. | docs/15 section 2 lists them in Phase 6 and docs/14 section 10 names the crates. Implementing an XLSX reader (ZIP + inflate + XML) and an ODBC driver from scratch is not a substitute for the declared dependencies, and an untested one would be worse than none. | `IMPLEMENTATION_NOTES.md` section 5 |
| D-139 | The age decryptor of `verifier-py` is written in **pure Python** (X25519, ChaCha20-Poly1305, HKDF-SHA256, HMAC-SHA256, scrypt from `hashlib`, Bech32) and the engine writes age with the **reference `age` crate** (docs/14 section 10). `tests/vectors/age.jsonl` is written by the engine and read by `verifier-py`, so the vectors are **interoperability with the reference implementation**: the header, the X25519 stanza, the header MAC, the STREAM payload and its chunking, and the refusal of a tampered header, a tampered payload and a wrong identity. **Not covered:** `verifier-py`'s own encryptor (CRUCIBLE never writes age from Python) and its **scrypt** path, for which no reference file is pinned. | docs/14 section 10 asks for an own decryptor tested with the official age vectors and with engine files; the engine files now exist and are written by the reference crate. `cryptography` is not installed and is not needed. | `crates/crucible-core/src/age.rs`, `crates/crucible-core/examples/emit_age_vectors.rs`, `verifier-py/crucible_verifier/age.py`, `tests/vectors/age.jsonl` |
| D-140 | The A → B → V closure (docs/04 section 5.13) binds, for every cell of V the reconciliation compared, the structural key, the column, the digest of the value read back, its class (`EQUAL` or `RULE_EFFECT`) and the cell of B it comes from; a value that is neither equal nor a classified rule effect **blocks the closure**. The engine and `verifier-py` compute the root independently. | The pre-load closure (`lineage_root_ab`) does not see V. The leaf carries the digest of the **text read from the extract**, which the verifier recomputes from the evidence, so the root binds what V holds and how it compares. A mismatch must not be closable: docs/04 section 5.13 sends it to the corrective path. | `crates/crucible-pipeline/src/gate4/readback.rs`, `gate4/lineage.rs`, `verifier-py/crucible_verifier/lineage.py` |
| D-141 | A template may write the natural key's columns bare (`SUBJID`) **or already qualified** (`LB.SUBJID`); the builder qualifies a column only when it is not already qualified. | The regenerated A_control template writes `natural_key: ["LB.SUBJID", "LB.VISIT", "LB.LBTESTCD"]`. The builder prefixed the dataset again, so every column became `LB.LB.SUBJID`, no column was usable, the table was left without a key and **the plan did not compile** (`the table LB declares no natural key`). The reader already accepted `structure` as an object keyed by pair (docs/20 section 11.3); only the qualification was wrong. | `crates/crucible-pipeline/src/gate2/build.rs` |
| D-84 | Three operation spellings the generated templates use and docs/21 does not are **normalised on input**: `cast.to = "integer"` → `"int"` (docs/21 §3), `parse_date.partial = "none"` → the parameter is removed so the default `error` applies (docs/21 §4), and `normalize_unit.analyte = "<name>"` → `{ "fixed": "<name>" }`. The plan CRUCIBLE writes is always canonical. | docs/21 §3 and §4 are normative for the vocabulary and the templates are inputs; a reader that refused them would make the golden sets unusable, and a writer that emitted them would make the plan unreadable by `verifier-py`. The template file is never edited. | `crates/crucible-pipeline/src/gate2/template.rs` |
| D-85 | `cast.scale = "source"` is **not** a scale of docs/21 §3. The reader removes it and marks the entry; the builder resolves the scale against the destination field's declared precision, or against the column's maximum observed scale when the field declares none. A plan never carries `"source"`. | The generated templates write it for the `VS` value items; a plan step must carry an integer scale or it does not compile. Resolving to the destination's precision is the reading that cannot lose precision silently. | `crates/crucible-pipeline/src/gate2/template.rs` |
| D-86 | An entry whose chain leaves the **closed operation vocabulary** of docs/04 §2.11 is **not applicable**: it is listed with its reason and its source columns go to scoring and then to the triage. CRUCIBLE never edits the template. | docs/20 §2: "every parameter outside this file is refused". Refusing the whole template would make a study unusable; applying an operation outside the vocabulary would break the contract with Auditor 2 and `verifier-py`. | `crates/crucible-pipeline/src/gate2/template.rs` |
| D-87 | `null_map.sentinels` accepts the spellings `global`, `sentinels.toml`, `rulepack:sentinels/global` and `rulepack:sentinels/per_column/<column>`, and normalises them to `global` or the column key. The builder resolves `global` to the column's own list when the rulepack declares one. | docs/20 §2 writes `rulepack:sentinels/per_column/LBLOC.LBDTC` and the generated templates write `sentinels.toml`; docs/21 §8 defines the parameter as "the sentinel list: `global` or `"<object>.<column>"`". A column with its own list must not silently fall back to the global one. | `crates/crucible-pipeline/src/gate2/template.rs` |
| D-88 | The rulepack loader accepts the spellings the generated rulepacks use: `detect.kind = "sas_numeric"` as an alias of `numeric`; `parse = { kind = "replace", to = "-" }` as the `replace` table of docs/13 §3; `parse.kind = "sas_datetime"` without `unit`/`zone` (defaults `seconds` / `site`); `parse.kind = "date"` with `month` as an alias of `month_names`; and `\uXXXX` in the regular-expression dialect as an alias of `\x{XXXX}`. | `C_massive`'s rulepack uses all of them and `B_poor`'s does not; docs/13 §3 does not pin the wire form of a rule file. `\uXXXX` is a literal code point, not a property escape, so it stays inside the closed subset of docs/21 §0.4. | `crates/crucible-pipeline/src/transform/{rulepack,regex_dialect}.rs` |
| D-89 | A template entry whose `source` is `{ "constant": true }` is a **constant mapping** with no source column; an entry whose `target.component` is `"unit"` supplies the **unit component** of an item and is kept apart from the column mappings; an entry whose `target.union_tag` is declared is restricted to the pair of that `union_tag`. | The generated templates write all three shapes and the plan model already carries a `constant` operation, `part_targets` (Q-59) and the `union_tag` (H-54); reading them as column mappings would drop the constant or duplicate the item. | `crates/crucible-pipeline/src/gate2/template.rs` |
| D-90 | GATE 2 reads the extract, never A again: the per-column summary of `profile/<object>.parquet`, the exact distributions of shapes and comparison forms, the table of distinct values and the snapshot. The **clear value of a distinct value is not stored in the profile** (docs/04 §1.5.1 keeps only its keyed digest, its count and the ordinal of the first row that carries it), so the reader resolves each entry by reading the snapshot at `first_row_ordinal`. | That is exact by construction, needs no digest key, and is the route docs/04 §8.2 prescribes ("the rulepack is applied once per distinct value with its count"). | `crates/crucible-pipeline/src/gate2/read.rs` |
| D-91 | `coverage_ppm` of the dry run is `(cells explained by the plan) × 10⁶ / (cells of A)`, where a cell is explained when its mapping produced a value, or when its column was triaged with a proof. | docs/20 §2 says only "the coverage of A, in parts per million"; docs/04 §8.2 defines the coverage of a **chain**. Counting the triaged cells keeps a study with many `NO_INFORMATION` columns from looking badly covered, and never counts a cell twice. | `crates/crucible-pipeline/src/gate2/dryrun.rs` |
| D-92 | `crucible-pipeline` has a **dev-dependency** on `crucible-load`, and the `crate-graph` step of `cargo xtask ci` checks the **product** edges only (`kind != "dev"`). | docs/01 §2 governs what a shipped executable links; a test that needs the real design of V_vault must read it through the contract adapters, and a dev-dependency links nothing into a binary. | `crates/crucible-pipeline/Cargo.toml`, `crates/xtask/src/main.rs` |
| D-93 | The natural key of a table the template does not declare is the extract's declared key when it is unique; otherwise the structural key's source columns. A candidate key of the extract whose columns are neither mapped nor structural (a technical column, for instance) is **not** used. | docs/04 §2.8 requires every natural-key column to be mapped or part of the structure, and to not be dropped; a key over a dropped column would make the plan uncompilable. | `crates/crucible-pipeline/src/gate2/build.rs` |
| D-94 | A column consumed by the **structural key** is not triaged and not dropped: its cells are `consumed` by the key (docs/03 §2.1). A column whose triage class is `CLINICAL` is **not** in `dropped` either: with an EDC target a dropped column must be `NO_INFORMATION` or `SPONSOR_DECLINED`, so clinical information with no item goes to the design change of H-249. | The compile refuses a natural-key column that is dropped, and refuses a dropped column of an EDC target without one of those two outcomes. | `crates/crucible-pipeline/src/gate2/build.rs` |
| D-95 | A column that holds **one** value on every row is proven `REDUNDANT` by the constant function, verified on 100 % of the rows, even when the template declares no function for it. | docs/23 §3.5's `REDUNDANT` needs "a declared deterministic function of `MAPPED` columns"; a constant is a function of nothing, the proof is exact, and the golden `EXPECTED.json` of C_massive classifies `STUDYID`, `FORMOID`, `IGOID`, `FORMSEQ` and `IGSEQ` that way. A function of any other kind is never assumed. | `crates/crucible-pipeline/src/gate2/{build,triage}.rs` |
| D-96 | **Superseded by D-144 and D-145.** The chain used to be completed with the declared defaults the compile requires: a `cast` to `int`/`decimal` got `rounding = HALF_EVEN`, `decimal_sep = '.'` and `group_sep = none` when the template omitted them; a text operation at the head of a chain was dropped for a column that is not text; a `RAW_FLOAT` column got a `cast` in front when its first operation could not accept a float. **The rounding default is removed** (docs/21 section 3, H-257: the engine never supplies a `rounding` the plan did not declare) and a `RAW_FLOAT` chain is never completed with a `cast` in front (docs/21 section 0.2). The `decimal_sep`/`group_sep` completion and the dropping of a text operation at the head of a non-text column stay: they do not change a value. | `crates/crucible-pipeline/src/gate2/build.rs`, `crates/crucible-pipeline/src/transform/ops.rs` |
| D-97 | A destination that does not distinguish an empty string from null gets its `null_map` **before** the operation that produces the field's format, never after it. | The compile requires the last operation to be the producer of the field's format (docs/04 §2.8) and requires `EMPTY` not to reach a field that does not distinguish it from null; only that placement satisfies both. | `crates/crucible-pipeline/src/gate2/{build,propose}.rs` |
| D-98 | `cast` also accepts `to = "date"` and `to = "time"`. `to = date` takes the calendar date of an INSTANT in the instant's own offset (a zoneless instant keeps its seconds as written) and is lossy; `to = time` writes `HH:mm` on a 24-hour clock from an INSTANT in its own offset, or validates a TEXT that already holds `HH:mm`. Any other input is `TYPE_MISMATCH`. The `format` parameter is accepted only as `HH:mm` next to `to = time` and is not carried in the plan. | docs/21 section 3 lists `text`, `int`, `decimal`, `bool` and `instant`, and no operation of the closed list turns an INSTANT into a DATE or into a time of day; yet the generated template of B_poor writes `parse_timestamp` + `cast to date` onto `LB.LBDAT` and `trim` + `cast to time` onto `VS.VSTIM`, and docs/13 section 11.3 requires the template to reproduce the golden outcomes (`EXPECTED.json` expects 9411 T1 rows of LB and 348 of VS). Refusing the entries leaves `LBDAT` with no mapping at all, which does not compile. This is a deviation from docs/21 section 3. | `crates/crucible-pipeline/src/transform/ops.rs`, `crates/crucible-pipeline/src/gate2/template.rs` |
| D-99 | A chain that ends with `map_enum` names an enum table **bound to the study**: `<table>@<mapping_id>`, narrowed to the entries the mapping's sources produce. `build` returns the bindings in `enum_bindings`; the engine assembles them next to the template's tables and the compile and the dry run read them from `Tables`. | A template table is shared by every item of a form set (`vs_unit_to_code` holds mmHg, beats/min, C, F, kg and cm) while a unit codelist of the design holds one or two codes; docs/04 section 2.8 refuses a value the plan can write that the design does not have, so an entry no row of this study reaches must not make the plan uncompilable. The binding is exact: the entries kept are the ones the chain's prefix produces from the distinct values of the sources. | `crates/crucible-pipeline/src/gate2/build.rs` |
| D-100 | A mapping the compile refuses with `PICKLIST_VALUE_ABSENT` is **not** pruned: GATE 2 lists the codes in `codelist_extensions` and the plan does not compile until the design change that adds them is applied (docs/04 section 2.14, H-249). A mapping refused for any other reason is removed, and each of its sources that no other mapping consumes becomes a `new_item`. | The value is never dropped by a CRUCIBLE role (docs/04 section 2.14); pruning the mapping would silently lose the other values of the column, and the source stayed `mapped` so it was not triaged either. | `crates/crucible-pipeline/src/gate2/build.rs` |
| D-101 | A template entry whose target declares `component = "unit"` becomes a mapping whose target is `<item>:unit`, the unit cell of B (docs/05 section 1.6.3, docs/20 section 2). The compile resolves it to the item, requires it to be a `UnitCodelist` and checks the codes against the item's unit codelist; the dry run classifies a missing code as `PICKLIST_VALUE_ABSENT`. | The plan schema has no `unit` property on a mapping (`additionalProperties: false`), while docs/20 section 2 names the cell `<item>:unit`; a second mapping onto the item itself would be refused by the duplicate-target check of docs/04 section 2.8. | `crates/crucible-pipeline/src/gate2/build.rs`, `crates/crucible-pipeline/src/plan/compile.rs`, `crates/crucible-pipeline/src/gate2/dryrun.rs` |
| D-102 | A column of the source profile's closed technical list is never a candidate for an item (docs/23 section 3.5). The dry run uses the multi-input chain runner, counts each cell of A **once** even when several mappings consume it, and counts the cells of the columns no mapping consumes (structural key, triage, design change) and of a dataset with no pair as explained. | A technical column carries no clinical information and mapping it produced 9615 spurious T5 rows; a column consumed twice (`LBDTM` onto `LBDAT` and `LBTIM`) was counted twice, which made `coverage_ppm` exceed 10^6. This supersedes D-91. | `crates/crucible-pipeline/src/gate2/build.rs`, `crates/crucible-pipeline/src/gate2/dryrun.rs` |
| D-103 | The exhaustive search of docs/23 §3.4 step 1 scores **every item of every form** of the design against the column and keeps the five closest with the exact reason each was rejected, from the closed list of docs/20 §11.7. The reason is decided in a fixed order: `hard_gate`, `form`, `codelist`, `length`, `cardinality`, `score_below_min`. | docs/20 §11.7 lists the reasons but not their precedence; the golden `DC-B_poor-01.json` rejects `AE.AEACN` (a codelist) with `codelist` and `AE.AESER` (a checkbox) with `score_below_min`, and `CM.CMINDC` (a codelist of another form) with `form`, so `form` and `codelist` outrank the score. | `crates/crucible-pipeline/src/gate2/search.rs` |
| D-104 | `triage.proof_hash` of `crucible.design_change.v1` is **always** a `b3-digest`, also for a `CLINICAL` column: it is the digest of the class, the three checks, whether a person reclassified the column and the rows that were checked. `change_id` is `dc_<n>` as `schemas/design_change.v1.json` declares. | The schema requires `proof_hash` with `format: b3-digest` for every class, so a `CLINICAL` column cannot leave it null; docs/20 §11.7's example writes `DC-C-01`, which the schema's `^dc_[0-9]+$` does not accept. The machine-checkable contract wins and the document validates. | `crates/crucible-pipeline/src/gate2/design_change.rs` |
| D-105 | The design change is drafted from `BuildOutcome::new_items` and `BuildOutcome::codelist_extensions`, one document per source dataset, and the study is refused with `DESIGN_GAP_TOO_LARGE` **before** anything is written when the total is over `max_new_items_per_study`. A review is one item at a time, the proposer cannot approve, a rejection must name a destination and an item is reviewed once. | docs/23 §3.4 and docs/20 §7.2 (`design_change.propose`, `design_change.review`); drafting a document and then refusing it would leave an artifact on disk for a study that is `BLOCKED`. | `crates/crucible-pipeline/src/gate2/design_change.rs` |
| D-106 | The **event group** of the structural key is derived from the **design** when the template does not declare it: an event belongs to exactly one event group (docs/05 §1.6.2), so the component is a `constant` when the event is a constant and a second `map_enum` over the design's `event → event group` table when the event is derived. The table is returned in `enum_bindings` as `design_event_to_group`, next to the tables bound from the template. The natural key is decided against the sources of the **derived** structure. | The generated templates declare `event` for every dataset but `event_group` only for `DM`; the previous fallback used the `EVENTOID` column, which does not exist in `LB` (its event comes from `VISIT`) and is empty in the log forms `AE` and `CM`, so every row of those pairs was `HIERARCHY_INCOMPLETE`. Deriving the group from the design is a declared fact, not a guess about the data, and it keeps the operation inside the closed vocabulary. | `crates/crucible-pipeline/src/gate2/build.rs` |
| D-107 | A mapping with **no source column** is a `constant` (docs/21 §15): GATE 3 applies its chain to an empty input list instead of the queue runner, which requires at least one value. A `constant` structural component takes no input either. | The plan model expresses a constant as a mapping with `source: []`, and the queue runner of `run_chain_inputs` refuses an empty queue with `PLAN_INADEQUATE`; without this the constant items (`LBSRC`) and the constant components of the structural key would never be written. | `crates/crucible-pipeline/src/gate3/transform.rs` |
| D-108 | The coverage of a pair is computed **per row and per column** over the whole object: a cell of a column no mapping consumes is `dropped`, a cell of a held row takes the disposition of its row, and any other cell of a consumed column is `consumed`; a consumed cell whose row is neither in B nor held is a **hard error** (test 3). The digest is over the packed 4-bit codes in `(row, column)` order. | docs/04 §7.1 states the invariant but not the iteration order; the order must be fixed for the digest to be reproducible, and the error must name the cell that has no outcome. | `crates/crucible-pipeline/src/gate3/coverage.rs` |
| D-109 | The natural key of a table may contain a column of the source profile's closed technical list. The extract's only candidate key for `AE` is `RECORDID`, a technical column, which D-93 refused because the compile requires every natural-key column to be mapped or part of the structure. A technical column is carried by the provenance path (`source_id`) and by the audit archive join key (docs/02 section B.11), and its cells are outside the cell accounting (D-102), so it may be the key. | docs/21 section 0.6 rule 3 breaks the ties of `assign_sequence` with the natural key of A and asserts that it is unique; a structural key of `(SITEID, SUBJID)` is not, and every AE occurrence of a subject collapsed into one form instance. | `crates/crucible-pipeline/src/gate2/build.rs`, `crates/crucible-pipeline/src/plan/compile.rs` |
| D-110 | `assign_sequence` is computed over the **union** of the sources of a destination object, never per pair. `transform_object` transforms every pair of the form and numbers them together; `transform_pair` is a wrapper that returns the outcome of the named pair. The rule of a row is the rule of its own pair. | docs/21 section 0.6 numbers the rows of B inside a parent instance; two pairs that write the same form (`LB` and `LBLOC`) numbered their item groups independently and produced `DUPLICATE_IN_PACKAGE` at the load. | `crates/crucible-pipeline/src/gate3/transform.rs` |
| D-111 | The three levels are not numbered the same way. An **event group** and a **form** are containers that hold many rows: a non-repeating container gives `1` to every row inside it, and a repeating one numbers the **instances** (the rows that share the declared order), falling back to the natural key and the `union_tag` when the declared order cannot tell them apart. An **item group** occurrence is one row of B: a non-repeating item group gives `1` to the first row of its parent instance and `DUPLICATE_ROW` to the others, and a repeating one numbers the rows `1..n`. A row whose inputs are in `ERROR` takes no sequence and does not shift the others (docs/21 section 0.6 rule 7). | docs/21 section 0.6 rule 2 says "a second row in the same parent instance is `DUPLICATE_ROW`"; read literally at the event-group level it would reject every AE row but the first of a subject, and the vendor's key model addresses a form instance by `form_seq`, not by a row. | `crates/crucible-pipeline/src/gate3/transform.rs` |
| D-112 | `order_by` is an **INTERP input of the source**: the value is the item a mapping writes for the column, or the initial value of the RAW cell when no mapping consumes it. The plan declares one rule per **repeating** level of the design; the template's rule supplies the order of the level it names, and a repeating level the template does not name is ordered by the natural key. | docs/21 section 0.6 defines `order_by` as "source columns after their operations" and rule 3 fixes the final tie-break as the natural key and the `union_tag`. The previous build forced the declared level to `item_group` whenever the form repeated, which discarded the `form` rule of AE and CM. | `crates/crucible-pipeline/src/gate2/build.rs`, `crates/crucible-pipeline/src/gate3/transform.rs` |
| D-113 | A partial date whose parts are **all known** must be a real date: `parse_date` with `partial: un` rejects `2025-02-31` with `OUT_OF_RANGE` instead of writing an impossible date to a date item. | docs/21 section 4.1 defines a partial date as one with *unknown* parts written `UN`; a known day that does not exist in the month is an invalid date, and the vault's loader refused it with `DATE_INVALID`. | `crates/crucible-pipeline/src/transform/ops.rs` |
| D-114 | The unit component of an item is validated against the field that **carries** it (`unit_field`), not against the value field. | The unit codelist is the unit field's own; validating against the value field made the check vacuous. | `crates/crucible-pipeline/src/gate3/transform.rs` |
| D-115 | The **design sink** applies the wire form of a design change (the document `vaultsim apply-design-change` consumes), not the full document of docs/20 section 11.7. `gate2/design_sink.rs` refuses the whole change, writing nothing, on a wrong schema, study or base version, an already-applied identifier, an unknown or already-existing name, a `required` item, an approval without the sponsor's external sign-off, and any removal or alteration of an existing element; the new casebook version is the current one plus one. | docs/23 section 3.6 defines the *effect* of the sink; the wire form is fixed by the target double, and the two implementations must agree item for item, which the integration test checks against the design the double publishes. | `crates/crucible-pipeline/src/gate2/design_sink.rs` |
| D-116 | A row of B whose **casebook already exists** in the destination is held at GATE 4 with `DEST_COLLISION` and is not written to the package: `PackageRequest.existing_casebooks` carries the target's casebooks as `<site>|<subject>` and `PackageOutcome.collisions` returns the held rows. | docs/23 section 2.1 and the B_poor oracle (`SPN-03`): the casebooks already in the target are the record and are never overwritten; the vendor's loader would silently skip them, which hides the collision. | `crates/crucible-pipeline/src/gate4/package.rs` |
| D-117 | A **unit item** holds two components and they are read back differently: the value is a number at the item's scale, the unit is a code. `readback_normalize` takes the component, and the extract column of the unit is `<ITEM>__UNIT`, the layout the package writes. | docs/21 section 2.4 says a `Number, unit value` is parsed at the item's scale and a `Codelist, unit code` is compared as the code, but does not name the two components; reading the unit column as the value column made every unit item of `VS` a mismatch. | `crates/crucible-pipeline/src/gate4/readback.rs` |
| D-118 | A `Date` item whose design allows unknown parts is read back as **text** validated against the partial-date grammar (`yyyy-MM-dd`, `yyyy-MM-UN`, `yyyy-UN-UN`), never as a date. | docs/21 section 2.4: "Read as text and validated against the partial-date grammar"; an imputed or numeric value is not normalised away. | `crates/crucible-pipeline/src/gate4/readback.rs` |
| D-119 | The items a rule of the design writes come from **two** places: `StudyDesign::rules` (the SDS, empty without one) and the targets the design file's own `rules[]` declares, exposed by `crucible_load::cde::read_rule_targets`. Either classifies a difference as `RULE_EFFECT` (H-229). | `StudyDesign::rules` stays SDS-only by docs/05 section 1.6.5, but the CDE-like file declares its rule targets and the target double runs them; without them the 3 `AGE` values rule R01 recomputed would be reported as migration mismatches. | `crates/crucible-load/src/cde.rs`, `crates/crucible-pipeline/src/gate4/readback.rs` |
| D-120 | The load that the reconciliation reads back runs the target's rules (`vaultsim load-package --rules on`). | The target double deactivates its rules during a load and runs them once after it; without `--rules on` no derived item is computed and the reconciliation cannot see a rule effect at all. | `crates/crucible-pipeline/tests/test_gate3_b_poor.rs` |
| D-121 | A `crucible.rulepack_seed.v1` (the compact rulepack a template may carry next to it) is **expanded** into a rulepack directory and read by the same loader (`crucible_pipeline::transform::seed::expand`). A seed is never interpreted twice: one date rule becomes one rule file, a sentinel becomes an entry of `sentinels.toml`, a unit conversion becomes one `[[unit]]` entry of `units.toml`. | docs/13 section 2 defines the rulepack as a directory; A_control's template carries a seed instead, and two readers for the same rules could drift. Expanding keeps one reader and one set of semantics. | `crates/crucible-pipeline/src/transform/seed.rs` |
| D-122 | `split_instant` is a **template shorthand**, not one of the 17 operations of docs/21 section 1, and is expanded at template parse time into the closed vocabulary: `date` becomes `cast to date`, `time_hh_mm` becomes `cast to time`, and the entry becomes one entry per destination field with the shared prefix chain. An unknown part name makes the entry inapplicable and listed, never silently dropped. | The A_control template declares `split_instant` with `into: ["date", "time_hh_mm"]` and two targets; docs/21 section 1 closes the operation list and says the plan must not carry an operation outside it. The expansion keeps the closed list and preserves the data (D16). | `crates/crucible-pipeline/src/gate2/template.rs` |
| D-123 | A **constant entry** that names no `union_tag` is a constant of the **form** and belongs to every source of that form. A constant that names a `union_tag` belongs only to that source (H-54). | H-54 makes `union_tag` part of the identity of a united source, but the A_control template declares `LB.LBSRC` as a constant with no `union_tag`; binding it to no pair would drop a required item. | `crates/crucible-pipeline/src/gate2/build.rs` |
| D-124 | A chain that leaves **several** outputs writes every one of them to its own destination field: `run_chain_outputs` returns all the values the queue holds, and the transformer writes output `i` to target `i`. A mismatch between the number of outputs and the number of targets is a `PLAN_INADEQUATE` defect on the row. | `run_chain_inputs` returned `Value::Error` when several outputs were left and said "the caller handles the parts of a `split`", but the caller wrote only the first target: every part of a `split` but the first was lost, which D16 forbids. | `crates/crucible-pipeline/src/gate2/propose.rs`, `crates/crucible-pipeline/src/gate3/transform.rs` |
| D-125 | The design items a template declares in `not_mapped_design_items` are never candidates of the assignment. | A_control's template declares `AE.AEONGO`, `CM.CMONGO`, `MH.MHONGO`, `DM.BRTHDAT`, `LB.LBCLSIG`, `LB.LBREASND`, `LB.LBSTAT` as not mapped; without the exclusion the assignment gave them a source column, and the run wrote `STUDYID`'s value into `AEONGO` — a wrong value in the target, not just a missing one. | `crates/crucible-pipeline/src/gate2/template.rs`, `crates/crucible-pipeline/src/gate2/build.rs` |
| D-126 | A seed's `detect` is a **detection** pattern; the expander wraps a trailing bare year token in a capture group so that the rule can read its three parts. A pattern that neither captures the year nor ends in a bare `\d{4}` is left alone and the rule reports `PLAN_INADEQUATE` on the first value. | The A_control seed writes `^(\d{2}|UN) (JAN|…) \d{4}$`, whose year is outside a capture group; `parse_date` reads the parts from three groups in the order of `order`, and a rule with two groups returns `PLAN_INADEQUATE`. Guessing which token is the year would be worse than reporting it. | `crates/crucible-pipeline/src/transform/seed.rs` |
| D-127 | A study's `study_bindings.json` supplies the lookup tables the template names in `study_bindings` (`visit_to_event`, `visit_name_to_event`); `template::study_binding_tables` turns them into enum tables. | The A_control template maps `LB.VISIT` and `QS.EVENTOID` through those tables to derive the event; without them every row of `LB`, `QS` and `VS` was `HIERARCHY_INCOMPLETE`. | `crates/crucible-pipeline/src/gate2/template.rs` |

### The A_control vital signs (H-256): the diagnosis was wrong, the engine had the defect

The earlier reading is **retracted**. It said the defect was in the test data
and that the engine must not change. Both were wrong, and the owner corrected
them (docs/19 section 12.12, H-256 and H-257).

**What the files say.** In `testdata/A_control/source/VS.xpt` the six
vital-sign columns `SYSBP`, `DIABP`, `PULSE`, `TEMP`, `WEIGHT` and `HEIGHT` are
`ntype = 2`, **character**, and the only numeric variables of the three sets are
the repeat keys `EVENTSEQ`/`FORMSEQ`/`IGSEQ` and `LB.LBDTM`. The extraction never
classified the vital signs as `RAW_FLOAT`: the XPT reader maps `ntype` 1 to
`RAW_FLOAT` and `ntype` 2 to `RAW_TEXT`, and a test now pins that
(D-143). `trim` before `cast` is therefore correct, and the cast of their text
at the item's scale is **exact** (`SYSBP` 0 decimals, `TEMP`/`WEIGHT`/`HEIGHT`
1), so no `rounding` is needed and docs/21 section 3 forbids inventing one.

**What the engine did wrong.** The template entry of a unit item declares the
columns it covers (`source.columns` = the value column and the unit column) and
the unit component is a mapping of its own. The value chain consumed the first
column, the leftover `RAW` stayed in the queue, and the runner returned it as a
second **output** (turning it into `ERROR`): `outputs (2) != targets (1)`
produced `PLAN_INADEQUATE` on the value target and held all 8 211 rows of `VS`.
That is D-142, and it is fixed: a leftover `RAW` is not an output, a `constant`
consumes nothing, and `source[]` keeps only the columns the chain consumes.

**What else the owner ordered (H-257).** `cast` gains `to = date` and
`to = time` with `format = HH:mm` and `seconds`; the engine never supplies a
`rounding` the plan did not declare (D-144, B_poor BP-19 is an error); only the
serial rules may be the first operation of a `RAW_FLOAT`; and a `RAW_FLOAT`
used only as a structural key sorts by its exact binary64 value (D-145).

**Test 98 has not been re-run**: `testdata` is being regenerated and the owner
asked for no test against it until he says so. What was verified without
`testdata`: 295 unit tests, the 8 lineage tests and 155 operation vectors in
both implementations.

---

## 3. Facts of the specification confirmed on this platform

| # | Fact | Source |
| --- | --- | --- |
| C-01 | `ERROR_PIPE_CONNECTED` is **535**; 233 is `ERROR_PIPE_NOT_CONNECTED`. | docs/19 §8 |
| C-02 | `ImpersonateNamedPipeClient` succeeds only when the client opened the pipe with `SECURITY_SQOS_PRESENT \| SECURITY_IDENTIFICATION`. | docs/19 §8, docs/20 §7.1 |
| C-03 | `LookupAccountSidW` lives in `windows_sys::Win32::Security` (not in `…::Security::Authorization`). | docs/19 §8 |
| C-04 | `unicode-normalization` 0.1 reports `UNICODE_VERSION = 18.0.0`, which is the version `config/crucible.toml` pins. | docs/02 §A.3 |
| C-05 | `GetNamedPipeServerProcessId` plus the image check of that process is enough for the client to refuse a squatter on the pipe name. | docs/20 §7.1, H-174 |
| C-06 | CRUCIBLE's JCS reproduces, byte for byte, the canonical form the Python generator records: `SHA-256(JCS(cde.json))` equals the `design_sha256` of `testdata/V_vault/EXPECTED.json`. | docs/25 §2.8, docs/02 Part C |
| C-07 | The CDE-like file of V_vault carries what the plan's `StudyDesign` does not: the study label, an event's `has_date` and `window`, a codelist's `source`, the `ct_submission_value` and `nci_code` of its entries, a unit codelist's `default`, and a rule's `function`, `params` and `message`. None is carried into `crucible.cde.v1`; the vendor file keeps them. | docs/25 §2.8, docs/20 §11.6 |

---

## 4. Gaps found in the specification (not blocking)

| # | Gap | Consequence |
| --- | --- | --- |
| G-01 | docs/15 has no per-phase reading map, although H-252 promises one. | The phase scope was taken from docs/15 §2 and the test table of §4; a reading map would make it verifiable. |
| G-02 | The leaf order of the lineage Merkle tree is undefined (H-251). | `schemas/lineage.v1.json` carries the root but the order is decided in Phase 7; it must be fixed before `verifier-py` computes the same root. |
| G-03 | docs/15 §2.2 step 4 asks for the vectors "with Rust **and** with `verifier-py`" in every CI run, but `verifier-py` does not exist before Phase 5. | The step reports SKIPPED with the reason; the Rust half runs. |
| G-04 | The plan reuses the name `SinkKind` for two different enums: `Direct \| Package` (docs/05 §2) and the seven sinks (docs/05 §4). | Both exist with the names the plan gives them, in `core::sink` and `core::taxonomy`; `mode_of` maps one to the other. |
| G-05 | docs/04 §1.0.1 lists declarations CRUCIBLE cannot yet honour: Excel sheets and range, Excel date system, and the connector type mapping of an ODBC source. | `[source]` carries encoding, time zone, connector, isolation, CSV dialect, sort key and `source_freeze_ref`; the Excel declarations arrive with the Excel source (Phase 6). |
| G-06 | The extract manifest's `source_freeze_ref` is a declaration by a person; nothing in GATE 1 can verify that A did not change. | GATE 5.1 re-takes the fingerprint (docs/04 §1.0.3); Phase 2 records the declared freeze and the fingerprint (row counts per dataset and the digest of every package file). |
| G-07 | Only UTF-8 ODM files are read. | `quick-xml` without its `encoding` feature needs `encoding_rs`, which is not in the offline cache; the XML declaration must say UTF-8 or say nothing, and another encoding is refused with that reason. The test sets are UTF-8. |
| G-08 | The CSV, SQLite (without a rowid) and Parquet source adapters hold their rows in memory. | `core::csv` parses whole text, `core::parquet::read` returns the file, and a SQLite statement cannot be held in a struct without a self-referential borrow. The MVP source is `generic_odm` (streamed); a CSV source at the scale of docs/15 §5 needs a streaming reader first. |
| G-09 | The **block writer** materialises one block in memory (snapshot, cell index, pre-classification and coverage). | `core::parquet::write` takes whole columns. A block of 1 M rows × 50 text columns can exceed 1 GB (docs/04 §1.1 says so); the SLO of docs/15 §5 needs a row-group-at-a-time writer. The blocks of the test sets are far smaller. |
| G-10 | `tmp\` holds twice the sorted runs when a sort key is declared (D-45, Q-44). | The order is known only after the last row; GATE 0 #14's factor of 4 must cover it. |
| G-11 | The extract's artifacts that carry cell values (`snapshot`, `profile`) are unencrypted in Phase 2. | Q-29: `age` is not available offline. The manifest declares `unencrypted = true`, and the layout and call sites are already the encrypted ones. |

| G-12 | `contract.snapshot` reads the **EDC design contract** only (`cde.json`, with the SDS when the identity declares one). The object contracts of `sink_file`, `sink_sql`, `sink_generic` and `sink_vault_objects` arrive with their phases. | Phase 2's target is Vault EDC (docs/23 §3); the other adapters of Phase 1 have no snapshot method in docs/20 §7.2.3. |
| G-13 | `goto --remote-id` is refused with that reason: it needs the identity ledger of Phase 7. | docs/02 §B.9: the remote id is only known after a load. |
| G-14 | `extract --previous` and `run new --scope delta` are refused with that reason: they need the extract diff of docs/22 §4.2 (Phase 7). | The diff is the input of a delta run; producing it silently would be worse than refusing. |
| G-15 | The pinned mapping template is recorded in `project.json` but its library is not read. | `templates\` is Phase 11 (docs/24 §4). |
| G-16 | `K_idem` is created and imported, but **not** put in escrow. | docs/14 §4.3's escrow is Phase 7. |
| G-17 | `source.fingerprint` (the read-only re-check of GATE 5.1) is not implemented; GATE 1 records the fingerprint in the extract manifest and in `EXTRACT_WRITTEN`. | docs/04 §1.0.3 asks for the re-check at GATE 5.1, which is Phase 7. |
| G-18 | `extract.start` runs GATE 1 **synchronously** inside the host and answers with the `job_id` and the result. | docs/20 §7.5 wants a `job_id` at once and progress by notification; the job registry, `job.progress` and `job.cancel` belong to the long-running gates of Phase 4 and 7. |
| G-19 | The reader of a **previous** layout version does not exist: test 61 asks for the golden file to be read "with version N and N−1", and there is no N−1 in the repository. What is verified: the content digests do not depend on the bytes of the file (same content, other bytes, same digests) and a file of another layout is refused. | The first release of `crucible.parquet_layout.v1` is this one; a compatibility test against N−1 becomes possible with the second version. |
| G-20 | **Closed (H-258).** The IANA database is not available offline (Python's `zoneinfo` has no data, no `tzdata` package, no time-zone crate in the inventory of docs/14 §10), so the three implementations now embed the **same pinned rules** (`crates/crucible-core/src/tz.rs`, `verifier-py/crucible_verifier/tz.py`, version `2025b`) instead of reading the tzdata of the machine; `tests/vectors/tz.jsonl` is the arbiter (35 vectors, Rust and Python). | A named zone, `zone = site` (H-258) and `on_gap`/`on_fold` now resolve. The table is a declared **excerpt**: a zone it does not hold, and a local time before the first year a rule covers, are refused (`PLAN_INADEQUATE` for a zone of the plan, `OUT_OF_RANGE` for a zone that comes from the site's table) — see D-160. |
| G-21 | The Unicode version of the **simple case mapping** is not pinned: `normalize_case(mode = unicode_simple)` uses the toolchain's one-code-point mapping, while docs/02 pins the Unicode version for NFC and for the whitespace set. | The three implementations can only agree if they embed the same table; the manifest must declare the Unicode version of the case table before `verifier-py` reproduces the same values. |
| G-22 | The operation vectors of `tests/vectors/ops.jsonl` are run by **Rust only**. | `verifier-py` is Phase 5 (docs/15 §2); the `vectors(verifier-py)` step reports SKIPPED with the reason (D-06). |
| G-23 | The `[semantics]` example of docs/14 §2 lists neither the coverage threshold of test 11 (`rule_coverage_min_bp`), nor `max_new_items_per_study` (docs/23 §3.4), nor the expected-conformance threshold of docs/04 §2.13. | The two settings exist as optional keys with their documented defaults (D-80); the conformance threshold is read as "no uncovered cell" (D-75). |
| G-24 | No operation of the closed list of docs/04 §2.11 produces **binary bytes**, and docs/05 §5 says the target's `Binary` type "accepts no mapping from A in v1": a `Binary` destination field cannot be mapped and the plan does not compile. An EDC `Time` item is **not** affected: docs/05 §5.1 gives it TEXT `HH:mm` in B, produced with `regex_extract`. | A source that must reach a `Binary` field needs an operation outside the closed list, which only the owner can add. |
| G-25 | The check "a combination of **dependent picklists** impossible according to the contract's dependencies" (docs/04 §2.8) is not implemented. | `ContractField.depends_on` carries the dependencies, but the plan has no representation for a combination of picklist values yet; the check arrives with the mapping screens of Phase 8. |
| G-26 | GATE 3 classifies `HIERARCHY_INCOMPLETE` but not `KEY_CONFLICT`, `ORPHAN_REFERENCE` or `DUPLICATE_ROW`, which need the uniqueness of the structural key across the pair and the parents of B. | B_poor's oracle counts 6 LB rows (BP-06), 6 SV and VS rows (BP-09, BP-10) and 2 AE rows (BP-07) that way; GATE 3 holds 109 rows of 10 676 where the oracle implies about 53 before the scripted decisions. | `crates/crucible-pipeline/src/gate3/transform.rs` |
| G-27 | `crucible.design_change.v1` is not written: `build` returns `new_items` and `codelist_extensions`, which are the input of the proposal, but no document is produced and no review is implemented (tests 104, 105, 107). | docs/23 section 3.4 and docs/20 section 11.7. | `crates/crucible-pipeline/src/gate2/build.rs` |
| D-142 | **The real cause of the held A_control `VS` rows.** A template entry declares the columns of the item it covers (`source.columns` = the value column and the unit column), and the unit component is a mapping of its own. The value chain consumed only the first column, the leftover `RAW` stayed in the queue, and the runner returned it as a second **output** (turning it into `ERROR`), so `outputs (2) != targets (1)` produced `PLAN_INADEQUATE` on the value target and held all 8 211 rows. Now a leftover `RAW` is **not** an output (it is a source this chain does not read, docs/04 section 2.11), a `constant` consumes nothing, and the builder keeps in `source[]` only the columns the chain consumes (`propose::sources_consumed`). | The earlier diagnosis was wrong twice: the columns are not `RAW_FLOAT` (they are `ntype = 2`, character) and the engine does not refuse a missing `rounding` on them (the cast is exact for their text). The defect was the queue semantics of a multi-column entry. | `crates/crucible-pipeline/src/gate2/propose.rs`, `crates/crucible-pipeline/src/gate2/build.rs`, `crates/crucible-pipeline/src/gate3/transform.rs` |
| D-143 | The **header type** of an XPT variable decides the RAW type (docs/02 A.3.1 rule 4c): `ntype` 1 is numeric and arrives as `RAW_FLOAT`, `ntype` 2 is a character and arrives as `RAW_TEXT`. A test reads the header of a synthetic dataset and asserts both the type and the cell. | The owner's check of the written XPTs: in A_control the six vital-sign columns are `ntype = 2`, and the only numeric columns of the three sets are the repeat keys `EVENTSEQ`/`FORMSEQ`/`IGSEQ` and `LB.LBDTM`. The extraction never classified the vital signs as `RAW_FLOAT`; the test pins the rule so that it cannot regress. | `crates/crucible-pipeline/src/source/sas.rs` |
| D-144 | **No default rounding** (docs/21 section 3, H-257): the engine never supplies a `rounding` the plan did not declare. A text or decimal that would lose digits is `ERROR` (`OUT_OF_RANGE`); trailing zeros beyond the scale are not extra precision; a `RAW_FLOAT` to `int` must be integral, else `TYPE_MISMATCH`, and is never truncated. B_poor BP-19 (`37.25` into a scale-1 item) is an error, and the vectors pin it. | The old default silently rounded, which docs/21 forbids; the three vectors that encoded `PLAN_INADEQUATE` for a missing rounding now encode `OUT_OF_RANGE`. | `crates/crucible-pipeline/src/transform/ops.rs`, `verifier-py/crucible_verifier/ops.py`, `tests/vectors/ops.jsonl` |
| D-145 | The H-257 changes of docs/21: `cast` gains `to = date` and `to = time` with `format = HH:mm` (mandatory for `time`) and `seconds` (`error` by default, `truncate` lossy); the `split_instant` expansion of D-122 emits them; only the serial rules (`excel_serial_*`, `sas_date_1960`, `sas_datetime_1960`) may be the first operation of a `RAW_FLOAT`; and a `RAW_FLOAT` used **only** as a structural key sorts by its exact binary64 value, with no cast and no decimal conversion. | docs/21 sections 0.2, 0.6 and 3 as amended by H-257. The schema and the vectors follow the document, not the other way round. | `crates/crucible-pipeline/src/transform/ops.rs`, `crates/crucible-pipeline/src/gate2/template.rs`, `crates/crucible-pipeline/src/gate3/transform.rs`, `schemas/ops.v1.json`, `tests/vectors/ops.jsonl` |
| D-146 | The vectors of an operation that reads a rulepack are checked by a **second, rulepack-free runner** in Rust and in `verifier-py`; without a rulepack those vectors are reported as **skipped**, never as a pass. | `testdata` is regenerated and may be absent; the semantics of docs/21 must stay checkable in both implementations while it is. | `crates/crucible-pipeline/tests/vectors_ops_without_rulepack.rs`, `verifier-py/crucible_verifier/vectors.py` |
| D-147 | **The Excel connector (Phase 6).** The text of a workbook arrives already decoded, so rule 5 cannot apply to it: the connector **refuses any declared encoding that is not `utf-8`** instead of guessing. The declared date system (`1900` / `1904`) is **recorded and never applied**: every number of the workbook, dates included, is captured as the binary64 Excel stores (rule 4) and converting a serial is a plan operation. An empty cell is `RAW_NULL`; a text of length 0 is a text (rule 4e); a boolean is `RAW_BOOL`; an error cell is `RAW_ERROR` with its literal, so the cell exists with its address (rule 6); a date stored as ISO-8601 text is `RAW_TEXT` (rule 4b). The declared range is `<sheet>!<cell>:<column><row \| *>` and is never clipped: the header row of the declaration must be a non-empty text, which is what refuses a declaration wider than the data. | docs/04 section 1.0.1 declares the sheet, the range and the date system, and docs/02 rule 4 fixes the serial; nothing in the documents says how a text that the reader already decoded meets rule 5, and refusing is the conservative answer. | `crates/crucible-pipeline/src/source/excel.rs`, `crates/crucible-pipeline/src/source/excel/tests.rs` |
| D-148 | **The ODBC type mapping (Phase 6).** One connector `odbc` with one table, because the ODBC types are common to every dialect: an integer that fits `i64` is `RAW_INT`; an integer outside `i64` is `RAW_DECIMAL` with scale 0 (rule 3); an approximate number is `RAW_FLOAT` (D13); an exact decimal is `RAW_DECIMAL` **at the scale its column declares**, parsed exactly from the text the driver delivers, and a decimal that does not fit `i128` at that scale, or a column whose scale is outside 0-38, is `RAW_BIGDEC` in canonical ASCII; a narrow text column uses the **declared encoding** (rule 5); a wide (UTF-16) column is `RAW_TEXT` as UTF-8 whatever the declaration says (rule 4b), and UTF-16 code units that are not valid text are `RAW_BYTES` with `ENCODING_INVALID`; a binary column is `RAW_BYTES`; an SQL `BIT` is `RAW_BOOL`; a `DATE`, `TIME` or `TIMESTAMP` is the **literal the driver delivers** (rule 4b), exactly like an Excel or SAS serial. A decimal is never truncated: more digits than the scale are accepted only when the extra digits are zeros. **Every buffer is nullable**, whatever the driver declares for the column. The rows are pushed to a sink instead of a `RowStream`, because an ODBC connection borrows its environment and a stream that owned both would need a self-referential struct. | docs/04 section 1.0.1 gives the connector `odbc-sqlserver` and sends the mapping to docs/02 A.3.1; the dialect only decides the isolation statement, so one table serves SQL Server, Oracle, PostgreSQL and MySQL. Converting a SQL date in the adapter would be interpretation, which docs/04 section 1.0.1 reserves to the plan. | `crates/crucible-pipeline/src/source/odbc.rs`, `crates/crucible-pipeline/src/source/mapping.rs` |
| D-149 | **The ODBC read transaction.** Autocommit is off for the whole read and the declared isolation is set with the statement of the declared dialect: SQL Server `SNAPSHOT` / `REPEATABLE READ`; PostgreSQL and MySQL map `SNAPSHOT` to `REPEATABLE READ`, which **is** snapshot isolation there; Oracle issues no statement, because its reads are snapshot-consistent by default. A driver that **cannot** open a transaction does not stop the read: the connector issues no isolation statement and reports `single_transaction = false`, which is the risk docs/04 section 1.0.1 asks to record in the extract manifest. | docs/04 section 1.0.1: the whole extraction happens inside one read-only transaction with snapshot isolation, and when the engine does not support it the risk is recorded. `odbc-api` 30.1 exposes no transaction-isolation attribute, so the isolation is set with a statement of the declared dialect. | `crates/crucible-pipeline/src/source/odbc.rs` |
| D-150 | **The ODBC driver is recorded, and the end-to-end test is opt-in.** A driver applies the **locale of the machine** when it converts a value: the 64-bit Microsoft Access Text Driver read `12.34` as `1234` on this machine, whose decimal separator is a comma, and returned `NULL` for a date it could not parse. The connector therefore records the name and version of the driver the connection string names, so an extract is reproducible only with the same driver. The end-to-end test (`#[ignore]`, run with `-- --ignored`) uses that text driver, needs no server, and pins only values whose reading does not depend on the locale; it passes here. It is **not** part of `cargo xtask ci`: docs/14 section 7 says the ODBC drivers are an external dependency that can block. | docs/15 Phase 6 asks for SQL over ODBC for SQL Server, Oracle, PostgreSQL and MySQL, none of which exists on this machine; the text driver exercises the real ODBC path (connection, statement, buffers, indicators, type mapping) without a server. | `crates/crucible-pipeline/src/source/odbc/tests.rs` |
| D-151 | **The source type table is generated and pinned per connector.** `tests/vectors/source_types.jsonl` is now written by `cargo run -p crucible-pipeline --example emit_source_type_vectors`, which enumerates a fixed list of inputs and **fails** when a pair of the table has no vector; the 25 lines that existed are reproduced byte for byte and 26 were added (51 in total, 38 entries of the table). The test that pins the table no longer pins its total length but the number of entries of **each** connector, so that changing the table of a connector forces a version bump of that connector (rule 4c). | docs/02 A.3.1 rule 4c wants a fixed, versioned table with vectors; a total-length pin would let one connector grow while another shrank. | `crates/crucible-pipeline/examples/emit_source_type_vectors.rs`, `tests/vectors/source_types.jsonl`, `crates/crucible-pipeline/src/source/mapping.rs` |
| D-152 | **The interface is a separate crate graph** (`ui/`, docs/10 section 22). Tauri 2 pulls `tokio`, which `deny.toml` bans in the engine's graph; the interface is a client of the local named pipe and never opens a socket (docs/14 section 7 gives it a firewall rule like any other executable), so its graph is audited apart in `ui/deny.toml` and `cargo xtask deny` keeps auditing only the engine. The logic lives in `crucible-ui-core` (the JSON-RPC client over a transport trait, the view models, the state catalogue of docs/10 section 20.1 and the inventory of the acceptance criteria of section 33); the shell is `crucible-ui`. | docs/14 section 10 lists `tauri` among the dependencies of the product and docs/10 section 22 decides Tauri 2; the ban of `tokio` in the engine's graph exists so that no crate of the audited graph can open a socket, which the interface does not need. A separate workspace keeps the audited graph exactly as it is. | `ui/Cargo.toml`, `ui/crucible-ui-core`, `ui/crucible-ui`, `ui/deny.toml` |
| D-153 | **What the broker protocol cannot carry.** The batch schema of docs/20 section 9.1 has no operation for a change log and no field for a sample, so the broker-queue sink answers `None` to `sample_existing` and `change_log`; the declarations of docs/05 section 1.4 (`readable_sample`, `exposes_change_log`) say what the caller may expect. The record fields of the broker path carry the destination value as **JSON**, because the batch schema is JSON; `wire_encode` (docs/21 section 2) is the encoding of the package path. | docs/20 section 9.1 shows `fields` as JSON values and lists the operations; nothing in the schema can carry a sample or a change log, and inventing a field would break the schema. | `crates/crucible-load/src/broker.rs` |
| D-154 | **The close act and the cutover record are libraries first.** `crucible-core/src/close.rs` builds the act of docs/20 section 3.6 and checks the explicit criteria of docs/22 section 6.2 — each one refuses with its own number — and `crucible-core/src/cutover.rs` checks the go/no-go record of docs/20 section 3.7. The engine methods `project.close` and `cutover.record` are **not** wired yet: they need the run state machine of docs/22 section 3 to section 9, which the host does not have (the host answers ten methods today). | docs/22 section 6.1 and docs/20 section 7.2.2 define the methods; implementing the checks as pure functions first makes them testable without a host and keeps the method a thin gathering of evidence. | `crates/crucible-core/src/close.rs`, `crates/crucible-core/src/cutover.rs` |
| D-155 | **The sinks of Phase 9 are libraries over the documented shapes.** `sink_edc_api` builds the calls of the public Clinical Data API with their limits and the value formats of docs/23 section 4.1, maps an upsert answer (where `SUCCESS:UPDATED` can never be `LOADED_UNCHANGED`) and counts the rate budget; `sink_vault_objects` builds the bulk `/vobjects` request with its two limits, maps the answer in input order and checks `id_param_value`; `sink_edc_internal` is an interface with a conformance suite. **The body of the bulk request is not pinned by the documents** — the limits, the order, `idParam` and the headers are — so the shape used here is declared and marked unverified. | docs/23 sections 5.2 to 5.4 and docs/09 sections 3 to 7; no destination exists on this machine and the broker is the only component allowed to open a socket, so the sinks are verified against the documented shapes and doubles. | `crates/crucible-load/src/edc_api.rs`, `crates/crucible-load/src/vault_objects.rs`, `crates/crucible-load/src/internal.rs` |
| D-156 | **The materialization of B is behind the feature `sqlcipher`, and a build without it refuses.** docs/12 section 5.4 asks for a database encrypted with SQLCipher and H-211 for its test; `rusqlite`'s `bundled-sqlcipher` needs OpenSSL, which `deny.toml` bans in this graph. The feature pulls `rusqlite/bundled-sqlcipher-vendored-openssl`; a build without it **refuses to write the database** with a typed error and leaves no file behind, because writing PHI unencrypted is not an acceptable fallback. The schema, the DDL, the views, the logical hash of H-137 and the `--out` rule of H-59 are implemented and tested without the encryption; the `PRAGMA key` + `PRAGMA cipher_status` sequence is behind the feature and has **not** been run. | docs/12 section 5.4; whether `openssl-sys` may enter the graph is a security decision of the owner, not a technical one, so the default stays as it is. | `crates/crucible-pipeline/src/materialize.rs`, `crates/crucible-pipeline/Cargo.toml` |
| D-157 | **The scheduler of docs/06 section 5 is a pure dispatcher.** `dispatch(cards, wip, workers)` takes the cards of the board with what each one is waiting for, applies the rules of section 5 — candidates from the previous column with the previous step green, minus the blocked, the stale and the children whose parents are not assigned (H-104), minus what exceeds the WIP of the target column — sorts by **(risk, block, tranche)** and dispatches up to the number of workers. The two auditors are parallel and `ARBITRATED` is a bottleneck of one; a card in `TRANSFORMED` whose two auditors have emitted goes to `ARBITRATED`. | docs/06 section 5 defines the algorithm and its determinism; a single dispatcher avoids the race conditions on WIP, and the three stable keys make two executions of the same state identical. | `crates/crucible-pipeline/src/scheduler.rs` |
| D-158 | **The portfolio layer is a library of pure rules.** `crucible-core/src/portfolio.rs` holds the study state machine of docs/24 section 2 (the ten states, the six blocking classes and the derivation, which is a pure function of the facts and cannot be set by hand), the readiness and the queue order of section 3.1 — cutover window, priority, **age** with one step of ageing per minute waited, enqueue order — the admission rule of section 3.3 (all reservations at once, one active run per study, `max_share`, the loader budget, and a unit too large to ever fit blocks its study with `FAILURE`), the exception list of section 5, the green-lane eligibility of section 6.2 and the report of section 9.4 with its exception rate **in basis points**. The host methods, the template library and the waves are not implemented. | docs/24 sections 2 to 9; the portfolio must never move a study forward by itself, and the derivation being pure is what lets `audit verify` re-derive it. | `crates/crucible-core/src/portfolio.rs` |
| D-159 | **The delivery package is generated, never edited.** `cargo xtask deliver --out <dir> [--with-docs]` writes the folder of docs/15 section 2.5 from the implemented system: the sources (and from `testdata` only the generators), the guides whose lists are read from the code — the methods of the host from its dispatch table, the connectors from the source-type table, the sinks from the declarations — the transparency statement, the known limitations generated from every `G-`, `Q-` and `D-` entry of these notes, the executive summary, the one command and a manifest with the size and BLAKE3 digest of every file. A file above 64 MB is refused, so the delivery never ships data by accident; the plan documents are absent unless `--with-docs` is given, and then they are marked *design history*. Test 118 checks the package. | docs/15 section 2.5 (H-252): what goes to the vendor is the delivered folder, written from the implemented and tested system, never copied from `docs/`. | `crates/xtask/src/deliver.rs`, `crates/xtask/tests/test_118_delivery_package.rs` |
| D-163 | **The `when` of an event entry is prose, and exactly two shapes are recognised.** The generated templates write the condition as text; the plan compiler accepts `the subject has no <DATASET> row mapped to <EVENT>` and `the subject has a row in <D1>, ... or <Dn>`, and refuses any other text. | `testdata` is final and the templates carry no machine-readable form of the condition; a plan must never depend on an interpretation nobody declared, so an unrecognised text is a refusal the study can act on, not a silent guess. The closed forms live in `plan::model::EventWhen`. | `crates/crucible-pipeline/src/gate2/build.rs`, `crates/crucible-pipeline/src/plan/model.rs` |
| D-164 | **The event sources of a plan are a separate section `event_sources[]`, and a dataset may declare several `structure` entries.** An event is not a contract object, so it does not live in `objects[]`; `DS` declares `DS→DS` (a form) **and** `DS→EOT event` (an event), and `LOGS event` declares an event with no dataset at all, read through its `when` condition. | `compile` checks every `objects[]` entry against the contract view, which an event has no place in; keeping the event sources in their own section leaves that check intact and makes the events of a run auditable in one place. A form row is placed in the instance an event source declares: by event name in a group that does not repeat, and by the **legacy identity** of its visit (`EVENTOID`/`EVENTSEQ`, or the visit name through the study binding `visit_name_to_legacy_oid`) in a group that repeats. A row that finds none, or several, is `HIERARCHY_INCOMPLETE`. | `crates/crucible-pipeline/src/plan/model.rs`, `crates/crucible-pipeline/src/gate2/{template,build}.rs`, `crates/crucible-pipeline/src/gate3/{events,transform}.rs` |
| D-165 | **The unit component of an item is the `<item>:unit` cell of the item the entry writes.** The builder used to resolve it through the item's unit codelist, which returned the first item sharing that codelist (two blood-pressure items share `UNIT_BP`), so the unit mapping of one item targeted another item and the pair did not compile. It is now `format!("{}:unit", item)`; and a `:unit` cell is written **only** when the item's value is written. | docs/05 §1.6.3 makes the unit a component of the item, not an item of its own; a constant unit (`KG` for every weight) would otherwise write a unit on rows with no value, which is not a value of A and not a value of V. | `crates/crucible-pipeline/src/gate2/build.rs`, `crates/crucible-pipeline/src/gate3/transform.rs` |
| D-166 | **An `EMPTY` that can reach a field which does not distinguish it from null gets a declared `null_map(empty_as = null)`.** docs/21 §12 requires the conversion to be declared; the builder appends it (to the value chain and to the unit chain) and lists the change like every adaptation of a template chain (docs/13 §11.2). A trailing `null_map` that only converts `EMPTY` to `NULL` is not the operation that produces the value, so the output-format check looks at the operation before it. | Without it the mappings of `VSTIM` and of the four blood-pressure and pulse unit cells did not compile and were pruned, which lost values silently; the plan must carry the conversion, not rely on the transformer's behaviour. | `crates/crucible-pipeline/src/gate2/build.rs`, `crates/crucible-pipeline/src/plan/compile.rs` |
| D-167 | **`order_by` may name the item a mapping writes, not only a source column.** A sequence rule that orders by `LBDAT` (the item `LB.LBDTM` writes) reads the item's value when the extract has no column of that name. | docs/21 §0.6 defines `order_by` as "INTERP inputs (source columns after their operations)"; the item a chain writes is that INTERP input. The A_control `LB` template orders by `LBDAT`, `LBTIM`. | `crates/crucible-pipeline/src/gate3/transform.rs` |
| D-168 | **A source column binds to its own extract column.** The `match` names of a template entry are the alternatives of a column the extract does not name; a column already bound is never bound again, so the value and the unit of a `columns` entry never resolve to the same extract column. | The previous lookup applied `match` to every source column, so `WEIGHTU` resolved to `WEIGHT` and `normalize_unit` compared a value with itself, which held 2 050 rows of A_control. | `crates/crucible-pipeline/src/gate2/build.rs` |
| D-169 | **Auditor 2 of GATE 3.2 is `verifier-py`: an independent implementation of the transformation, not a second execution of the engine.** `crucible_verifier transform` reads the extract of A, the plan, the rulepack, the template, the design and the signed decisions of the run, applies the operations with its own `ops.py` — it calls no Rust and reads no B — and writes the digests of B per pair and per block. The engine starts it **before** its own transformation and reads its document only after Auditor 1's verdicts exist, so both auditors run in parallel and the second never learns the first's verdict from the fact of running (docs/04 §3.2.1). GATE 3.2 compares every digest — the pair's `rows_digest`, the digest of the RAW digests of its held rows, its control totals, its rows per profile, and the `rows_digest` and totals of every tranche — and refuses the run on the first difference (docs/04 §3.2.4, level 1: no discussion). The commitment protocol now ends with the **reveal**: Auditor 1's verdict is revealed after Auditor 2 has spoken and checked against the commitment published before it. The artifacts record `auditor2_implementation = verifier-py` and `auditor2_independent = true`; a run whose Auditor 2 does not speak is **refused** — there is no fallback to a second execution of the engine, which would not be independent. | The engine, not the data: an audit by a second execution of the same code proves determinism, not correctness. `verifier-py` shares no code with the crates: it reads the Parquet subset of the layout itself, decodes the canonical RAW cells, compiles the plan from its JSON, derives the contract view from the CDE-like design, builds the event table, assigns the sequences and computes the digests with its own BLAKE3 and JCS. | `verifier-py/crucible_verifier/{parquet,extract,design,plan,decisions,chain,events,transform,auditor}.py`, `crates/crucible-engine/src/{auditor2.rs,gates.rs}` |
| D-170 | **The cutover record and the close act are assembled **complete** by the host, and both are validated against their schema before the first signature.** `gate.cutover` writes the whole `crucible.cutover.v1`: the sign-off 2 event, the `SOURCE_FINGERPRINT_CHECKED` event and the final extract hash come from the run's own evidence, and the freeze of A, the window, the throughput the rehearsal measured, the calendar check, the access control of the destination, the rollback criteria, the communications log and the wave are the declarations the host is given. The engine ticks the three items of the checklist it alone can check (sign-off 2 signed, the rehearsal read back 100 %, 0 rows pending a decision), refuses a GO that cannot load or that falls in a General Release week, and stops the run on a NO_GO after recording and signing it. The **close act** is a project act and has its own method, `project.close` (capability `APPROVE_CLOSE`; docs/22 §6.1 — "it is not a new gate; it closes the project, not a run"): it names **every run of the project** with its state and the digest of its `machine.json`, carries the `final_row_status` counts **per pair `table→object`** of the project's final `CLOSED` run (§6.3, with the partition of docs/04 §7.1 checked: `LOADED_CREATED + LOADED_UPDATED + LOADED_UNCHANGED + DEST_REJECTED = sent`, plus `HELD`, `NOT_SENT` and `ARCHIVED_ONLY`), the digest of each ledger and the root over both (Merkle over the `crucible_manifest.json` digests of each identity's package, then over the two identity roots), the exclusion register (the `dropped` columns of the signed plan in JCS), the legacy audit archive (`audit_export.csv`), the design changes, `lineage_root_ab`/`lineage_root_abv`, the chain root and the external sign-offs. The close is **refused while a required external sign-off is missing** (§6.1, H-247), and the roles come from the new `[project] required_external_signoffs` setting (`{ point = "close_act", role = "sponsor_qa" }` by default). Both documents go through `check()` **and** `validate_against_schema()` before anything is signed; the schema is compiled in with `include_str!`, so the installed binary validates against the file the repository ships, and `test_170` asserts the two are byte-identical. The act is written to `projects\<project_id>\close_act.json` (docs/20 §8) in JCS, and its digest is taken over those bytes. | The run driver knows one run and the act is project-level: recording the decision in the run and the evidence where it lives keeps each artifact with the data that justifies it, and the machine still refuses to advance without the decision. A document that does not conform to its schema must never reach a signature (docs/20 preamble), so the validation is in the engine, not in the CLI. | `crates/crucible-core/src/{cutover,close,config}.rs`, `crates/crucible-engine/src/{gates,host,final_status}.rs`, `crates/crucible-engine/tests/test_170_close_documents_against_their_schemas.rs` |
| D-171 | **The `[study]` section of the configuration names what the gates read besides the extract**: the mapping template, the rulepack (or its seed), the study bindings, the design, the site table, the approved design changes and the target double. It never enters the plan; the plan names what it used by hash. | The gates of docs/22 §8 read inputs that are neither the extract nor the configuration of docs/14 §2; a declared section keeps them auditable and lets the same engine drive the three test sets and a real study. | `crates/crucible-core/src/config.rs`, `crates/crucible-engine/src/gates.rs` |
| D-172 | **Agreement between the two auditors is `None`; a disagreement is an arbitration.** `audit::arbitrate` returns the arbitration only when the two reports differ, and GATE 3.2 read `is_none()` as a disagreement, so it refused every run. The gate now refuses on `Some(arbitration)`. | A gate that inverts the verdict of its own protocol passes nothing and refuses everything; the first complete run from the host failed here, which is what the harness is for. | `crates/crucible-engine/src/gates.rs` |
| D-173 | **GATE 4.5 rehearses into a copy of the destination** (`rehearsal/vault.db`), never into `identity_prod`, and the casebooks a load writes are the ones the package **declares** (the keys of B and of the event table), not the keys that appeared. | `identity_test` is a second destination (docs/04 GATE 4.5): loading the rehearsal into the production target made the production readback see the rehearsal's data, and "the keys that appeared" is empty for a resident run whose casebooks already exist (H-253). | `crates/crucible-engine/src/gates.rs` |
| D-174 | **Every gate after GATE 3 reads the sealed B of the run** (`b/outcomes.json`, `b/events.json`), written when the two auditors agree; the event table is sealed through a tuple-keyed form, because a JSON object cannot hold a tuple key. | The auditors approve B, not a function: a later gate that re-transforms A could differ from the approved B without anyone noticing, and it cost four transformations per run. | `crates/crucible-engine/src/gates.rs` |
| D-175 | **The keys of the machine's artifacts are ASCII** (`machine::ascii_key`): a pair name with an arrow is recorded `AE->AE`. | The machine is canonical JSON and JCS refuses a non-ASCII key (docs/20 §0.3), so `AE→AE` made the machine impossible to write at GATE 3. | `crates/crucible-engine/src/machine.rs` |
| D-176 | **The extract carries the rows of the side streams** (`sidestreams/queries.csv`, `sidestreams/attributes.csv`, `sidestreams/signatures.csv`), listed with their digests in the manifest and therefore covered by `extract_hash`; the gates carry them onto B with the legacy identity every row of B holds in its shadow columns (`__legacy_*`). A query that is neither event- nor item-level is `QUERY_NOT_TRANSFERABLE`; a query whose row or item is not in B, and an attribute whose target is not in B, are orphans: listed, never written. `Y` is written as `true`; the original signer and date stay in the archive. | docs/04 §1.9 said the MVP carries counts only, which can satisfy neither `|legacy queries| = |carried| + |QUERY_NOT_TRANSFERABLE|` (docs/04 §5.13) nor the 388 queries and 1 913 attributes of A_control; and a gate reads the extract, never A again. | `crates/crucible-pipeline/src/source/{odm,profile}.rs`, `crates/crucible-pipeline/src/extract/mod.rs`, `crates/crucible-pipeline/src/gate3/transform.rs`, `crates/crucible-pipeline/src/gate4/package.rs`, `crates/crucible-engine/src/sidestreams.rs` |
| D-177 | **The enum tables a study binds** (`<table>@<mapping_id>`) are written next to the plan (`plan_bindings.json`) and merged by every gate that compiles it. | GATE 2 compiled the plan with them and GATE 3 compiled it without, so the first run from the host stopped at `the enum table aerel@m_11 does not exist`. | `crates/crucible-engine/src/gates.rs` |
| D-178 | **The casebook version of a design change is read as a JSON number or as a string.** | The double answers `2`, not `"2"`; the first run recorded an empty version. | `crates/crucible-engine/src/gates.rs` |
| D-179 | **`assign_sequence`: a level the pair declares no order for holds one instance per parent partition.** The plan declares the derivation per pair (docs/21 §0.6); a repeating container with no declared `order_by` and no `design_order` for that pair keeps the sequence `1` and the rows inside it are records of that instance. The engine used to fall back to the natural key, which numbered every row of `QS` as its own form instance. | The oracle of A_control numbers `QS` with `form_seq = 1` and the sequence on the item group (`design_change` DC-A-01); the fallback put the sequence one level too high and made the vault differ from `EXPECTED.json` in 254 casebooks. | `crates/crucible-pipeline/src/gate3/transform.rs` |
| D-180 | **`order_by` sorts by the type of the INTERP input.** A source column no mapping consumes sorts by the type of its initial value (INTEGER and DECIMAL numerically), not by UTF-8 bytes; the event table sorts the instances of a repeating event group by the **mapped** event date, not by the RAW text of the column. | docs/21 §0.6 rule 3 compares INTEGER and DECIMAL numerically and DATE chronologically, and `order_by` names "source columns after their operations". Sorting `SV.SVSTDAT` as text ordered the unscheduled events by the day of the month, and `IGSEQ`/`FORMSEQ` as text would order `10` before `2`. | `crates/crucible-pipeline/src/gate3/transform.rs`, `crates/crucible-pipeline/src/gate3/events.rs` |
| D-181 | **The provenance of a migrated record**: `Source System = legacy:<the study the source package declares>`, `Source ID =` the legacy record id of the row (the address in the extract when the source declares none), and no provenance on an event, because an event is not a legacy record. | docs/23 §6.4 carries Source System and Source ID in B for every record; the first run wrote the declared source system and the extract address, so every casebook of the vault differed from `EXPECTED.json`. | `crates/crucible-pipeline/src/extract/mod.rs`, `crates/crucible-pipeline/src/gate3/transform.rs`, `crates/crucible-pipeline/src/gate4/package.rs`, `crates/crucible-engine/src/gates.rs` |
| D-182 | **`compile` no longer refuses a repeating level the pair declares no rule for.** The plan build leaves such a level without a rule (D-179) and declares it in the report's warnings: `QS->QS declares no form sequence and the form repeats in the design: it holds one instance per parent partition`. A rule that is **declared** with no `order_by` is still refused: an incomplete declaration is a plan error, an absent one is a decision. | The check `a repeating form must declare the form sequence` and the plan build's fallback (the natural key) contradicted each other: with the fallback removed, the check refused A_control's `QS->QS` (the form repeats after DC-A-01 and the template declares only the item-group sequence), which is exactly the pair the oracle of the set numbers with `form_seq = 1`. | `crates/crucible-pipeline/src/plan/compile.rs`, `crates/crucible-pipeline/src/gate2/build.rs` |
| D-183 | **`Source ID` is the legacy record id of the row, empty when the source declares none.** The first implementation fell back to the address of the row in the extract (`<object>:<row>`), which is the join key of the archive, not a value of the target. | `LB` of A_control carries no `RECORDID`, and the oracle writes an empty Source ID for it; the fallback made every LB row of the vault differ from `EXPECTED.json`. | `crates/crucible-pipeline/src/gate4/package.rs` |
| D-184 | **The text a number is sent with follows the cast the template declares.** A `cast → decimal` sends the text as entered when that text already denotes the value the chain produced (`040`, `1` into a scale-3 item, `0.625`, `070` into a scale-0 item); a `cast → int` sends the canonical integer text (`07` → `7`), which is what docs/21 §3.1 defines for INTEGER. An item with **no decimals** therefore keeps the `cast → int` the template declared instead of being rewritten to `cast to decimal, scale 0`, and the compile check accepts it. The INTERP value is the canonical number either way; the wire-format check of GATE 4 accepts a number with **at most** the item's precision (docs/23 §4.1: "Digits and decimals within the item's precision") and refuses a decimal point with no digit after it. | The three test sets are the acceptance criterion: the contract view types every Number item as `Decimal`, so the plan build rewrote a declared `int` into a scale-0 `decimal` and `07` (an integer item, `AE.AESPID`) became indistinguishable from `070` (a scale-0 float item, `VS.DIABP`); the oracles send `7` for the first and `070` for the second. With the canonical form of docs/21 §3.1 every numeric cell of the vault differed from `EXPECTED.json`; the readback is unaffected because docs/21 §16 normalises the text with the item's scale. **Conflict to resolve by the owner:** docs/21 §3.1/§2 say "exactly `scale` decimals" while docs/23 §4.1 says "within the item's precision" and the test data sends the text as entered; the engine follows the test data (which cannot be modified) and the documented pre-load check. | `crates/crucible-pipeline/src/gate2/build.rs`, `crates/crucible-pipeline/src/plan/compile.rs`, `crates/crucible-pipeline/src/gate3/transform.rs`, `crates/crucible-pipeline/src/gate4/checks.rs` |
| D-185 | **`order_by`: a TEXT input whose every value in the partition is the canonical text of a number is compared as that number** (`5.1` < `101` < `201`), and the natural key that breaks the last tie of the event table is the `composite_key` of the legacy identity cells. | docs/21 §0.6 rule 3 compares TEXT by UTF-8 bytes; the oracle of A_control orders `SV.VISITNUM` — a CHAR column of the XPT that holds a visit number — numerically, and two subjects of the set (`01-701-1023`, `01-711-1143`) change their unscheduled event sequences under the documented rule. The narrowing keeps the documented behaviour for every text that is not the canonical form of a number (`040`, `5.10`, `1e3`, dates, partial dates) and for a column that mixes both. **Conflict to resolve by the owner:** docs/21 §0.6 or the oracle of A_control should be aligned; the engine follows the test data. | `crates/crucible-pipeline/src/gate3/transform.rs`, `crates/crucible-pipeline/src/gate3/events.rs` |
| D-186 | **Two cell dispositions were added to the closed enum of docs/03 §2.1**: `no_information` (code 2) and `sponsor_declined` (code 3), the two codes the enumeration reserved. A row a signed decision keeps out of B (`SKIP` with its proof, `SPONSOR_DECLINED` with the sponsor's external sign-off) must end in an outcome in the coverage matrix and in the lineage closure; before this the coverage refused the run with `ACellWithoutOutcome`. | docs/03 §2.5 gives every row exactly one outcome (`LOADED`, `NO_INFORMATION`, `SPONSOR_DECLINED`), and docs/04 §7.1 requires `rows of A = loaded + no_information + sponsor_declined + pending`; the matrix of §2.1 had no disposition for the two terminal outcomes of H-250. The reserved codes are taken, the precedence order of the existing dispositions is unchanged, and the two tests that pin the codes were updated (9 dispositions, codes 2 and 3 no longer reserved). | `crates/crucible-core/src/taxonomy.rs`, `crates/crucible-pipeline/src/gate3/coverage.rs`, `crates/crucible-pipeline/src/gate4/lineage.rs` |
| D-187 | **An event source whose structure entry declares no `event_date` takes the date from the mapping entry the template writes for the event level** (`{"form": "(event)", "item": "event_date"}`) of the same dataset. | `b_poor_generic_odm.json` declares the date as a mapping entry and not as a field of its `structure[]` entry, so the plan built from it had `event_date: null` and every event of the run was written without a date, while the oracle writes 512 dates. The date of an event is an INTERP input of the event, not a column of a form (docs/21 §0.7); the two declarations are the same input written in two places. | `crates/crucible-pipeline/src/gate2/build.rs` |
| D-188 | **A design change whose every addition is `SPONSOR_DECLINED` applies nothing**: the run records it (`declined_design_changes`) and goes on, instead of failing the plan. | docs/04 §2.17.5 applies **approved** additions; B_poor's `DC-B_poor-04` carries one item whose review decision is `SPONSOR_DECLINED`, and the design sink refuses it with `no approved addition`. A declined change is a decision, not an error: the first B_poor run from the host stopped at GATE 2 because of it. | `crates/crucible-engine/src/gates.rs` |
| D-189 | **The signed decisions of a run are host methods** (`plan.declare`, `policy.decide`, `amendment.apply`, `row.decide`, `column.decide`, `sponsor.signoff`), recorded in `decisions.json` of the run directory and read by GATE 3; the pipeline reads them through `TransformRequest.decisions`. A decision carries the **target wire value** of an item (docs/23 §4.1) or a component of the structural key, never a cell of A: the RAW cell and its shadow digest stay what the extract holds. | docs/07 §3 and docs/11 make the decisions acts of named roles; a gate must be able to read the same decision a later gate reads, and the evidence of the run must keep what was decided. | `crates/crucible-pipeline/src/decisions.rs`, `crates/crucible-pipeline/src/gate3/{transform,events}.rs`, `crates/crucible-engine/src/{decisions,host,gates}.rs` |
| D-190 | **The address of a row decision (`xpt_row`) is the delivery index of the row in the source file (`read_seq`, docs/02 §B.11), not `row_ordinal + 1`.** The first implementation subtracted one from the XPT row number and looked the decision up by `row_ordinal`; the extract orders the rows of an object by its declared key, so in B_poor the extract row 357 is `SV-002-8016-WK08-1-1` while XPT row 358 is `SV-002-8016-WK16-1-1`, and a `CORRECT` of `event_date` landed on the wrong visit. A decision that names a `RECORDID` must address that record: when the row of that index carries another record the run is **refused**, never corrected by a neighbour. | A decision addresses a row of the source file; `read_seq` is that address and the extract keeps it in every block (`__read_seq`). | `crates/crucible-pipeline/src/decisions.rs`, `crates/crucible-pipeline/src/gate3/{transform,events}.rs` |
| D-192 | **`assign_unscheduled` (docs/21 §0.7) as the engine implements it.** (1) A candidate is a row whose event **cannot be derived** (a visit that is not in the design) or whose event has no instance for its subject; a **did-not-occur declaration is not an instance a record can be placed in** (the visit did not happen, so a record that exists for it was collected outside the schedule). (2) Rows are grouped by `(site, subject, group_by)`; the event date is **not** part of the key: it orders the instances of a subject and it is the date of the instance, so the rows of one visit share one instance even when only the row that declares the event carries a date. (3) A row whose dataset does not declare one of the `group_by` columns **follows the instance its subject and date identify** (the children of a placed visit), and opens its own when there is none or when several could be meant. (4) `event_date` names an **INTERP input**: it is resolved as an item the pair writes, else as a source column of the dataset; a pair the policy does not name uses the input of the same name as one the policy declares, when the pair writes it. (5) The instance records its **members** (`dataset`, `read_seq`), and a row is placed by that membership, never by a recomputed date. (6) A signed `CORRECT` of the event places the row in the event it names (rule 6): it is not an unscheduled record. | The first implementation keyed the instances by (subject, `group_by`, date) and fell back to the natural key, which split the children of one visit into one instance per collection date and put a record on the wrong visit. B_poor's policy declares `group_by = [SUBJID, EVENTOID]` and `event_date = {SV: SVSTDAT, LBLOC: LBDAT}`: the `LB` transfer has no `EVENTOID` and no declared date, and its rows can only be linked to the `SV` row that declares the visit through the date the pair writes (`LBDAT`). | `crates/crucible-pipeline/src/gate3/events.rs`, `crates/crucible-pipeline/src/gate3/transform.rs` |
| D-193 | **The two test sets define `only_in_v` differently, and the harness compares the figure each one declares.** A_control's oracle counts the values the target derived **inside the casebooks the run wrote** (254); B_poor's counts **every value of the vault the run's loads did not write** (7 740, the 20 casebooks of the resident base). | The reconciliation reports both: `derived_only_in_v` and `only_in_v_values`. **Conflict to resolve by the owner:** the two `EXPECTED.json` files do not use the same definition of the same figure. | `crates/crucible-pipeline/src/gate4/readback.rs`, `crates/crucible-engine/tests/test_run_from_host.rs` |
| D-194 | **A repeating level with a declared order numbers every row** (docs/21 §0.6 rule 4: "Number the sorted rows `1..n`"). The engine grouped the rows that share the declared `order_by` value into one instance, so two `AE` rows with the same `FORMSEQ` collided and the second became `DUPLICATE_ROW`. | The tie-breaks of rule 3 (design order, natural key, union tag) exist precisely so that equal order values still give a total order; a container instance of a repeating level with a declared order holds one row. B_poor's `BP-07` rows (a corrected subject key) were dropped by the grouping. | `crates/crucible-pipeline/src/gate3/transform.rs` |
| D-195 | **The closed structural list of the source profile is never a candidate for an item**: for `generic_odm`, `STUDYID`, `SITEID`, `SUBJID`, `EVENTOID`, `EVENTSEQ`, `FORMOID`, `FORMSEQ`, `IGOID`, `IGSEQ` and `RECORDID`. | The plan build left `LB.STUDYID` free and `LBREASND` unclaimed, so the assignment gave the study identifier to the item and every `LB` row of B_poor carried a `LBREASND` the oracle does not write (9 341 extra values). A column that identifies the package carries no clinical information (docs/23 §3.5); it is dropped by the triage like any other column with no target item. | `crates/crucible-pipeline/src/gate2/{build,triage}.rs` |
| D-196 | **The target's rules for a query thread are applied before sending** (docs/23 §6.2): the messages are numbered `1..n`, every status is one the target knows, the thread opens with an `OPEN` message, no two `ANSWERED` messages follow each other, every text fits the target's field (500 characters) and the key of the thread does not change. A thread that breaks one is `QUERY_NOT_TRANSFERABLE`, listed and never sent. A legacy identifier longer than the target's 50 characters is replaced by `QH-` and the first 18 hexadecimal digits of its digest; the pair is the join index. | The engine used to send every thread whose target resolved, and the destination refused two of them (`QUERY_STATUS_NOT_SUPPORTED`); the register then held 11 entries instead of 13 and the load reported failures that are the engine's, not the target's. The short-id algorithm is CRUCIBLE's own (the `EXPECTED.json` example is illustrative). | `crates/crucible-engine/src/sidestreams.rs` |
| D-197 | **An attribute or a query that names an event must resolve to a row of that event.** The lookup no longer falls back to a row of another event when the named one does not exist: the object is an orphan (docs/23 §6.2–§6.3). The `ESIG` derived from a signature is written **only for a subject whose source carries no `ESIG` attribute of its own**. | B_poor's two `BP-30` `LOCK` attributes name the `FU` event of a subject whose `FU` visit did not occur; the fallback put them on the `WK20` form. A source that already declares the attribute must not be duplicated (B_poor carries 47 form-level `ESIG`; A_control has none and needs the 306 signature-derived ones). | `crates/crucible-engine/src/sidestreams.rs` |
| D-198 | **The figures of the package are artifacts of GATE 4**: the item groups it writes, the events that occurred, the events that did not occur and the **event dates of B** (one per row of an event source that reaches B, whether it declares its own instance or is placed in an unscheduled one). The rows of a casebook the destination already holds are held with `DEST_COLLISION` and are **not** part of the reconciliation: they are neither `missing_in_v` nor compared with the target's own values. | The rehearsal reported 361 missing rows and 322 mismatches that were the collision subjects' rows; `lineage.b_event_dates` counts the loaded rows of the event source (512 in B_poor), not every dated instance. | `crates/crucible-engine/src/gates.rs`, `crates/crucible-pipeline/src/gate4/readback.rs` |
| D-191 | **The events of a casebook the destination already holds are not written** (`DEST_COLLISION`): the rows of B are held, and so are the events of the same casebook, because an event would create the casebook the hold is meant to protect. | The first B_poor run wrote no row of the two collision subjects and still created their casebooks, because the event table was written in full; the package then held rows whose events existed and the destination created 50 subjects instead of 48. | `crates/crucible-pipeline/src/gate4/package.rs` |
| D-199 | **C_massive needs a load plan and a corrective child run that the engine does not have yet, so its run from the host cannot match `EXPECTED.json`.** The set declares three loads for `run_2` (L1 events+DM+VS, L2 LB+AE+CM, L3 queries+attributes) and a corrective child run `run_3` with L4 (6 VS forms and 23 LB item groups), a destination inject (`inject/reject.json`) that rejects 6 Baseline VS forms, `readback.DEST_REJECTED = 6`, `readback.HELD = 23` (the post-Baseline LB item groups with `LBTESTCD = CREAT` whose parent VS form was not loaded) and `readback_after_run_3` with 0 and 0. The engine loads the package in one load, has no load-time `DEST_REJECTED` or `PARENT_NOT_LOADED` counter, passes no inject to the production load and creates no child run (`machine::supersede` exists, nothing calls it); the `LOAD_DEPENDENCY` decision of the set is prose, not the typed `LoadDependency`. | The harness test stays `#[ignore]` with that reason and **no figure of C_massive is claimed**; `readback.DEST_REJECTED` and `readback.HELD` are **not** compared for any set, because the machine writes no such counter and a check against an artifact that does not exist would pass against nothing. Everything the set needs before the load (the 9-site date policy, the `assign_unscheduled` amendment, the two corrected rows, the did-not-occur rule, the `DM.AGE` column decision) is now recorded through the host methods. | `crates/crucible-engine/src/gates.rs`, `crates/crucible-engine/src/host.rs`, `crates/crucible-engine/tests/test_run_from_host.rs` |
| D-200 | **What C_massive declares that the harness does not record or compare.** The `FORM_LEVEL_QUERIES` override (312 queries accepted into the register) and the `exclusion_register` (38 entries) have no host method; `attributes` and `package.attribute_rows` are `null`, so no attribute figure is compared (the check is skipped, never made against nothing); `readback.only_in_v` is an object (`subjects: 20`), which `casebooks_before` already covers; `modes.standalone` declares `casebooks_preexisting_unchanged` instead of `casebooks_before` and no `casebooks_after`, and the event dates in `package.per_level.event_dates` instead of `lineage.b_event_dates`. | The harness reads each figure where the set declares it; a figure a set does not declare is not compared. | `crates/crucible-engine/tests/test_run_from_host.rs` |
| D-201 | **The readback streams the extract of the destination.** `readback::reconcile_rows` takes an iterator of rows (one row of one form at a time; `readback::CsvRows` reads the CSV with a 64 KiB buffer), the rows of B are carried by reference, `sidestreams::Index` holds references to the rows of B instead of clones, and the list of differences is capped at 10 000 (the counters are complete). The cells of the closure A -> B -> V are still kept, because GATE 5.5 closes the lineage with them. | The extract of C_massive (10 818 150 values) cannot be read into a `BTreeMap<String, Vec<BTreeMap<String, String>>>`: that is about 20 GB and the machine has 13.7 GB free. `reconcile` keeps its in-memory signature for the tests and delegates to the streaming form. | `crates/crucible-pipeline/src/gate4/readback.rs`, `crates/crucible-engine/src/{gates,sidestreams}.rs` |
| D-202 | **The two sets classify a value the target computed that B did not send differently.** A_control's oracle counts it as `only_in_v` (254) and declares `RULE_EFFECT = 0`; B_poor's counts it as a `RULE_EFFECT` (515 = the 3 values of B a rule changed + the 512 values the target computed) and declares `only_in_v` as every value of the vault the run's loads did not write (7 740). | The engine reports the two counters separately (`rule_effect` and `derived_only_in_v`) and the harness composes them the way each set's oracle does, so the comparison stays exact for both. **Conflict to resolve by the owner:** the two `EXPECTED.json` files do not use the same definition of `RULE_EFFECT`, exactly as for `only_in_v` (D-193). | `crates/crucible-engine/tests/test_run_from_host.rs` |
| D-203 | **A `Codelist` item whose source already holds the codes is completed with the identity `map_enum` of the study.** C_massive's template declares a text chain (`trim`) for `AE.AESER`, `AE.AEREL`, `AE.AEACN`, `AE.AEOUT`, `DM.AGEU`, `DM.COUNTRY`, `DM.ARMCD`, `LB.LBTESTCD`, `LB.LBNRIND` and `VS.VSPERF`, whose destination items are codelists; A_control's template declares a `map_enum` table for the same kind of item. The compile accepts only a `map_enum` or a constant for a codelist (docs/05 §1.6.3, docs/21 §7), so the plan build refused the four `AE` entries, `prune_uncompilable` removed them and GATE 2 failed on `the required field AESER of AE has no mapping and no constant`. The builder now inserts, after the operation that produces the text and before a trailing `null_map`, a `map_enum` whose table holds every text the chain produces that is an **active code** of the item's codelist, mapped to itself, bound to the plan like a narrowed template table (D-99) and with `on_missing = error` and `target = codelist`. A text that is not a code (a label, an unknown value) is not in the table, so the row is `CODELIST_CODE_UNKNOWN` and needs a decision; the plan never guesses a code and never sends a label. A chain that already declares a `map_enum` or a constant, and a field that is not a codelist, are left alone; when no value of the study is a code the chain is left as the template declares it. | The template of C_massive is the test-set statement of the mapping and cannot be modified; the engine applies the documented rule that the chain must produce the format of the destination field and lists the change for this study (docs/04 §2.8, docs/13 §11.2). **Conflict to resolve by the owner:** the C_massive template should declare the `map_enum` tables itself, as A_control's does. | `crates/crucible-pipeline/src/gate2/build.rs` (`close_codelist`) |
| D-204 | **A `parse_date` follows the unknown parts the destination allows.** C_massive's template declares `partial = un` for `DM.RFICDAT`, whose design item allows no unknown part (`allow_unknown: []`); the compile refused the mapping (`the field RFICDAT does not allow unknown parts and the chain declares partial = un`), it was pruned and GATE 2 failed on the required field. The plan build now sets `partial` to what the field allows: `error` for a field that does not allow unknown parts (a date with an unknown part is a cell needing a decision, never a truncated date) and `un` for a field that does, and lists the change (docs/13 §11.2). No value of `DM.RFICDAT` in the set has an unknown part, so no cell changes; the unknown parts of C_massive are in `AE.AESTDAT` (20 cells) and `CM.CMSTDAT` (90 cells), whose items allow them. | Same rule as D-203: the destination field decides the format (docs/04 §2.8). **Conflict to resolve by the owner:** the C_massive template declares `un` where the design allows none. | `crates/crucible-pipeline/src/gate2/build.rs` (`adapt_to_field`) |
| D-208 | **A month name is found whatever spelling names its table.** A date rule names its month-name table by locale (`en-upper-3`, `en-lower-3`, the spelling the seeded rulepacks write) or by the source's **format token** (`month = "MON"`, `"MONTH"`, `"Month"`, the spelling C_massive's hand-written `date-dmon-y-un` uses). The transformer's `month_of` accepted only the locale spellings, so every date the C_massive rule parsed failed (`month_of` returned `None`, `parsed_date` returned `TYPE_MISMATCH`): the whole `DM` (6 000), `AE` (14 950) and `CM` (21 330) pairs were held as `pending_decision`. `month_of` now maps `MON`→`en-upper-3`, `mon`→`en-lower-3`, `MONTH`→upper-case full names, `Month`→capitalised full names. A unit test (`a_month_named_by_its_format_token_reads_the_same_table`) proves `11 JAN 2025`, `31 DEC 1999` and the partial `UN JUN 2024` (`partial = un` → `2024-06-UN`; `partial = error` → `TYPE_MISMATCH`). | The engine, not the data: the rule is correct and the seeded rulepacks use the locale spelling, so the alias adds nothing to `A_control`/`B_poor` (their tests stay green). | `crates/crucible-pipeline/src/transform/ops.rs` (`month_of`) |
| D-209 | **A field a *rule of the design* writes is derived, and a signed `NO_INFORMATION` column decision drops its source column.** C_massive's `DM.AGE` is required and has no `derived_by`, but rule R01 writes it; the run's `DM.AGE` column decision is `NO_INFORMATION`. The contract view marked neither, so the automatic assignment **crossed** two mappings (`DM.AGE → ETHOTH`, `DM.ETHOTH → AGE`), and the 214 `DM` rows with a non-empty `ETHOTH` failed to load into an integer `AGE` (`TYPE_MISMATCH`). Fixes: (1) `view_of` marks a field whose `(form, item_group, item)` a `design.rules[*].writes` names as `derived` and `read_only`, exactly like `derived_by`; (2) `check_required_fields` and the automatic candidate builder skip a derived field; (3) `BuildRequest.dropped_sources` carries the columns a `NO_INFORMATION` `ColumnDecision` drops, and those columns are carried with their proof and never assigned an item. A unit test (`an_item_a_rule_of_the_design_writes_is_derived`) and the harness's C_massive run cover it. | The engine, not the data: the design's rules are the SDS statement of what the target computes; the `NO_INFORMATION` decision is the set's scripted human. | `crates/crucible-pipeline/src/{plan/view.rs,plan/compile.rs,gate2/build.rs,decisions.rs}`, `crates/crucible-engine/src/gates.rs` |
| D-207 | **`normalize_unit` must rewrite the unit component of a converted item; it does not, so C_massive's `VS` weight pair cannot reach B.** C_massive's `VS.WEIGHT` entry converts pounds to kilograms (`normalize_unit from=lb to=kg when_unit=LB analyte=body_weight`) and maps the unit with `vs_unit_to_code` (`kg→KG`, `cm→CM`, …, **no `LB`**). The oracle (`testdata/gen/.../c_massive/target.py`) writes `if u == "LB": v, u = lb_to_kg(v), "kg"` — the unit of a converted row becomes the canonical `kg` and then `KG`. The engine keeps the unit component on the raw text: `"LB"` is not a key of `vs_unit_to_code` (`PICKLIST_VALUE_ABSENT`) and `op_normalize_unit` ignores `when_unit`/`from`/`to` and looks the unit up in `units.toml` case-sensitively (which only lists `from = "lb"`), so `"LB"` and `"kg"` both fail (`AMBIGUOUS_FORMAT`). Result: all 61 212 `VS` rows are held. **Not fixed in this block** — the faithful fix carries `when_unit`/`from`/`to` through `Op::NormalizeUnit` and injects a rewrite into the unit component's chain (`trim(unit) == when_unit ? to : trim(unit)` before `map_enum`), which touches the template parse, the op enum and the compile. It is recorded so the next block implements and verifies it (each release verification of C_massive is ~25 min). | An engine gap, not the data: the template and the oracle agree on `when_unit`/canonical. | `crates/crucible-pipeline/src/{transform/ops.rs,plan/compile.rs}`, `crates/crucible-pipeline/src/gate2/template.rs` |
| D-206 | **The load plan, the destination inject, the `PARENT_NOT_LOADED` hold and the corrective child run (resolves D-199).** A run may declare a **typed load plan** (`Decisions.load_plan`, `LoadSpec`/`LoadPlan` in `crucible-pipeline::decisions`) through `plan.declare`: each load names the forms it carries, whether it carries `events.csv` and the two side streams, the destination `inject` and whether it is the **corrective** load of a child run. `write_package_with_filter` restricts a package to a load's forms, side streams and rows. The engine reads the inject's `reject` list, matches it to the form key of every row of B (`site|subject|event_group|event_group_seq|event|form|form_seq`), and counts those rows as `DEST_REJECTED`; a **typed `LoadDependency`** (`Dependent.item`/`value`/`exclude_event_group`) holds the post-baseline `LBTESTCD = CREAT` LB item groups of a rejected subject (`HELD`, `PARENT_NOT_LOADED`), excluded from the package and from the comparison. The two counters are carried in the GATE 4.5 and 5.5 artifacts and compared for **every** set (0 and 0 for A_control and B_poor). A corrective child run (`run.create --parent-run`, then `run.supersede` on the parent) sends exactly the rows the parent rejected or held with a corrective load; it passes the inject only to name them, never to the destination, and after it both counters are 0. | D-199 recorded that the engine loaded one package once, had no load-time counters, passed no inject and created no child run; C_massive then could not match `EXPECTED.json`. The typed `LoadDependency` replaces the prose `LOAD_DEPENDENCY` decision of the set. The harness plays the set's scripted human: it transcribes the set's `LOAD_DEPENDENCY` prose and the four-load plan into the typed declarations. | `crates/crucible-pipeline/src/{decisions.rs,gate4/package.rs}`, `crates/crucible-engine/src/{gates,host}.rs`, `crates/crucible-engine/tests/test_run_from_host.rs` |
| D-205 | **The enum table a mapping writes with is narrowed on the operation the compile reads, and the unit component is narrowed the same way.** The builder narrowed a table by looking at the **last** operation of the chain, so a chain whose `map_enum` is followed by the `null_map(empty_as = null)` that `close_empty` appends was never narrowed, and the `unit` sub-object of a value entry (`unit: {source, ops}`) was not narrowed at all. C_massive's template declares **one** table `vs_unit_to_code` for the six unit items of `VS` (`C→C`, `F→F`, `beats/min→BPM`, `cm→CM`, `kg→KG`, `mmHg→MMHG`), so the compile refused the unit of `VSORRES_SYSBP` (`the table maps C to an unknown value, which is not an active value of the unit codelist of VSORRES_SYSBP`, `PICKLIST_VALUE_ABSENT`); A_control declares one table per unit and never hit it. The builder now finds the **effective** `map_enum` (the last operation that is not a trailing `null_map` with `to = null`, exactly what `check_output_format` reads), computes the texts the chain produces **before** it, and narrows the table to them in the four places that bind one: the value path, the unit sub-object, the `component = unit` entries and the scoring path; `codelist_extensions_of` reads the same operation. | The rule is D-99's: a template table is shared by every item of a form set, so an entry no row of this study reaches for this mapping must not make the plan uncompilable (docs/04 §2.8 checks the values the plan can write). A text the unit column produces that is not a code of the item's unit codelist stays in the narrowed table and the compile refuses the mapping: it is a finding about the data, not a table entry to hide. **Conflict to resolve by the owner:** the C_massive template should declare one table per unit codelist, as A_control's does. | `crates/crucible-pipeline/src/gate2/build.rs` (`effective_map_enum`, `bind_enum_table`, `codelist_extensions_of`) |
| D-210 | **`normalize_unit` rewrites the unit of a converted row (closes D-207).** `Op::NormalizeUnit` now carries `from`, `to`, `factor` and `when_unit`; `op_normalize_unit` returns the value unchanged when the unit is not `when_unit`, takes its factor from the inline `factor` when the template gives one, and the plan build injects `map_enum{table: "normalize_unit_unit@<m>", on_missing: Passthrough}` as the **first** operation of the unit chain, so the unit text becomes the canonical one (`LB -> kg`) before `vs_unit_to_code` reads it. With D-211 this unblocks all 61 212 `VS` rows. A unit test (`normalize_unit_converts_only_the_named_unit_with_the_inline_factor`) covers the condition and the inline factor. | The engine, not the data: the template and the set's oracle agree on `when_unit` and on the canonical unit. | `crates/crucible-pipeline/src/{transform/ops.rs,gate2/build.rs}` |
| D-211 | **A text operation on a column of digits is legal when the destination item holds text.** `resolve_ops` dropped a template's leading `trim`/`null_map` when the **source column** held no text, which is right for a numeric item and wrong for a text one: C_massive's `LB.LBORRES` and `LBLOC.LBORRES` hold only digits, the design files `LBORRES` as `text`, and the template's only operation is `null_map(sentinels)`. The entry kept an **empty** chain, `propose::candidates` returned nothing, the column was never a candidate for any item, and `LBORRES` was silently left unmapped: 1 101 787 `LB` values and 12 480 `LBLOC` values never reached B (readback: 9 705 809 equal of the 10 817 901 declared). The drop is now decided by the **item's** type too (`field.data_type` is `Text` or `Codelist`), so a text item keeps its text chain whatever the column holds. | The engine, not the data: docs/21 §2 forbids a text operation on a numeric **item**, and `LBORRES` is a text item. | `crates/crucible-pipeline/src/gate2/build.rs` (`resolve_ops`) |
| D-212 | **A load that names a side stream and no form carries no form data.** `write_packages` passed `load.forms` straight to `PackageFilter`, so `L3` — the load of C_massive's plan that carries `queries.csv` and `attributes.csv` and names **no** form — carried **every** form as well. The destination then loaded, in `L3`, the rows `L1`/`L2` had already written (`ALREADY_EXISTS`, 1 217 753) **and the 6 `VS` forms the inject had rejected in `L1`**: `1 217 753 + 6 = 1 217 759`, the exact row count of `L3`. The six rejected forms reached the destination by the side door, so the readback saw 6 rows of the extract that B's declared loads never wrote (`6 unexpected` at GATE 4.5, and the rehearsal never read back clean) and their 42 values were counted loaded. A load that sets `events`, `queries` or `attributes` is now restricted to those streams and carries no form file; only a load that declares nothing at all carries everything. | The engine, not the data: the inject is the set's statement that those six forms must not load in `run_2`, and a later load of the same run must not overrule it (docs/23 §2.3, docs/10 §0.3.5). | `crates/crucible-engine/src/gates.rs` (`write_packages`) |
| D-213 | **A record whose event group the design does not have is placed by `assign_unscheduled`, and so is a record that already names the unscheduled group.** `apply_unscheduled` decided “the event is missing” from `table.fed_groups` alone: a legacy visit code the design has no group for (`W14`, `W22`, `W06`, `W10`, `W18`: 35 `LBLOC` rows of C_massive) was **not** missing, so it was never a candidate, and its row reached B with an event group the destination cannot create (`Orphaned EVENT_NOT_FOUND`, 25 per load). Symmetrically, a row whose own text already is the unscheduled group (`UNS`: `XP301-029-0144`, `-043-0077`, `-043-0124`, `-044-0034`) was read as “a group no source feeds, created by its own rows” and never joined the instance the policy opens for it. The test is now three-way: an empty component or a group the **design** does not declare is missing; a group equal to the policy's own `event_group` is missing; only a design group no source feeds is left alone. `transform_pair` applies the same rule, so a row no instance can take stays `HIERARCHY_INCOMPLETE` instead of passing silently. The package now writes all 35 `UNS` instances and 35 `LB` forms, as `EXPECTED.json` declares. | The engine, not the data: docs/21 §0.7 rule 1 makes the policy apply to every record that would otherwise be `HIERARCHY_INCOMPLETE` because its event is missing, and a visit code the design has no group for is exactly that. | `crates/crucible-pipeline/src/gate3/{events.rs,transform.rs}` |
| D-214 | **“Post-baseline” in a load dependency is a position in the design's event-group order, not an inequality with one name.** `Dependent.exclude_event_group = "BL"` excluded only the `BL` group, so C_massive held the `SCR` creatinine group as well, although a screening sample is collected **before** the baseline visit whose weight it would depend on; the counter read 29 where the set declares 23. The comparison is now `order(row) > order(baseline)` over `design.event_groups`, which places `SCR` (1) before `BL` (2). | The engine, not the data: docs/23 §2.3 says “every post-Baseline `LB` item group”, and the design's own order is what “post” can mean. | `crates/crucible-engine/src/gates.rs` (`load_execution`) |
| D-215 | **A query hangs from the item, not from the value of the item.** The side-stream carry required the row of B to hold a **non-empty** value at the queried item before the thread could travel; a query on an item a signed decision drops (`DM.AGE`, `NO_INFORMATION`), on an item a rule computes, or on an item that is empty in that visit was counted `queries_orphaned`. C_massive carries 9 558 threads and the engine reached 6 211. The thread now travels whenever the **item group** it names reaches B — an empty value is still a value the destination holds, and the destination's query masks on an item, never on its content — and only a row the migration does not write leaves it orphaned. | The engine, not the data: a `NO_INFORMATION` column decision is the set's scripted human dropping a **value**, never the item of the contract, and the item stays in the design and in the extract the query names. | `crates/crucible-engine/src/sidestreams.rs` (`carry`) |
| D-216 | **The sets state “event dates” with two different definitions; C_massive's is the one the specification gives.** `package_event_dates` counts every **occurred instance the package writes that carries a date** — scheduled events and the unscheduled instances `assign_unscheduled` opened alike — which is exactly `docs/10` §0.3 (“event dates sent: 61,212 + 35 = 61,247”) and exactly what C_massive's generator writes (`"event_dates": M.N_OCCURRED + n_uns`). B_poor's generator writes `sum(1 for r in st.rows["SV"] if r.outcome == "LOADED")` instead, a proxy over its own `SV` rows: it cannot see an unscheduled instance whose only rows are local-lab rows, and B_poor has two of them (`XP301-002-8005`, `XP301-002-8009`), so it declares **512** where the rule gives **514** — its own package's `events.csv` holds exactly 514 occurred instances with a date. A_control agrees with the rule (3 754 either way; it has no unscheduled instance). **Not resolvable without touching `testdata/`**: one figure must be wrong, and the harness compares all three sets against the same counter. The engine follows the specification and C_massive; B_poor reports one differing figure, recorded in the implementation notes of that build. **Decision for the owner:** make B_poor's `lineage.b_event_dates` count occurred instances with a date (514), as A_control's and C_massive's do. | Not the engine: the two generators disagree with each other, and docs/10 §0.3 is on the side of the rule implemented here. | `crates/crucible-engine/src/gates.rs` (`package_event_dates`); `testdata/gen/crucible_testdata/sets/b_poor/golden.py` (not modified) |
| D-217 | **GATE 5.5 iterates the cells of V instead of copying them.** `lineage::close_abv` took `&[VCell]` and GATE 5.5 built that slice with `.filter(...).cloned().collect()` for every pair: C_massive compared 10 817 901 cells, so one pair's slice was gigabytes and the run grew to 17 GB and then died silently (twice, at `LOADED`, with no panic and no OOM record). The parameter is now an iterator of references (`I: IntoIterator<Item = &VCell>`), the engine passes the filtered iterator and the cells are never duplicated. Peak memory of the same run fell to 4.5 GB, and every other caller (`test_113_verifier_lineage`, `test_gate3_b_poor`) passes a slice, which still satisfies the signature. | The engine, not the data: a run must fit in the memory the platform has (docs/14 §2). | `crates/crucible-pipeline/src/gate4/lineage.rs`, `crates/crucible-engine/src/gates.rs` |
| D-218 | **A query thread travels even when no row of B places its target.** The side-stream carry resolved a thread through the rows of B and counted `queries_orphaned` when no row matched. C_massive carries 9 558 threads and the engine reached 6 211: 3 347 threads hang from objects no pair of the plan writes — 3 219 item-level threads on the `SV` form (the visit form feeds the events and has no pair of its own) and 128 on held or rejected rows. The destination receives `queries.csv` with its own structural columns and decides whether the object exists (docs/23 §6.3: a target it cannot find is *its* `Orphaned` listing, never the migration's loss). A thread whose target no row places now travels with the key its source names, using the form and item group the legacy oid maps to, and only a thread without a site or subject stays orphaned. `queries_carried` is also reported as the figure GATE 4 wrote into the package, not as the destination's `Success` count, which cannot see a row the destination lists as orphaned. | The engine, not the data: the set declares 9 558 carried and 312 not transferable. | `crates/crucible-engine/src/{sidestreams.rs,gates.rs}` |
| D-219 | **A chain made only of `null_map` is the identity, and it compiles.** `check_mapping` required an operation that is not a `null_map(to = null)` after the sentinel mapping, so a template entry whose only operation is `null_map(sentinels)` was refused with "a mapping without operations does not compile"; `prune_uncompilable` then dropped it and the item was silently unmapped. C_massive declares exactly that for `LB.LBORRES` and `LBLOC.LBORRES` (a text item fed by a column of digits), so 1 101 787 `LB` values and 12 480 `LBLOC` values never reached B (readback: 9 705 857 equal of the 10 817 901 declared). A chain of `null_map`/`identity` only is now accepted: it produces the source's own text, which is exactly the mapping the template declares. `resolve_ops` keeps the sentinel mapping of a text item fed by a non-text column (D-211), so the two rules together carry `LBORRES`. | The engine, not the data: docs/21 §8 makes `null_map` a pass-through that turns sentinels into null, and docs/04 §2.8 asks the chain to produce the item's format — a text item over a text column needs no operation at all. | `crates/crucible-pipeline/src/{plan/compile.rs,gate2/build.rs}` |
| D-220 | **The sets split the occurred events differently, and the engine publishes every component.** C_massive's `EXPECTED.json` declares `events_occurred = 61 212` (**scheduled** events only) and lists the other two figures beside it — `events_logs = 3 551` (the log forms' `LOGS` group) and `events_unscheduled = 35` (the instances `assign_unscheduled` opens); their sum, 64 798, is what the package writes. A_control (4 008) and B_poor (562) declare one total that already includes their log and unscheduled events. The engine publishes all three counters (`package_events_occurred`, `package_events_logs`, `package_events_unscheduled`) and the harness compares the total the set declares, summing its components when it declares them, plus each component: exact for all three sets, nothing relaxed. | The engine is right in both readings; only the documents differ in how they split one figure. | `crates/crucible-engine/src/{gates.rs,tests/test_run_from_host.rs}` |
| D-221 | **The pipe tests admit the account that runs them.** The two named-pipe tests (`pipe::tests::a_client_reads_its_own_identity_through_the_pipe`, `pipe::tests::a_client_refuses_a_server_that_is_not_the_engine_host`) and test 58's squatter test created their server pipe with `D:P(A;;GA;;;S-1-5-32-544)`, the production ACL. An ACL that admits only the Administrators group can be opened only by an **elevated** client: in a normal shell the group is deny-only in the token, `CreateFileW` answers `ERROR_ACCESS_DENIED`, and the client reported `Io` where the test asserts `Crypto` — the failures were an artefact of the shell, not of the pipe (they reproduce on the pristine commit). The tests now build their SDDL from the SID of the test process, `D:P(A;;GA;;;<self>)(A;;GA;;;S-1-5-32-544)`, so they pass elevated and unelevated alike; the production ACL is unchanged and `pipe_sddl` still asserts the Administrators ACE. | The behaviour under test is "a client verifies the server's image", not "the machine's token is elevated"; a test that needs an elevated shell is a test that reports a false defect. | `crates/crucible-engine/src/pipe.rs` (`tests::test_pipe_sddl`), `crates/crucible-engine/tests/test_58_named_pipe_and_caller_identity.rs` |
| D-226 | **Migration provenance is not only a `testdata/` problem: the engine leaves three of the five fields empty, most LB rows go without source_id and `events.csv` carries none.** docs/23 §6.4 lists Source System, Source ID, Source User, Source Type and Source System Created Date as fields **set during migration**, and the destination records them per row. The engine writes source_system and source_id (the legacy ODM path of the record) and leaves source_user, source_type and source_created **empty on every row** (gate4/package.rs), almost every LB row goes without source_id and the rows of `events.csv` carry none at all. The user and the date **are** in the source: the AuditRecords of odm.xml name the legacy user of the last change and the creation time of the record. **Not implemented in this block** — the rule belongs to the owner of `testdata/`, who has to state it (which AuditRecord is "the last one that set the value", what source_type is per project, what the created date is for a row that was never edited) and regenerate the data; the engine will then carry the five fields and the resident fingerprints will be comparable. Until then the engine keeps writing what it can prove. **The rest of the finding stands:** a casebook hash covers every column of every row, provenance included (docs/25 §7.3), and the two set generators fill that provenance with two different conventions, so a vault-wide hash cannot be matched by one engine rule. A casebook hash covers every column of every row, provenance included (docs/25 §7.3). A_control's oracle writes exactly two provenance fields — `source_system = legacy:CDISCPILOT01` and `source_id` (the record id) — and leaves `source_user`, `source_type` and `source_created` null; B_poor's writes all five — `source_system = CRUCIBLE-TESTDATA-LEGACY-EDC` (its `package.json` declaration), `source_id` (the record id, or `<form>/<subject>/<visit>/<test>/<accession>`), `source_user = site<NNN>.crc1` from the generator's own site table, `source_type = migration`, `source_created` = the row's date. The engine implements the convention docs/25 §627 names ("the source profile's system name … the legacy EDC declared at intake") as `legacy:<study of the source package>` plus the record id; that is byte for byte what A_control's oracle writes, which is why **step 1 of the resident run matches every figure including both snapshot roots**. It cannot be both at once: B_poor's `source_user` and `source_created` are the generator's knowledge of its own rows, not a property of the data the engine receives. Result: with the engine's rule, step 2's `snapshot_root_after` and the `unchanged_hashes` of the steps after it differ **only** in those columns (48 casebooks, `state_after` counts identical to the unit: 374 casebooks, 1 180 575 item values, every form, query and load count equal, and non-regression `PASS`). The resident test therefore enforces as `must` the invariant H-253 states — no casebook a step did not write changed, computed from the two snapshots the step takes — together with the versions, the casebook counts and the per-migration load budget, and prints (never fails on) the two vault-wide fingerprints. **Decision for the owner of `testdata/`:** make one convention hold everywhere — either A_control's oracle writes the same five fields as B_poor's, or B_poor's writes the same two as A_control's, and `RESIDENT_EXPECTED.json` is regenerated. | Both sides: the engine does not write three of the five fields (docs/23 §6.4), and the two generators disagree with each other about the two it does write, exactly as D-216 records for the event dates. **Decision for the owner:** state the provenance rule of docs/23 §6.4 (which AuditRecord, what source_type, what created date) and regenerate `testdata/`; the engine implements it then, not before. **Closed in block 23 (H-263):** the rule is stated in `docs/23` §6.4 and the three sets and the engine now compute it the same way — the five fields are a function of the source package alone (`package.json` plus the `AuditRecord`s of `odm.xml`), instants compare instead of texts, `ACCSNUM` stands in for a record with no record id, an event takes the provenance of the record that dates it, and the resident fingerprints are compared as exact figures (`crates/crucible-pipeline/src/gate4/provenance.rs`). | `crates/crucible-engine/tests/test_run_from_host.rs` (`compare_resident`); `testdata/gen/crucible_testdata/sets/{a_control/oracle.py,b_poor/outcomes.py}` (not modified) |
| D-222 | **A corrective load writes into the casebooks that already exist; that is what makes it corrective.** The non-regression check of the resident run (H-253) refuses a run when a casebook the run did not write changes its hash. The set of casebooks a run "writes" was `declared ∩ after`, where `declared` dropped every casebook present **before** the load — which is right for a first-pass load (`DEST_COLLISION`, never overwritten) and wrong for a corrective load, whose whole purpose is to send the rows the parent could not load **into the casebooks the parent created** (docs/22 §6.2, H-250). `run_3` therefore counted its six corrected casebooks as "not written", the snapshot showed their hashes changed (correctly — the load wrote them), and `gate.rehearse` refused the run with `gate45: 6 casebooks the run did not write changed their hash` after the full load had succeeded (`00:16`→`00:36`, both runs). `collision_casebooks` now returns an empty set for a corrective run, the same predicate `write_packages` already used when it passed a corrective load an empty `existing_casebooks`; the two places can no longer disagree. The predicate was then narrowed to `only_corrective` (`!loads.is_empty() && loads.iter().all(corrective)`): B_poor is a **production** run whose third load happens to be corrective (docs/25 §4.4), and the first form of the rule exempted its two `BP-31` collision casebooks (`DEST_COLLISION`, closed `ARCHIVED_ONLY`) from the comparison — the rehearsal then failed with `322 mismatches, 361 missing`. Only a run made **entirely** of corrective loads (C_massive's `run_3`) writes into the casebooks its parent created. | The engine, not the data: `EXPECTED.json` declares `final_row_status_after_run_3` with 0 `HELD` and 0 `DEST_REJECTED`, i.e. `run_3` writes those six forms and 23 item groups into existing casebooks. | `crates/crucible-engine/src/gates.rs` (`collision_casebooks`, `only_corrective`, `gate4`, `gate45`, `gate55`) |
| D-223 | **A resident migration takes its design from the destination, not from its own configuration.** Every run read the design file its project configuration names, so the second and third migrations of one vault mapped the source against the **base** design (casebook version 1) although the destination already held version 2, and then 5: GATE 2 planned against a design that is not the one the rows land in, the design changes declared by the set could not be applied, and the resident test of H-253 refused step 2 with `base casebook version 1 is not the current version 2`. `Study::current_design_path` now resolves in three steps: (1) `project/design/current.json`, the design this project's own applied changes produced, when it exists; (2) otherwise the design the **destination** holds, read from `meta.cde_json` with `SQLITE_OPEN_READ_ONLY` and written to `project/design/from-target.json` only when it differs from the configured file; (3) otherwise the configured design. A standalone run therefore reads its configuration byte for byte — the three standalone tests of `test_run_from_host` are unaffected — and a resident step maps against the version the previous migration left behind. | The engine, not the data: docs/22 §3 and docs/12 §2 make the destination the tenant of record, and a migration into a resident destination must plan against the resident's design; the set's own oracle selects its design the same way (`rebase=resident`). | `crates/crucible-engine/src/gates.rs` (`Study::current_design_path`, `target_design_path`) |
| D-224 | **A load dependency that names the same event (`same_event`) holds the rows of the events the parent's rejected *form* belongs to, not every row of the rejected subject.** `load_execution` resolved a `LoadDependency` against the rejected **subject**, so B_poor's `DEP-LB-VS` — “hold the post-baseline `LBTESTCD = CREAT` `LB` item groups of a subject whose `VS` form the destination rejected, in the same event” — held 18 `LB` groups per rejected form, i.e. every `LB` group of that subject across the study, and the package carried rows no declaration accounts for (`HELD` too many, `PARENT_NOT_LOADED` too many, and the readback saw groups B never declared). The dependency now builds `parent_events` — the `(site, subject, event_group, event_group_seq, event)` of the **rejected parent-form rows** — and holds only rows whose event is one of those; a dependency without `same_event` keeps the old rejected-subject rule. | The engine, not the data: `same_event` is the set's statement that only the visit of the rejected form is affected (docs/23 §2.3), and holding a creatinine sample collected in another visit would be a loss the migration invented. | `crates/crucible-engine/src/gates.rs` (`load_execution`, `parent_events`) |
| D-225 | **A design change declared against an earlier casebook version is re-based on the design the destination holds, and a change of a later version is still refused.** The set declares its changes against version 1 (the design it was authored on) but a resident destination is at version 2, then 5, when the change is applied, so `apply_result` refused every step after the first with `base casebook version 1 is not the current version 2` — the resident migration of H-253 could not apply a single change. `design_sink::rebase_on_present` now drops the additions the design already has **with the same definition** — an item whose form+item the design holds, a new form it holds, a codelist code it holds — and sets `base_casebook_version` to the design's own version; when `declared < current`, `apply_design_change` writes the re-based request to `project/design/<change>.rebased.json` and passes **that** file to the destination double, so what the destination reads is what it applied, and the dropped names are printed. A change declared against a version the design has **not** reached is a change of another design and is still refused. B_poor's three changes now apply 2 → 3 → 4 → 5, each `EXACT`; two unit tests cover both directions. | The engine, not the data: the changes are correct, they were simply written before the vault was migrated; docs/12 §5 makes a design change idempotent against the design present, and the set's oracle applies the same re-base (`rebase=resident`). | `crates/crucible-pipeline/src/gate2/design_sink.rs` (`rebase_on_present`, `apply_request`), `crates/crucible-engine/src/gates.rs` (`apply_design_change`) |
| D-227 | **A query thread stays at item level only while the design holds the form it names; a form the design does not have makes it travel at event level.** C_massive states 3 219 threads at item level on the `SV` dataset (`FORM=SV`, `ITEM=SVSTDAT`), and the design of C_massive has **no `SV` form** — its forms are DM, VS, LB, AE, CM, EX, MH, DS, QS and SC, because the visit dataset feeds the events and the visit's own dates live on the event, not on an item. The carry sent them at item level with `item_group = SV`, which names an object the destination cannot have: the vaultsim loader `Orphaned`s them with `TARGET_NOT_FOUND` (`exists("item_group", …)` is false and the item is not in the design), so they never reached `query` — the resident reported `queries_by_origin {migrated: 6 834}` where `RESIDENT_EXPECTED.json` declares **10 053** (`495` of the two previous migrations + the `9 558` the set declares migrated), short by exactly 3 219. `thread_level(level, form, design_forms)` now keeps a thread at item level only when the design holds the form it names and sends it at event level on the event its own columns name otherwise (the nearest object the design has, and the one the query is about). The item-level threads on a form of the design are unaffected (the 6 339 that already loaded stay exactly as they were); `queries_carried` stays 9 558 and `queries_not_transferable` 312, as the set declares. Three unit tests cover the level rule. | The engine, not the data: the set's own oracle applies the same rule (`if t["level"] == "EVENT" or ds == "SV": level = "event"`), and docs/23 §6.3 places a thread on an object of the design — an item of a form the design does not have is not such an object. | `crates/crucible-engine/src/{sidestreams.rs,gates.rs}` (`thread_level`, `carry`, `side_of`) |
| D-228 | **No literal hash in production code: an artifact that names a contract, a policy set, a rulepack or a configuration names the real content.** Seven `Hash::of(b"…")` in `gates.rs` (`contract`, `contract-full`, `policy`, `exec`, `signoff2`, `rulepack`, `config`) and one in `gate2/build.rs` (`column-decision`) were constants presented as evidence: the plan, the package manifest and the lineage manifest all declared the hash of a label. Each is now the hash of what the run actually used — `contract_hash` over the canonical CDE, the SDS hash and the API version the identity pins (docs/23 §3.1, per identity `prod`/`test`); `contract_full_hash` over the whole design as read, `capabilities` included (docs/20 §2, H-123); `rulepack_hash` over the files the rulepack loader read (docs/20 §2); `config_hash` over the `[semantics]` section the run uses, which the gates now read instead of `Semantics::default()` (docs/14 §2, H-107); `policy_hash` as the Merkle root of the pairs' policy hashes in pair byte order (docs/20 §11.4); `exec_hash` as the Merkle root of the `exec_hash` of the tranches the package includes, each `BLAKE3(JCS({"interventions": [hash of each row decision of the pair], "parents": root of the parents its rows reference}))` (docs/20 §3.1, §11.4); `signoff2_root` as the Merkle root of the sealed tranche manifests sign-off 2 approved, absent before sign-off 2; and the `proof_hash` of a dropped column as the digest of the triage proof of the column itself, absent when the class asserts nothing. A rejection with no destination message carries no digest instead of the hash of the empty string (`crucible-load`). `crates/crucible-engine/tests/test_no_literal_hashes.rs` walks the production sources and fails if one comes back. | The engine, not the data: a hash of a label proves nothing, and an artifact that carries one is evidence of nothing. | `crates/crucible-engine/src/gates.rs`, `crates/crucible-pipeline/src/{gate2/build.rs,transform/rulepack.rs,gate4/package.rs}`, `crates/crucible-core/src/{contract.rs,sink.rs}`, `crates/crucible-load/src/{broker.rs,internal.rs}`, `crates/crucible-engine/tests/test_no_literal_hashes.rs` |
| D-229 | **The package schema requires `signoff2_root`, and the package of the rehearsal has none: sign-off 2 has not happened yet.** `schemas/migrator_package.v1.json` listed `signoff2_root` as a required `b3-digest`, so a package written before sign-off 2 had to carry a value that does not exist; the engine wrote a literal. The field is now `string | null` and the manifest writes `null` when the run has not signed off 2; the production package carries the root of the tranche set sign-off 2 approved. The field stays **required**: a package declares it, as a digest or as absent. | The schema, not the engine: an absent value must be representable. **Decision for the owner:** if the manifest of a rehearsal package should not name the field at all, the schema has to drop it from `required` and the engine writes nothing. | `schemas/migrator_package.v1.json`, `crates/crucible-pipeline/src/gate4/package.rs`, `crates/crucible-engine/src/gates.rs` (`signoff2_root_of`, `signoff2`) |
| D-230 | **The plan carried no policy, so `policy_hash` was a function of the pair name alone.** `gate2/build.rs` wrote `policies: Vec::new()` and `policy_hash_of_pair(pair, &[])` for every pair, although the run records its overrides (`policy.decide`, `amendment.apply`) and the transformation reads them (a date policy, `assign_unscheduled`, a signed `CORRECT`). The pair now carries the policies in force for its dataset, in the order they were decided, and `policy_hash` covers them (docs/20 §3.1, H-102); `plan_hash` still excludes them. The package manifest names the Merkle root of those hashes. | The engine, not the data: a hash that does not move when a policy changes cannot invalidate a tranche. | `crates/crucible-pipeline/src/gate2/build.rs` (`BuildRequest.policies`), `crates/crucible-engine/src/gates.rs` (`policies_of`, `policy_root`) |
| D-231 | **GATE 3 sealed no tranche manifest, so sign-off 2 approved nothing nameable.** docs/04 §3.2 seals a block when every tranche has a verdict from both auditors, and docs/20 §11.4 makes `signoff2_root` the root of the tranche set sign-off 2 approves; the engine wrote `b/outcomes.json` and `b/events.json` and no manifest at all. GATE 3 now writes `b/tranches.json` — the manifests of the tranches of every pair, in tranche-id byte order, with the root over their hashes — and sign-off 2 records that root; the production package carries it. | The engine, not the data: without the set there is nothing for sign-off 2 to approve and nothing for the package to name. | `crates/crucible-engine/src/gates.rs` (`tranche_manifests`, `gate3`, `signoff2`), `crates/crucible-pipeline/src/gate3/tranche.rs` |
| D-232 | **The root of an empty Merkle tree was `BLAKE3("")`; docs/20 §1.2.1 defines it as `BLAKE3(0x02)`.** `lineage::merkle_root(&[])` returned the hash of the empty byte string, which is also the hash of a leaf that hashes nothing, so an empty list and a list of one empty leaf collided. It now returns `BLAKE3(0x02)` and a unit test pins it. No production root changes: every list the engine hashes has at least one leaf. | The engine against its own specification. | `crates/crucible-pipeline/src/gate4/lineage.rs` (`merkle_root`) |
| D-233 | **A dropped column whose declared function the engine cannot evaluate had no proof hash, so the plan was refused.** Block 20b replaced the literal `Hash::of(b"column-decision")` with the digest of the triage proof of the column. C_massive's `DM.AGE` declares a function the engine cannot evaluate (the declaration is free text, so `declared_function_of` answers `Unsupported`), the triage returns `CLINICAL` with no proof, `proves_no_information()` is false, and the dropped column went into the plan with no `proof_hash` — `compile` refuses a `NO_INFORMATION` drop without one (`plan: DM→DM: DM.AGE is NO_INFORMATION without its proof hash`, 189 s into the C_massive run of block 20b). A drop the engine cannot re-prove is authorised by the **declaration** that orders it: the proof is now the digest of the template's exclusion (`declared_exclusion_hash`, over its dataset, column, reason code, triage class, declared function and loss-register text) and the class is the one the exclusion declares. A drop with neither a computed proof nor a declaration stays without one and is still refused — nothing is invented, and the artifact says which declaration authorised the drop. | The engine, not the data: the literal it replaced was hiding exactly this case, and a literal is not a proof. | `crates/crucible-pipeline/src/gate2/build.rs` (`declared_exclusion_hash`, the drop branch of the triage loop, `the_proof_of_a_declared_drop_is_the_digest_of_the_declaration`) |
| D-234 | **`lineage_root_ab` is absent from the close act of this build.** Criterion 12 of docs/22 §6.2 asks the act to carry "the `lineage_root_ab` signed at sign-off 2"; the engine computes the A → B **→ V** closure of docs/04 §5.13 at GATE 5.5 (`lineage_root_abv`) and does not yet compute the A ↔ B closure, so sign-off 2 has no such root to sign. The act declares the field `null` — the schema allows it (`"lineage_root_ab": ["string", "null"]`) — instead of filling it with a root nobody computed. | A root that is not the root of a closure is not evidence; the field is optional in the schema precisely so that a build can say it does not have it. Closing the gap is a later block: the closure exists as data (`close_ab` of `gate4/lineage.rs`), what is missing is computing it at sign-off 2 and carrying its root into the act. | `crates/crucible-engine/src/gates.rs` (`close_act`), `schemas/close_act.v1.json` |
| D-235 | **GATE 2's triage built one row per (row, column) and cloned the whole column map into each** — quadratic in the columns of a dataset, which is what made `C_massive`'s `run_2` reach 37 307 MB in `gate.triage` (block 20b's memory measurement). `triage_rows` now builds a row only for the columns the triage actually reads (`DeclaredFunction::columns_read_in(dataset)`: the column of a `Copy`/`Decode`, the join columns of a `CopyJoined`/`FlagIfExists` qualified with the dataset of the row, the `by` columns of a `Rank`, nothing for `Constant`/`Unsupported`) and each row's `others` holds only the columns **its own** function reads, not the union of every function of the table. `ObjectFacts` no longer keeps the `distinct`/`shapes`/`forms` maps of every column (the values live in each `ColumnFacts`), which removed a second copy of the same data. The triage results are unchanged: the figure every set compares is the same as before the change. | The engine, not the data: the peak was the price of a data structure, not of the work, and a gate that needs 37 GB to look at 10.8 M values cannot run on the machine docs/14 §4 sizes. | `crates/crucible-pipeline/src/gate2/{build,triage}.rs` (`triage_rows`, `columns_read_in`, `ObjectFacts`) |
| D-236 | **The close act binds the loss and exclusion register's content, and carries no audit archive, because this build writes neither `crucible.loss_register.v1` nor `crucible.audit_archive.v1`.** Criterion 10 of docs/22 §6.2 asks for the hash of the signed loss and exclusion register; the engine has the whole content of it in the signed plan (the `dropped` columns with their reason code, source outcome, triage class and proof digest), so the act carries the BLAKE3 of that content in JCS, which is exactly what the register has to say. Criterion 11 asks for the hash of `crucible.audit_archive.v1`, the certified copy of the legacy audit trail with its join-key index (`docs/20` §11.2, `docs/23` §6.1); the engine does not write that document — no `archive.write` method, no `AUDIT_ARCHIVED` event — and the extract of A carries the ODM `AuditRecord` **counts** in its manifest, not a copy of the trail, so there is no artifact whose digest the act could bind and the field is **`null`**. Neither field is ever filled with a hash of something that does not exist. | A digest must be the digest of a real artifact: writing the two documents is its own block (the archive needs the join-key index against the ledger, the register needs its signature at sign-off 2), and until then the act says what it can justify and nothing more. | `crates/crucible-engine/src/host.rs` (`loss_register_digest`, `audit_archive_digest`), `crates/crucible-engine/src/gates.rs` (`close_act`) |
| D-237 | **Block 20b's `columns_read` made a `copy_joined` / `flag_if_exists` unprovable: the join columns are declared bare and were looked up qualified.** `DeclaredFunction::columns_read` returned the join names exactly as the template declares them ("the same names in both datasets"), while `triage_redundant` reads them as `<dataset>.<name>` and the rows carry only qualified names — so after 20b a row never held its join columns, `complete` was false on every row, the counter was non-zero and the column was triaged `CLINICAL` for a reason that was not the data's. Before 20b the row carried every column of the table and the lookup resolved. The reader is now `columns_read_in(dataset)`: the join names are qualified with the dataset of the row, `of` and a `rank`'s `by` are returned as declared. The defect was found by reading the two sites against each other, not by a figure: **no test set declares a same-dataset `copy_joined`** (A_control's `copy` names `SV.SVSTDAT` from another dataset, and its `flag_if_exists` declares `per` instead of `join`, which `declared_function_of` does not parse), so no figure of A_control, B_poor or C_massive changes — the three runs are compared against `EXPECTED.json` as they stand. | The engine, not the data: a proof that cannot find the column it needs is not a proof, and a triage class decided by a lookup that cannot resolve is not evidence. It made a check *stricter* (a provable redundancy stayed `CLINICAL`), so it never relaxed anything, which is why no figure flagged it. | `crates/crucible-pipeline/src/gate2/triage.rs` (`columns_read_in`, `a_function_names_the_columns_it_reads`), `crates/crucible-pipeline/src/gate2/build.rs` (`triage_rows`) |
| D-238 | **The `final_row_status` of a pair is keyed by its ASCII form in the close act.** The act is canonical JSON and JCS refuses a non-ASCII key (`docs/02` Part C, `docs/20` §0.3), so the arrow of a pair name is written `->` (`VS->VS`) exactly as the machine's artifacts do (D-175). The first A_control run of block 22 failed on `project.close: the act is not JCS` for this reason; the pair is still named, never abbreviated, and the engine says which pair in its messages. | The act has to be JCS to be signed, and JCS and `BTreeMap` only agree on ASCII keys. | `crates/crucible-engine/src/gates.rs` (`run_final_row_status`), `crates/crucible-engine/src/machine.rs` (`ascii_key`) |
| D-239 | **`verifier-py` did not implement D-208's month tables, so C_massive's dates never parsed and the independent auditor held every row.** The engine resolves a rule's month table by locale (`en-upper-3`, `en-lower-3`) **or** by the month format token of the source (`MON`, `mon`, `MONTH`, `Month`); C_massive's hand-written rule writes `month = "MON"` (D-208). The auditor knew only the two locale names, so `_month_of` answered `None`, `parse_date` raised `TYPE_MISMATCH` and every row of `DM` (6 000), `AE` (14 950) and `CM` (21 330) was held as `T5`. The first C_massive run with Auditor 2 (block 21) failed at GATE 3.2 for this reason; A_control and B_poor use `en-upper-3` and passed. The auditor now resolves the six names to the same four tables the engine does, and an unknown name is still `None`. | The engine, not the data: an independent implementation that does not know the same table names as the engine is not independent evidence, it is a different rule. The defect made the auditor **stricter** (it held rows the engine transforms), so no check was relaxed by finding it. | `verifier-py/crucible_verifier/ops.py` (`_month_of`, `_EN_*`) |
| D-240 | **`verifier-py` did not implement D-207's `when_unit` and `factor` of `normalize_unit`.** The engine converts only the unit `when_unit` names and writes every other row unchanged, and it takes the factor from the operation when the template carries it (`factor`), falling back to the `units.toml` entry of `from` or of the unit. C_massive's `VS.WEIGHT` declares `when_unit = "LB"` and its own `factor = 0.45359237`; the auditor ignored both, looked every row up in the rulepack and refused all 61 212 rows of `VS` as `AMBIGUOUS_FORMAT` (the same run as D-239). The auditor now mirrors the engine's order — `when_unit` before the analyte and before the type of the value, the operation's `factor` before the rulepack — so a row that is not converted is written unchanged and never raises for its analyte or its value. | The engine, not the data: the same argument as D-239, and the same direction — the auditor was stricter, never looser. | `verifier-py/crucible_verifier/ops.py` (`op_normalize_unit`) |

---

## 5. What is **not** verified by an automated test

Stated here so that no report can imply more than was checked.

### Phase 0

1. **A remote client is rejected** (test 58): the pipe is created with
   `PIPE_REJECT_REMOTE_CLIENTS` and the constant is asserted in the source, but
   the behaviour needs a second machine. Structural check only.
2. **The actor is the client's account and not the host's** (test 58): with a
   single account both SIDs are equal. What is verified is that the SID comes
   from the pipe client token and never from the message
   (`a_client_cannot_type_its_actor`). The cross-account case is a manual check.
3. **BitLocker and firewall probes** run against the real machine only when a
   preflight is executed by hand; the unit tests use the `Probes` trait.
4. **Authenticode**: nothing is verified because there is no certificate
   (Q-13); the profile is `dev_unsigned`.

### Phase 1

1. **The Veeva spike** (docs/15 §3) was not executed: no sandbox, no network.
   Nothing in `spike/` exists and no unknown of docs/09 §9 was answered
   (Q-25).
2. **A vendor CDE file**: the reader is tested against CRUCIBLE's own CDE-like
   format (docs/25 §2.8), which is the only one that exists; the vendor's
   schema is not public (I18) and the field-by-field reading is a spike item.
3. **A vendor SDS workbook**: the reader is tested against the directory of
   CSV sheets of V_vault; an `.xlsx` workbook is not read (Q-22).
4. **The Parquet and Excel contract adapters** are not written (D-16).
5. **Test 79 against the regenerated V_vault**: green; the counts are compared
   with the set's own `EXPECTED.json`, so the test stays true if the set is
   regenerated with the same generator.

### Phase 2

1. **The A_control halves and the C_massive scale half of test 80** run in the
   `fixtures` step and are green (104 s for C_massive); they stay `#[ignore]`d
   because their `source/` directories are regenerated and not committed
   (docs/25 §6.1). The same holds for GATE 1 over B_poor and for the host's
   extract over B_poor.
2. **The IBM hexadecimal float → binary64 conversion** is tested on exact
   powers of two, on a SAS datetime and on the 9,615 `LBDTM` values of B_poor
   (read as serials), but it is **not** compared with an independent SAS
   reader: none is available offline. A value whose mantissa needs more than
   53 bits is rounded (D-21).
3. **The CSV, SQLite and Parquet source adapters** are tested on synthetic
   data only. No test set uses them as a source, and `testdata/B_poor/
   inspect.db` — which docs/25 §6.3 offers for exactly that — is not committed.

### Phase 3a

1. **The time-zone database itself** (H-138): the pinned rules of
   `crates/crucible-core/src/tz.rs` are checked against `tests/vectors/tz.jsonl`
   by Rust **and** by `verifier-py`, but no auditor can detect an error in the
   table (docs/01 §2.1, docs/20 §6). A zone outside the excerpt is refused
   (D-160).
2. **The Unicode simple case mapping** (G-21): it is not compared with an
   independent implementation and its Unicode version is not pinned.
3. **The operation vectors in `verifier-py`** (G-22): the 193 vectors of
   `tests/vectors/ops.jsonl` are checked by Rust only.
4. **The rulepack kinds `sas_date` and `sas_datetime`** are exercised only
   through B_poor's `sas_datetime_1960` rule (Q-56); no test set declares a
   `sas_date` rule or an epoch other than 1960-01-01.
5. **The package reader** is tested against the three `package.json` files of
   the sets; a package with a key this reader does not know is refused rather
   than read.
6. **The new commands over the named pipe**: `project.create`, `extract.start`,
   `run.create`, `run.list`, `contract.snapshot` and `goto` are tested at the
   host's `dispatch`, not through a pipe client. The pipe itself is covered by
   test 58 with the Phase 0 methods; the framing and the exit-code mapping are
   shared by every method.
7. **`K_idem` in escrow** (G-16) and **`source.fingerprint`** (G-17) belong to
   Phase 7.
8. **The `job_id` of a long-running GATE 1** is assigned and returned, but
   there is no job registry and no `job.progress` notification (G-18).


## Block 23 — N_nhanes through the host (H-265 settlement; findings F-1…F-6)

`testdata/N_nhanes` had, until this block, **no template, no rulepack and no decisions** (docs/25
§5A: the generator writes none). The test `n_nhanes_runs_from_the_host_and_its_seeded_defects_are_accounted`
(`crates/crucible-engine/tests/test_run_from_host.rs`) drives both the real package and
`variants/seeded_defects` through every host gate over the XP-301 design, with:

* `testdata/N_nhanes/template/n_nhanes_generic_odm.json` — the mapping of the `generic_odm` package
  onto the design: the casebook items of `DM`, the `SV` event source, `VS`, `LB`, `CM`; the new form
  `MHQ` of `DC-N_nhanes-02`; the new items of `DC-N_nhanes-03`; and the five **supplemental forms**
  of `DC-N_nhanes-04` (H-265, docs/23 §3.7): `CMSUPP` (4 columns), `DMSUPP` (17), `LBSUPP` (2),
  `SVSUPP` (1), `VSSUPP` (13). Each supplemental entry is `identity` (RAW-exact) except
  `LBSUPP.LBTESTCD`, the natural key item of the LB pair (`trim` + `map_enum`). The other design
  items of those forms are declared in `not_mapped_design_items`.
* `testdata/N_nhanes/rulepack/` — the date rules of B_poor (`date-dd-mon-yyyy`, `date-dmy`,
  `date-mdy`, `sas_datetime_1960`) and a text rule `text-trim`.
* `testdata/N_nhanes/design_changes/` — the four approved changes of the settlement of
  `testdata/N_nhanes/TRIAGE.md`: `DC-N_nhanes-01` (codelist extensions: 18 `LBTESTCD` codes, 15 of
  them terms of CDISC C65047 with their NCI code, and 7 `LBUNIT` codes of C71620, 1→2), `DC-N_nhanes-02` (new form `MHQ`, the 69 questionnaire items of `MH`, 2→3),
  `DC-N_nhanes-03` (50 items: 6 on `CM`, 25 on `DM`, 19 on `VS`, 3→4) and `DC-N_nhanes-04` (the
  37 supplemental items of `CMSUPP`, `DMSUPP`, `LBSUPP`, `SVSUPP`, `VSSUPP`, each form labelled
  "Supplemental data: source columns with no casebook item (H-265); no edit checks", 4→5).
* `testdata/N_nhanes/decisions.json` (the real set: the four sponsor approvals, 162 `SKIP` in the form `CM`
  and three `CORRECT`, see below) and
  `testdata/N_nhanes/variants/seeded_defects/decisions.json` (plus the two date policies, the
  amendment `AMD-NN-03`, the rulepack rule `NN-05` and the eight row decisions of NN-01, NN-04 and
  NN-06, and the same 165 row decisions). No column decision and no `SPONSOR_DECLINED` in either file.
* `testdata/N_nhanes/sites.csv` — the 30 pseudo-sites `134-1`…`148-2` with the US time zones the
  generator assigned (`site_tz`, round-robin in site order).

Both runs close (`stage CLOSED`), zero held rows, zero readback mismatches, `missing_in_v = 0`,
`unexpected_in_v = 0`, `design_check_defects = 0`, and the loss and exclusion register has no
`ARCHIVED_ONLY` data item and no `SPONSOR_DECLINED` (51 `data_item` entries `NOT_SENT`: the
structural, technical and empty columns, each once).

| pair | real rows | seeded rows |
|---|---|---|
| DM→DM | 300 | 300 |
| DM→DMSUPP | 300 | 300 |
| SV→SVSUPP | 600 | 600 |
| VS→VS | 300 | 300 |
| VS→VSSUPP | 300 | 300 |
| LB→LB | 14 431 | 14 433 |
| LB→LBSUPP | 14 431 | 14 433 |
| CM→CM | 484 | 486 |
| CM→CMSUPP | 646 | 648 |
| MH→MHQ | 300 | 300 |

**The 162 participants who take no medicine.** Their `CM` row says `RXDUSE = 2` and names no drug; `CMTRT` is
required, so since the rule "a row without the value of a required item is held" (`REQUIRED_MISSING`) the row
is held in `CM`. It is never loaded with an empty name, and no name is invented: the answer is loaded in
`CMSUPP.RXDUSE`, and a decision with `"form": "CM"` leaves the row out of that form only. The engine proves
it: a `SKIP` in one form is accepted when every cell that form would read is empty or is read by another form
of the dataset that loads the row (`gate3::transform::loaded_by_another_form`). Three more rows name the drug
`99999`, the NHANES code for "do not know": a signed `CORRECT` loads `UNKNOWN`, and the RAW layer keeps the code.

**Found on this set and corrected in the engine:** a design change that adds several items to an existing form
was applied in alphabetical order and failed the EXACT check against the destination, which keeps the order
of the document; the loss register left the dataset of a dropped column blank, counted 0 rows, and listed it
once per form.

Real set: `b_rows` 32 092, `b_cells` 160 620, 600 events with 600 event dates, `REHEARSED/VERIFIED
equal` 160 620, casebooks 300 written (20 before, 320 after). Seeded: `b_rows` 32 100, `b_cells`
160 654, `equal` 160 654, the same 600 events and 300 casebooks.

What the engine does with each seeded defect, **measured**:

* **NN-01 `DUPLICATE_ROW` — detected.** The four duplicate rows (VS ×2, CM ×2) are the rows the
  `SKIP` decisions keep out of B: `skipped`, `outcome NO_INFORMATION`, `reason DUPLICATE_ROW`,
  `VS a_rows 302 / b_rows 300`, `CM→CMSUPP 650 / 648`.
* **NN-02 `AMBIGUOUS_FORMAT` — NOT reported (F-1).** With the per-site date policy signed, the
  transform collapses the `parse_date` chain to the policy rule (`transform::ops_with_date_rule`
  → `rules: [date-mdy]`), so the ambiguous dates of site 144-1 parse silently (`01/04/2018` →
  `2018-01-04`, profile T1) and no `AMBIGUOUS_FORMAT` defect exists. The real set carries no date
  policy: its dates are `DD MON YYYY` and the 300 `DM` rows load with their consent date.
* **NN-03 `normalize_unit` g/L → g/dL — NOT expressed (F-2).** The XP-301 `LB` form has a **text**
  result (`LBORRES`, 20), so the template has no chain that could carry the conversion. After
  `DC-N_nhanes-01` the `g/L` unit is a `LBUNIT` code (`G_L`): the 22 seeded results of site 138-2
  (`LBXHGB`, `LBXMC` in g/L) load as written. The amendment `AMD-NN-03` is recorded but nothing
  attaches to it.
* **NN-04 `ORPHAN_REFERENCE` — NOT reported (F-3).** The subject key is a string of the structural
  key; nothing resolves it against the subjects object and `resolve_ref` is never added by the
  design. The two `CORRECT` decisions load the rows under the right subject (`key.subject 93719`,
  `94029`, the shadow keeps the raw `93179`, `90429`); no `ORPHAN_REFERENCE` defect exists.
  (The same holds for B_poor's BP-07: `compare()` never compared `defects`.)
* **NN-05 whitespace — trimmed by the template, no rule effect (F-4).** A `rulepack` step of the
  template is translated only for the `ascii-hyphen` shape (`replace.with == "-"`,
  `template::translate_rulepack_step`); any other text rule leaves the entry inapplicable (the
  whole entry is dropped and the build proposes a mapping instead). The template therefore trims
  `CM.RXDDRUG` / `CM.RXDRSD1` with the closed `trim` op (profile T1, `rule_effect 0`): values are
  `CETIRIZINE`, `ACETAMINOPHEN; OXYCODONE` — clean, but without the recorded rule effect of NN-05.
* **NN-06 `KEY_CONFLICT` — NOT reported (F-5).** `KEY_CONFLICT` is raised only by `resolve_ref`
  (two matches in V); two rows of the repeating `LB` form with the same (subject, visit, test) and
  different results are two item-group instances. The two seeded `LB` rows (`LBXNRBC`, `LBDNENO`)
  load as confirmed results, not for a key conflict.
* **F-6 — `PLANNED.new_items` counts a dataset that feeds two forms once per template structure
  entry.** `gate2::build` loops over the template's `structure` entries of a dataset and keeps a
  separate `mapped_sources` set per entry; after each entry it triages every column of the
  manifest object not mapped by **that** entry. With a supplemental form (`DM` feeds `DM` and
  `DMSUPP`; `CM` feeds `CM` and `CMSUPP`; `LB` feeds `LB` and `LBSUPP`; `VS` feeds `VS` and
  `VSSUPP`) the columns mapped to the sibling form look unmapped in each pass and are pushed as
  `NewItem`s: the real re-plan reports `PLANNED.new_items = 99` although `plan.json` maps, drops or
  consumes as structural key every source column (the test checks that coverage from `plan.json`
  and the extract `manifest.json`, not from the counter). The plan compiles and loads; the
  `undecided_columns` artifact (`columns_outside_plan`) is computed from the finished plan and is 0.
  A set that relied on the automatic design-gap draft would be blocked by the cap, though.
  **Corrected 2026-12-15** (`gate2::build::settle_new_items`, `event_source_columns`): once every
  structure entry of a dataset is read, a column some form of the dataset maps is not a new item, a
  column no form maps is one new item, and a column an event source reads (the visit date
  `SV.SVSTDAT` of `SV→event` beside `SV→SVSUPP`) is none. Three unit tests (they failed before the
  change); the host run of N_nhanes reports `PLANNED.new_items = 0`, real and seeded (was 99).
  B_poor's GATE 2 test still proposes 5 and drafts its design changes.

Also observed: `did_not_occur_rule` declared **0** events (`package_events_dno 0`): the rule covers
only events of event groups that some event source feeds (`fed_by_source`), and the 9 scheduled
groups `WK02`…`FU` of the XP-301 design are fed by no dataset of N_nhanes (only `SCR` and `BL`
are). Neither the rule nor the design flags those 2700 missing scheduled events.

## H-266: rows the casebook cannot take go to the supplemental form

**Decision and mechanism.** `RowAction::LoadSupplemental` (`LOAD_SUPPLEMENTAL`) is a row decision with a mandatory
`reason_code` and a reference (`sponsor_signoff` or the new `reference` field); `row.decide` refuses an incomplete
one and `open_items` does not treat it as an open item. A template structure entry (and the `PlanPair` it builds) may
declare `row_scope = "decided_supplemental"`:

* the pair reads only the rows whose `row_in_form` decision is `LOAD_SUPPLEMENTAL`;
* GATE 2 generates an `identity` mapping for **every** source column of the dataset (to the item of the same name
  in `<FORM>SUPP`) plus `SUPPREASON` and `SUPPSRCKEY`; explicit template entries for that form stay in the pair;
* GATE 3 (Rust and `verifier-py`) builds the row from the RAW cells: every non-empty source column as exact RAW
  text, `SUPPREASON = "<reason_code> (<reference>)"`, `SUPPSRCKEY` = the RAW values of the pair's natural key joined
  with `|` (the `row_ordinal` when none); the form repeats, with the subject/event keys of the casebook pair. For
  rows outside the scope, explicit template mappings still run (B_poor's `DMSUPP` keeps the H-265 `DM.ETHOTH` rows
  for every DM row), and a pair without explicit entries emits no row for them.
* Every normal pair (`SKIP`/`SPONSOR_DECLINED` logic and the H-265 column supplemental pairs) treats a
  `LOAD_SUPPLEMENTAL` row as not sent; its `SkippedRow` outcome is `LOADED_SUPPLEMENTAL`. Coverage counts its cells
  as `consumed` (sparse rows allowed for a supplemental pair), `row_outcome` reports `LOADED`, and
  `final_status::PairRows` adds the skipped supplemental rows to `LOADED_CREATED` (never `ARCHIVED_ONLY`).
* For `DEST_COLLISION` subjects the package writer allows only `*SUPP` form rows beside the existing casebook
  (`package.rs`); events needed by those rows are written normally and the destination reports the events that
  already exist as `ALREADY_EXISTS`, never overwriting them. The readback counts the site's pre-existing forms as
  `only_in_v` and compares the supplemental rows (`readback::reconcile_rows` takes the top-up casebooks); GATE 4.5 /
  5.5 mark supplemental rows created and exclude existing casebooks with no non-supplemental rows from
  `collision_casebooks`. A dataset whose only pair is `decided_supplemental` (B_poor `SV`) still has its
  `<dataset>→events` pair in the close act.
* The plan schema, template reader, `verifier-py` plan reader and `docs/20`/`docs/03`/`docs/11`/`docs/25` carry the
  new field/action. Testdata of `B_poor`: `DC-B_poor-04` makes `DMSUPP` repeating and `DC-B_poor-05` extends
  `DMSUPP` and creates `SVSUPP`, `VSSUPP`, `LBSUPP`, `AESUPP`, `CMSUPP` and `SCSUPP` (one text item per source
  column + `SUPPREASON` + `SUPPSRCKEY`); the template declares the seven `decided_supplemental` pairs; `decisions.json`
  has 462 `LOAD_SUPPLEMENTAL` row decisions (`BP-06` copy with `SPN-02`, the 461 `BP-31` rows with `SPN-03`);
  `SPN-02`/`SPN-03` become `LOAD_SUPPLEMENTAL` decisions (`routes` in `EXPECTED.json`). Supplemental-form items do
  not count towards `max_new_items_per_study` in the testdata's `proposed_items` (they carry `"supplemental": true`),
  so the `design_gap` variant remains `4 + 8 = 12 > 10`.
* Measured B_poor main package: `ARCHIVED_ONLY` 0 on every pair, rows `SPONSOR_DECLINED` 0, rows `LOADED` 11,258;
  supplemental forms: `DMSUPP` 50 (48 H-265 rows + 2 decided), `LBSUPP` 397, `SVSUPP` 22, `VSSUPP` 22, `AESUPP` 4,
  `CMSUPP` 13, `SCSUPP` 2 (`462` decided rows in total); register 31 entries; casebook version 6; readback equal
  99,335, mismatches 0; the 20 pre-existing casebooks keep their 18 untouched hashes and `9001`/`9002` differ only by
  the added supplemental forms (the test `preexisting_changed` names them).

---

## W0 — integrity of approvals and sealed files (2026-12-15)

Closed in the worktree `wip/w0-integrity`; the audit rows are H-267–H-272 of `docs/19`.

* **Design-change approval.** `design_change.approve` (Supervisor, `APPROVE_DESIGN_CHANGE`)
  records `DESIGN_CHANGE_APPROVED` with the BLAKE3 of the change document. `design_change.apply`
  looks up that event for the `change_id`, requires its `document_hash` to equal the file's hash
  (`PRECONDITION_FAILED` if absent, `HASH_MISMATCH` if different) and passes the hash to
  `gates::apply_design_change`, which checks it again. Review fields in the file are still checked
  but are no longer the authority. The test harness approves each scripted change through the host
  and first asserts that applying without the event is refused.
* **External sign-off.** `signoff.attach` takes `document_path`; the host reads and hashes the
  document with BLAKE3, refuses a different declared `document_hash` (`HASH_MISMATCH`) and archives
  it under `projects/<id>/signoffs/<hash>.bin`. The stored sign-off and the
  `EXTERNAL_SIGNOFF_ATTACHED` event carry the computed digest and the archived path.
* **Sign-off 1 evidence.** `evidence.required` returns the mappings whose chain parses a date
  (`date_column`) or whose target is a required item (`required_item`), each with the plan's
  `evidence_hash`; `evidence.ack` records `EVIDENCE_ACKNOWLEDGED` with that hash (refusing a
  different declared hash). `gate.signoff1` refuses while an item of the current plan is missing.
  `gates::signoff1` refuses `DEFERRED` mappings. The sweep covers all mappings through the
  `signoff1_evidence` helper in `gates.rs`. The runner acknowledges them through the host.
* **Close act.** `sign_the_act_again` refuses `same_actor` with `SAME_ACTOR_BOTH_APPROVALS` unless
  `[runtime.security] allow_single_identity_close_for_tests = true` (default false). Only
  `tests/common/mod.rs` sets it; the close event and answer declare `single_identity_test_mode`.
* **Auditor verdicts.** Auditor 1 computes its verdict from `transform::result_reconciles` and
  `verifier-py` from its own `result_reconciles` plus tranche sums; `audit::Coordinator` commits to
  that verdict. A fail from either auditor stops GATE 3.2.
* **Atomic writes.** Engine `write_durable` (temp sibling, fsync, rename, `sync_directory` through
  `platform.rs` on Windows), pipeline `atomic::write_atomic` (std temp + fsync + rename) are used
  for B outcomes/events, package files and manifests, extract manifest/side streams, close acts,
  design copies/rebased requests, package dry runs. Chain segments already use `fsutil::atomic_write`.
* **No silent fallbacks.** `Study::current_design_path`/`target_design_path` return `Result`,
  `archive::read_plan` returns `Result<Value>`, and `sidestreams::read` returns `Result` (a missing
  side-stream file is empty; an unreadable or malformed one is an error with its path).
* **Second blind audit engine items 1–14.** (1) `tz.rs` and `tz.py` model Santiago (Chile 2019),
  Jerusalem (Israel 2014) and Auckland (New Zealand 2007), including southern-hemisphere seasons
  across the year boundary; vectors added to `tz.jsonl`. (2) `century_pivot` is mandatory
  (`PLAN_INADEQUATE` in Rust; `ValueError("PLAN_INADEQUATE")` in Python) and partial known
  month/year range checks are enforced. (3) `readback` carries the CDE derivations (`age_years`,
  `bmi` recomputed exactly) and only classifies a difference `RULE_EFFECT` when the recomputed value
  equals what V holds; otherwise `READBACK_MISMATCH`. (4) `load_and_read_back` reads back events,
  queries and attributes from the target extract, compares them with the package rows (excluding
  events of casebooks that existed before, classifying queries whose target is absent as orphaned
  and refusing missing queries whose target exists) and GATE 4.5/5.5 report those counts. (5)
  `audit verify` requires the project chain of an existing project and every act the run machine
  state requires; `chain::verify_file` fails on an unreadable file. (6) sign-off 1 checks above.
  (7) `LineageManifest::root_verifier_py` is `Option<String>`, written `null` (schema allows
  string|null) until `verifier-py` recomputes the closure. (8) tranche `a_rows`/`a_cells` are
  computed from the distinct source ordinals and source column count; pair-level `held_rows` and
  `manual_review_count` were dropped from the tranche struct (they have no B profile tranche). (9)
  Reference/List/Binary values produce `TYPE_MISMATCH` defects in Rust and Python and are never
  `Debug`-formatted into B. (10) multi-member XPT files and files ending in an all-blank 80-byte
  record are refused explicitly; padding shorter than 80 bytes keeps D-27. (11) side streams error.
  (12) coverage classifies each B cell from its own mapping (`origins_of_pair`). (13) verdicts
  computed. (14) `gate.plan` no longer excludes assertion #6; the test harness calls
  `contract.snapshot` after `run.create`.
* **Resident expectation (H-266).** `testdata/RESIDENT_EXPECTED.json` was regenerated with
  `python -m crucible_testdata resident`; `testdata/C_massive/source` is a directory junction to the
  main data tree (not copied, not committed). The sequence is now casebook versions 1 → 2 → 7 → 8
  (B_poor writes 50 casebooks, 2 of them existing subjects topped up, 99,335 values equal); the
  C_massive generator's `RESIDENT_BASE_VERSION` and its `EXPECTED.json`/`MANIFEST.json` were updated
  to base 7 / final 8 and `docs/25` §8.4 and `docs/10` §0.3 carry the new versions.

---

## Block W2 — realistic detection of random defects (2026-12-15)

The random injector (`testdata/gen/crucible_testdata/inject/`, docs/25 §11) can now be run through the host
(test `injected_variant_runs_from_the_host`) and scored. GATE 3 and `verifier-py` were extended with the
same checks, from the specification and without reading `INJECTED.json`:

- **Declared ranges** (`ranges.toml`, docs/13 §5): numeric or ISO-date bounds, optional `when` condition on a
  RAW source column (per-test lab ranges) and unit matching. A violation on a mapped value is a **T4 soft
  defect** carried in the loaded row's `defects` (and merged into the held row's defects when the row is
  already T5); a signed `ACCEPT` amendment covers named cells and resolves it (B_poor BP-20). A range on an
  unmapped column with date bounds is validated on its RAW text with the rulepack date rules and the signed
  per-site date policy (A_control's dropped `QS.QSDAT`, N_nhanes `SV.SVSTDAT`).
- **Event dates**: parse/ambiguity/range defects of an event-date component are written to
  `EventTable.defects` (`EventDefect`) instead of being dropped silently; the event date range applies to
  the declared source column. Subject-key shape outliers in an event source produce `TYPE_MISMATCH`
  event defects (the consistent rename of `subject_id_format`).
- **Declared required columns** (`required.toml`): an empty RAW value holds the row with `REQUIRED_MISSING`.
  Only columns that are non-empty on every row of the clean set are declared; optional columns with real
  missings are not, because a real missing value cannot be told from an injected blank.
- **Syntactic checks** of every text cell: surrounding whitespace / tab / NBSP / control characters
  (`TYPE_MISMATCH`), mojibake sequences `Ã`, `Â`, `â€`, U+FFFD (`ENCODING_INVALID`) and decimal comma
  (`TYPE_MISMATCH`). They are soft defects (T4, recorded on the loaded row), never a silent pass.
- **Row-level identity**: an exact duplicate RAW row beyond the first is `DUPLICATE_ROW` (repeating
  containers have no other duplicate check); two undecided rows sharing the natural key *and* the RAW
  sequence order-by values with different content are `KEY_CONFLICT`; a form row whose subject has no
  event instance is `ORPHAN_REFERENCE` (other missing placements remain `HIERARCHY_INCOMPLETE`); a
  subject key whose digit/separator shape differs from the dominant shape of its pair is
  `TYPE_MISMATCH` (the consistent rename is caught in DM/DS pairs and in the SV event source).
- **Codelists**: a `map_enum` miss on a `Codelist`/`UnitCodelist` field is `CODELIST_CODE_UNKNOWN` (not
  `PICKLIST_VALUE_ABSENT`); for N_nhanes the LB natural key no longer includes the result `LBORRES`
  (the key is site, subject, visit, test code), so a key conflict is detectable.

Undetectable classes are stated with their reason in docs/25 §11.3 and KNOWN_LIMITATIONS §2b: a ±1 h
timestamp shift with no external clock, truncated free text with no dictionary, censor markers in a text
result field (legitimate in A_control), optional columns missing in the clean data, and exact unit
conversions where both units are allowed and the quantity is preserved. The same rules are mirrored in
`verifier-py` (`chain.py`, `transform.py`, `events.py`, `rulepack.py`); `verifier-py vectors` stays green
(215 ops, 24 canonical, 24 digest, 13 keymap, 7 merkle, 35 regex, 53 tz, 7 age).

## Third blind audit — what it found and what was corrected (2026-12-15)

Three auditors read the project without seeing each other's report or ours. Each finding was checked in the code
before it was accepted. Corrected on `wip/audit-fixes`, each rule of GATE 3 in the engine and in `verifier-py`:

* **Sign-off 2 ignored the rows of B that break a declared rule.** A T4 row was loaded although nobody had corrected
  or accepted it. `open_items` now counts them (`undecided_soft_rows`) and refuses. Consequence: the seeded N_nhanes
  needs two more `ACCEPT`, and C_massive's `ACCEPT` **by scope** (P-025, no list of cells) had no effect at all; a
  scope (dataset, column, sites) now accepts the `OUT_OF_RANGE` values of its column, and nothing else.
* **The rows that wait were not listed.** `worklist.json` and the Decisions screen name each one by the address a
  decision uses (`xpt_row`, not `row_ordinal`), with its columns and reasons and no value.
* **Key conflicts.** Every row of a group is held (the first one used to load), the accession number is left out of
  the comparison, and an `order_by` that names an item is read through its source columns. B_poor's BP-06 went from 2
  rows reported to its 6.
* **Orphan records of log forms.** A row of a form with no scheduled visit loaded under a subject that does not exist
  (B_poor BP-07, N_nhanes NN-04). This closes F-3; F-5 is closed by the point above.
* **Corrections and their defects.** A `CORRECT` clears the range, text and `required.toml` defects of its column; a
  duplicate with a decision is not marked again; a decision on a column that does not exist, and a `required.toml`
  that names one, are refused.
* **Events.** A read error of an event source stops the gate; a selected row that names no event is
  `HIERARCHY_INCOMPLETE` instead of being dropped; a signed `event_date` clears the defects of its row;
  `assign_unscheduled` settles that defect for the visits it places (BP-10). A visit of an event source with no
  date is `REQUIRED_MISSING` without a line in `required.toml` (BP-12: B_poor has no such file, so nothing was
  reported).
* **Values.** A local time was written with `Z` and the offset added to it (no set reached it); impossible dates and
  malformed `DateTime` are refused by GATE 4 and the EDC adapter; "SÃO PAULO" is no longer read as broken encoding.
* **Package, close and archive.** The byte count of the package adds all its files; a package cannot name a file
  outside its directory; an abandoned run no longer blocks the close; `signoff2.json` says when one account gave both
  sign-offs; `audit.verify` checks the encrypted files of the archive (`stored_b3`).

Confirmed and left open: `delivery/statements/KNOWN_LIMITATIONS.md`, §2b, §3 and §3b.

---

## Block W6/W7 — data at rest and operations (2026-12-15)

| # | Decision | Why | Where |
| --- | --- | --- | --- |
| D-241 | **One age X25519 data key per project, stored as `keys\<project>.data` wrapped by DPAPI (the KEK of the MVP), and a process key registry in `crucible-pipeline::atrest`.** Files are written as `<name>.age` by `write_atrest`; `read_plain` decrypts to memory using the longest registered directory prefix; registering a parent (key rotation) supersedes nested entries. | docs/14 §4.2-§4.3 require age for PHI and the key held as today; transparent reading inside the engine avoids threading a key through every pipeline call; no plaintext touches disk. | `crates/crucible-pipeline/src/atrest.rs`, `crates/crucible-engine/src/keys.rs` |
| D-242 | **Manifests keep `FileRef.bytes` and `FileRef.plain_b3` of the plaintext; encrypted paths end in `.age`.** `unencrypted = false`. | Content hashes and `extract_hash` are defined over the plaintext (docs/20 §0), so encryption does not change the identity of an extract; the path names the ciphertext. Age ciphertext is randomised, so only the plaintext is byte-identical across two extractions (docs/14 §9.1). | `crates/crucible-pipeline/src/extract/{mod.rs,blocks.rs}` |
| D-243 | **Auditor 2 receives a process-temporary plaintext view of the encrypted extract under `<data_root>\tmp\`, deleted when the verifier ends; the signed decisions are decrypted by the verifier with `CRUCIBLE_DATA_KEY` passed in the child environment.** | The pure-Python age decryptor is too slow on a large extract (A_control: 157 MB of snapshots), so the host decrypts the snapshot files it needs to a temporary folder for the child's lifetime; the key stays out of argv and logs, the copy is under the data root and is removed on success, failure or drop. | `crates/crucible-engine/src/auditor2.rs`, `verifier-py/crucible_verifier/extract.py` |
| D-244 | **`key.rotate` generates a new data key and re-encrypts every `.age` file of the project except `archive\`.** It stores the new key after re-encrypting and records `DATA_KEY_ROTATED` with fingerprints. | Rotation "re-wraps" the project: the old key no longer opens the files, the archive keeps its separate archive identity, and no event carries key material. K and K_idem are not rotated (docs/14 §4.4). | `crates/crucible-engine/src/ops.rs`, `crates/crucible-engine/src/host.rs` |
| D-245 | **Backup format `CRUCIBLE-BACKUP-V1`: magic + u64 header length + sealed `crucible.backup.v1` manifest + concatenated file bytes in manifest order.** `backup.restore` verifies signature, `files_root`, every per-file BLAKE3 and `audit verify`; on failure it removes the target folder. | Self-contained single file with a hashed manifest (prompt W7), no new dependency, deterministic restore order and fail-closed cleanup. | `crates/crucible-engine/src/ops.rs`, `schemas/backup.v1.json` |
| D-246 | **Purge is a whitelist of what docs/14 §4.1 retains** (chains, manifests, plans, reports, acts, ledger, archive, signoffs, extract manifest/cellindex/preclass, run acts/state machines), plus the extract snapshot/profile/side streams and interventions when the act retains the extract. The close act `retained` / `purge_after` defaults are the concrete patterns of the table. `purge.execute` requires `CLOSED`, `PURGE` and the purge hold elapsed. | "purge leaves only what the act keeps"; the act is the project's declaration and docs/22 §6.4 makes the purge hold blocking. | `crates/crucible-engine/src/ops.rs`, `crates/crucible-engine/src/gates.rs`, `crates/crucible-engine/src/host.rs` |
| D-247 | **Log rotation is a rotating `FileLogSink` (10 MiB, 5 backups) plus `log.rotate`.** | W7 asks for log rotation; the application log has no PHI and its records are typed (docs/14 §5), so a plain size rotation is enough. | `crates/crucible-core/src/log.rs` |
| D-248 | **Open: package data CSVs and vaultsim readback extracts remain plaintext under the data root; each encrypted file is one age stream.** | `vaultsim` reads the package directory directly and the readback is written by the external test double; W6 encrypts extract snapshot/profile, tmp runs/spills, sealed B and signed decisions, and the materialized SQLite remains behind the SQLCipher feature (D-156). Encrypting package/readback requires handing vaultsim decrypted temporary copies or teaching the double to decrypt. The W6 writer encrypts a whole file as one age stream (decrypted to memory by the engine and `verifier-py`); the per-row-group sidecar of H-200 remains the documented scaling target for larger extracts. | `crates/crucible-pipeline/src/gate4/package.rs`, `crates/crucible-engine/src/gates.rs`, `crates/crucible-pipeline/src/atrest.rs` |

---

## Resident expectation realignment (2026-12-18)

| # | Decision | Why | Where |
| --- | --- | --- | --- |
| D-249 | **The B_poor oracle sends a set flag as the vault stores it (`true`), not as the legacy `Y`.** `ideal_packages` maps `a.value == "Y"` to `"true"`; every other value is sent as it is. | The engine, A_control's oracle and V_vault all write a set flag as `true`; the B_poor oracle's legacy `Y` made its readback vault differ from the engine's on every attribute it carried, so the resident step-2 snapshot root could never match. | `testdata/gen/crucible_testdata/sets/b_poor/outcomes.py` |
| D-250 | **The B_poor oracle computes a long legacy query id's short form with the engine rule: `QH-` plus the first 18 hexadecimal digits of the plain BLAKE3 digest of the legacy id, lowercase.** `short_query_id` had been an illustrative SHA-256 of 20 uppercase digits; `EXPECTED.json` now records the real value under `queries.long_ids[].short_id`, `blake3` is pinned in `testdata/gen/requirements.in` and `testdata/requirements.lock`, and the four set manifests were refreshed with the lock's new SHA-256 (their file lists unchanged). | The engine hashes the legacy id with BLAKE3 (`crates/crucible-engine/src/sidestreams.rs`, `short_query_id`). The two B_poor threads with a 64-character legacy id (casebooks `002|XP301-002-8006` and `002|XP301-002-8013`) were the only casebooks whose hashes still differed between the oracle's resident vault and the engine's; with the corrected rule the oracle's 374 hashes over the B_poor casebooks reproduce the engine's measured root `b9a1685edb06df09b0103910b0873dcf6ed8e2be4c917d4cf7cf3b761348a027` exactly. | `testdata/gen/crucible_testdata/sets/b_poor/outcomes.py`, `golden.py`, `docs/23-vault-edc-target.md` §6.2, `docs/25-test-datasets.md` §7.1 |
| D-251 | **The OQ and PQ runners capture each suite through `cmd.exe` into files under the system temp folder and wait with `System.Diagnostics.Process.WaitForExit()`, and the SQLCipher-feature test links a prebuilt OpenSSL when `-OpensslDir` (or `CRUCIBLE_OPENSSL_DIR`) is given.** `Invoke-CapturedProcess` merges stderr into stdout in arrival order (`2>&1`) so each cargo `Running <target>` line stays next to the results of the binary it names; captures live in `%TEMP%` because files under `delivery\` break the delivery package test that walks that folder; `-OpensslDir` sets `OPENSSL_NO_VENDOR=1` and `OPENSSL_DIR` because the vendored OpenSSL build needs a full Perl that this machine lacks. | A qualification run has to record a row per test against `TEST_INVENTORY.csv`: `Start-Process -Wait` stayed blocked after the child had exited (both PQ attempts stopped after `crucible-ui`), separate streams put every `Running` line before the results (five broker tests were reported not run), and the SQLCipher test could not compile without Perl. | `delivery/validation/validation_common.ps1`, `delivery/validation/run_oq.ps1`, `delivery/validation/run_pq.ps1` |
| D-252 | **`testdata/C_massive/decisions.json` records the resident casebook version the generator now produces: base 7, applied 8; `testdata/C_massive/MANIFEST.json` carries its new SHA-256.** | The committed file still said base 5 / applied 6 from before B_poor gained five design changes, while `RESIDENT_BASE_VERSION = 7` in `sets/c_massive/__init__.py`, `testdata/RESIDENT_EXPECTED.json` and a fresh generation all give 7 / 8; the PQ `verify` suite refused the set. | `testdata/C_massive/decisions.json`, `testdata/C_massive/MANIFEST.json` || D-253 | **A rulepack may declare the subject shapes the study accepts in `subject_shapes.toml` (`shapes = [...]`, one `#` per digit).** When the list is not empty, GATE 3 and the event table flag a subject only if its shape is not listed; when the file is absent or empty, the dominant-shape heuristic holds unchanged. The file is part of the rulepack content hash, and the Python verifier reads it with the same semantics. | `R_ist` has real subjects with a one-digit site code (`IST-7-00001`) next to two-digit ones (`IST-11-00001`); the dominant-shape rule flagged 47 valid subjects `TYPE_MISMATCH` and the host run could not pass GATE 3. A declaration in the rulepack is data the study signs, not a code change per study. | `crates/crucible-pipeline/src/transform/rulepack.rs`, `crates/crucible-pipeline/src/gate3/{transform,events}.rs`, `verifier-py/crucible_verifier/{rulepack,transform,events}.py`, `testdata/gen/crucible_testdata/sets/v_ist.py`, `docs/13-rulepack.md` §3.4, `docs/25-test-datasets.md` §2B.6 |
| D-254 | **IQ `-Layout msi` reads the uninstall registration of both contexts: per-user (`HKCU\...\Uninstall`, `UserData\<SID>\Products`) and machine (`HKLM\...\Uninstall`, `S-1-5-18`).** A per-user package that publishes its ARP entry under `HKLM` on the test machine is accepted, and after uninstall the checks require the entry it actually wrote to be gone. | The WiX package is per-user (`Scope=perUser`), but on this machine Windows Installer publishes its ARP entry under `HKLM` (`ALLUSERS=2`/`MSIINSTALLPERUSER` ignored for a UAC-compliant package). The check failed a correct install. | `delivery/validation/iq_verify.ps1` |
| D-255 | **The portable configuration template keeps `require_bitlocker = true`; the demo project is registered and opens on any local folder, and a run still needs GATE 0 green (BitLocker-encrypted data-root volume).** A regression test in `crates/crucible-engine/tests/test_first_start.rs` reads the template out of `build-portable.ps1`, checks it against `Config::validate` and runs `first_start_project` twice. | The template shipped `require_bitlocker = false`, which `Security::validate` refuses (the three GATE 0 keys cannot be turned off), so `project.create` in `first_start_project` failed with `INVALID_ARGUMENT` and the installed/portable engine never registered `prj_demo` on first start (seen in the installed smoke of 2026-12-18). | `delivery/release/build-portable.ps1`, `delivery/release/QUICKSTART.md`, `crates/crucible-engine/tests/test_first_start.rs` |
| D-256 | **`sign-test.ps1` runs `signtool sign` and `signtool verify` with `$ErrorActionPreference = "Continue"`.** | Windows PowerShell 5.1 turns a redirected native stderr line into a terminating `NativeCommandError` when the preference is `Stop`; `signtool verify` writes the untrusted-chain message to stderr, so the script aborted before reading the exit code and `-AllowUntrustedTestCertificate` never ran (found by a smoke test with a throwaway certificate). | `delivery/release/sign-test.ps1` |
| D-257 | **`validation_common.ps1` and `iq_verify.ps1` hash files with `System.Security.Cryptography.SHA256` instead of `Get-FileHash`.** | A Windows PowerShell 5.1 process started without a profile from a PowerShell 7 host (nested `powershell -NoProfile -File` from a pwsh-driven script) inherited the PowerShell 7 `PSModulePath` and could not autoload `Microsoft.PowerShell.Utility`: `Build-ValidationReport` failed with "Get-FileHash is not recognized" after every suite had already passed. The .NET hasher has no module dependency. | `delivery/validation/validation_common.ps1`, `delivery/validation/iq_verify.ps1` |
| D-258 | **`make-release.ps1` signs the three executables with one `sign-test.ps1` invocation per file (`-Files <exe>`).** The dry-run plan prints the same form. | `powershell -File` passes every argument as a plain string: `-Files a -Files b -Files c` was refused with "parameter specified more than once" and a comma list arrived as one path; the signed release build stopped at step (e1) before packaging. | `delivery/release/make-release.ps1` |
| D-259 | **The release scripts hash files with `System.Security.Cryptography.SHA256` (`Get-FileSha256` / `Get-LineHash`) and `sign-test.ps1` reads the signer hash from `signtool verify /pa /v` output instead of `Get-AuthenticodeSignature`.** | A Windows PowerShell 5.1 script started without a profile from a PowerShell 7 host inherits the PowerShell 7 `PSModulePath` and cannot autoload `Microsoft.PowerShell.Utility` or `Microsoft.PowerShell.Security`: `sign-test.ps1` failed at `Get-AuthenticodeSignature` on the test certificate and the hash helpers would fail the same way. Both now use APIs with no module dependency. | `delivery/release/sign-test.ps1`, `delivery/release/make-release.ps1`, `delivery/release/build-portable.ps1`, `delivery/release/verify-release.ps1` |
| D-260 | **`iq_verify.ps1` has `-AllowUntrustedTestCertificate`: with `-ExpectedSignerThumbprint`, a signature whose chain is not trusted on the machine is accepted when the signer is that certificate, and the check detail says so.** | The release is signed with a self-signed test certificate (no commercial certificate here); `Get-AuthenticodeSignature` reports `UnknownError` for that chain, so the IQ signature check failed a correctly signed build. With a trusted production certificate the switch is not needed. | `delivery/validation/iq_verify.ps1` |
| D-261 | **A constant template entry may name its union side beside `target` as well as inside it: an entry-level `"union_tag"` fills the targets that carry none.** | The C_massive `mapping_template.json` writes `"union_tag": "LB"` / `"LBLOC"` beside `target` on the `LB.LBSRC` / `LBLOC.LBSRC` constants, while `b_poor_generic_odm.json` writes it inside `target`. `parse_entry` ignored the entry-level tag, so both constants passed the constant-of-the-form test (D-123), bound to both `LB?LB` and `LBLOC?LB`, and the last one (`LOCAL`) overwrote the first: the three-set resident run of 2026-12-21 wrote `LBSRC = LOCAL` on 1,101,816 central-lab rows instead of `CENTRAL` and its `snapshot root after` fingerprint failed against `RESIDENT_EXPECTED.json`. `parse_entry` now reads the entry-level tag when a target has none (a target-level tag wins when both are present). Regression tests: `gate2::template::tests::a_constant_entry_names_its_union_side_on_the_entry_or_in_the_target` and the LBSRC sides in `tests/test_97_template_first.rs`. |
| D-262 | **The C_massive oracle writes the did-not-occur reason by the declared rule: `DISC` after the subject's last occurred scheduled event, else `MISSED`.** | `sets/c_massive/target.py` used the generator's dropout draw (`s.dropout_from`) instead of the template's statement ("reason DISC after the subject's last visit, else MISSED", `docs/04` ?2.17.3, the `DNO_EVENTS` declaration in `decisions.json`), which the migration computes from the `SV` rows and which `adjust_events` can move afterwards: the oracle marked 1,803 events differently (1,146 C_massive casebooks; trailing sporadic misses were `MISSED` in the engine and `DISC` in the oracle). The engine follows the declared rule on every C_massive subject. The oracle computes it as the engine does and `testdata/RESIDENT_EXPECTED.json` was regenerated: `step 3 snapshot_root_after` `b6bd397c?` ? `436e3404?`, every other figure unchanged. With that and D-261 applied to the engine vault of the failed run, the vault snapshot root is exactly `436e3404?`: the two divergences account for every difference between the engine and the oracle vault. |
| D-263 | **`crate-graph` declares `crucible-broker` (`core`, `ledger`, `load`), and the steps `tests` and `vectors(rust)` test `xtask` apart from the rest of the workspace.** | The broker was added without its row in the table (D-18). `cargo test --workspace` run from `cargo xtask ci` relinked `xtask.exe` while it was running, which Windows refuses (os error 5), so no test ran; both halves together still cover every crate, and a failure now prints its error output. `cargo_lock_blake3` is recorded again: the only changes since the recorded `Cargo.lock` are the `crucible-broker` package and one edge to the already locked `sha2`. | `crates/xtask/src/main.rs`, `docs/01` §2 |
