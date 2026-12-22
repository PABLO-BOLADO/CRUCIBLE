# CHECKPOINT_1 — Phase 1 (docs/15 §2)

**Signing profile: `dev_unsigned`** (`allow_dev_unsigned = true`; no
code-signing certificate — IMPLEMENTATION_NOTES.md Q-13).

**Status: the Phase 1 scope of docs/15 §2 is implemented, with one part that
could not be executed: the Veeva spike (Q-25).** The test of the phase (79,
Phase 1 half) is green.

---

## 1. What was built

| Crate | What it holds |
| --- | --- |
| `crucible-load` (new) | `cde` — the strict reader of the CDE-like design file into `StudyDesign`, the normalised `cde.json` writer and the reader's referential checks; `sds` — the rules list of the SDS and its hash; `edc` — the `TargetContract` of an EDC sink; `generic` — the generic object contract from JSON, with a key check that cannot drift from the structures; `file` — the contract of a CSV file from its header; `sql` — the contract of a SQLite database from its introspection pragmas; `sinks` — the seven declared sinks, their mode, version, phase and capabilities. |
| `crucible-core` | `contract`: `ItemPath` as the five-element array of docs/20 §11.6, the canonical CDE with its schema tag, `TargetRefusal` and the design-level checks (`check_form`, `check_item_group`, `check_item_target`, `check_codelist_code`, `check_unit_code`, `check_disposition`), `Capabilities::edc_common`. New module `csv`: an RFC 4180 reader with a declared dialect. |
| `xtask` | The crate-graph step now uses the explicit allowed-edge table of docs/01 §2 (6 crates), including the transitive rule that `audit` never reaches `pipeline`. |

Files: 7 new Rust files under `crates/crucible-load`, 1 new module in
`crucible-core`, 1 new numbered test.

---

## 2. Tests

```
cargo xtask ci
```
```
[PASS] fmt   [PASS] clippy   [PASS] deny (in house, 96 packages)
[PASS] crate-graph: 6 crates, every edge allowed by docs/01 section 2
[PASS] tests: 294 tests passed   [PASS] vectors(rust)   [PASS] canary
[PASS] value-display-lint   [PASS] hashes
[SKIP] vectors(verifier-py): verifier-py is Phase 5
[SKIP] pdfa: no PDF/A report exists before Phase 5, veraPDF is not vendored (I10)
cargo xtask ci: OK
```

`cargo test --workspace`: **294 passed, 0 failed, 2 ignored** (the vector
generators), against 244 at the Phase 0 checkpoint.

| Numbered test | File | Result |
| --- | --- | --- |
| **79, Phase 1 half** — the EDC design contract | `crates/crucible-load/tests/test_79_edc_design_contract.rs` | 11 passed |

What test 79 (Phase 1 half) checks:

1. The V_vault design reads into the contract with the counts the generator
   recorded in its `EXPECTED.json` (13 event groups, 13 events, 8 forms,
   8 item groups, 75 items, 29 codelists with 196 codes, 5 unit codelists,
   the derived item `VS.VSORRES_BMI`).
2. CRUCIBLE's JCS reproduces the canonical form the Python generator recorded:
   `SHA-256(JCS(cde.json))` equals `design_sha256`.
3. `contract_hash` is stable across reads and binds the SDS and the API
   version.
4. The normalised document validates against `schemas/cde.v1.json`, which is
   closed.
5. The file written to disk is the canonical CDE, so the hash is recomputable
   from it.
6. Eighteen kinds of unknown construct are reader errors, each with a path.
7. A reader error never carries a value of the design (canary).
8. The SDS supplies the six rules with their reads and writes; a derivation
   writes its target, an edit check writes nothing, a cross-form read is
   resolved.
9. Without an SDS the design has no rules, `sds_hash` is null and the derived
   item still cannot be mapped.
10. A target that is not in the design is refused (form, item group, item,
    codelist code, unit code), a derived item is refused, and
    `value_set_extension` is refused.
11. The package sink's contract binds the design, and a new casebook version is
    a different contract.

The Phase 3 half of test 79 (a **plan** that maps onto such a target does not
compile) belongs to the plan compiler of Phase 3; the design-level refusals it
will call are implemented and tested here.

---

## 3. Criteria

docs/15 §2.3 has no checkpoint row for Phase 1. Against the phase contents of
docs/15 §2:

| Phase 1 content | Verdict |
| --- | --- |
| `TargetContract` + `Sink` | The traits exist (Phase 0); `EdcContract` and `GenericContract` implement the first. |
| Generic contract adapter | Done (JSON; YAML not accepted, D-15). |
| Files adapter | CSV header done; Parquet schema deferred to Phase 2 and Excel to Phase 6 (D-16). |
| SQLite adapter | Done, through the introspection pragmas. |
| EDC design contract from `cde.json` | Done, strict, with the normalised `cde.json` and `contract_hash`. |
| The `Sink` trait with the four sinks declared | Done: all seven sinks of docs/05 §4 are declared with mode, version, phase and capabilities; none is implemented (5, 7 and 9 are their phases; `sink_edc_internal` is an interface). |
| Vault EDC spike (§3) | **Not executed**: no sandbox and no network (Q-25). |

---

## 4. Deviations from the specification

| # | Deviation | Why |
| --- | --- | --- |
| 1 | The Veeva spike of docs/15 §3 was not executed and `spike/` does not exist. | No sandbox and no network; the plan says the spike does not block the MVP. |
| 2 | The design's rules come from the SDS only; `cde.json`'s own `rules[]` is validated and dropped. | docs/05 §1.6.5 and docs/20 §11.6 say so; it is also what makes the `no_sds` variant behave as docs/25 §2.6 requires (Q-20). |
| 3 | `ItemDef` has a `derived_by` field that docs/05 §1.6.2 does not list. | The CDE-like format has it and test 79 needs it (Q-19). |
| 4 | The canonical CDE includes the `schema` tag. | So that the file on disk is the canonical CDE (Q-27). |
| 5 | `crucible-core` has a `csv` module that docs/01 §3.1 does not list. | One CSV reader for two crates that must not know each other (D-14). |
| 6 | The generic contract is JSON only. | No YAML parser on the dependency inventory of docs/14 §10 (D-15). |
| 7 | The Parquet and Excel contract adapters are not written. | They need the Parquet reader (Phase 2) and the Excel source (Phase 6) (D-16). |

---

## 5. Open questions raised by Phase 1

Q-19 `derived_by` · Q-20 the CDE file's `rules[]` · Q-21 enum names in the
generic contract · Q-22 `sds_hash` of a directory · Q-23 SQLite type mapping ·
Q-24 the codelist source kinds · Q-25 the spike · Q-26 `*` in an item path ·
Q-27 the schema tag in the canonical CDE. G-04: the plan's two `SinkKind`s.

---

## 6. What Phase 2 needs from the owner

1. **Q-25** — a sandbox and credentials for the spike, or a decision to build
   the mock from the public API reference.
2. **Q-19 to Q-24, Q-26, Q-27** — confirm the readings above; they are all
   visible in the contract hash and in `cde.json`.
3. **The Parquet dependency.** docs/14 §10 lists `arrow` / `parquet`; neither is
   in the offline crate cache and the rules forbid the network. Phase 2 needs
   Parquet for the extract and for B. Either the dependency is made available
   (a vendored copy or permission to fetch it), or CRUCIBLE writes a minimal
   Parquet writer and reader of its own — a deviation with a real risk, since
   nothing on this machine can read Parquet to check it. The decision is
   recorded as **Q-28** and is the first thing Phase 2 needs.
