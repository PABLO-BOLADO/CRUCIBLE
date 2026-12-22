# CHECKPOINT 13 — H-258: integral floats, `zone = site` and the pinned time zones

> The owner's order, item 2: re-run test 98 and every test that uses
> `testdata`, and implement H-258 if it is not yet in. Test 98 was re-run and
> passes; H-258 (a) and (c) are implemented here; (b) is a documentation
> example and (d) was already in.

## 1. What was built

| H-258 | What the docs ask | What is here |
| --- | --- | --- |
| (a) | A `RAW_FLOAT` whose exact binary64 value is integral compares as `RAW_INT` (docs/02 §A.9) | `cmp_form` returns the integer form (`3`, not `3.0`) in Rust **and** in `verifier-py`; a non-integral, NaN, infinite or out-of-`i64` value stays not comparable (T5 `TYPE_MISMATCH` as a key component) |
| (c) | `parse_timestamp` accepts `zone = site`: the IANA zone of the row's site from `sites.csv`, with the pinned tzdb; a site without a zone is `ERROR` (`OUT_OF_RANGE`) | `crucible_core::sites` reads the table; the transformer resolves the row's site **before** its item chains run and passes it to the operations; `site` with no site, an unknown site or a site without a zone is `OUT_OF_RANGE`, never a fallback to the source zone |
| (b) | The example of docs/21 §0.6 | Documentation only; nothing to implement |
| (d) | `cast` to text with `hyphens = to_hyphen_minus` | Already implemented in Phase 6 and used by the C_massive template |

**The pinned time-zone database (H-211, G-20 closed).** The three
implementations no longer depend on the tzdata of the machine:
`crates/crucible-core/src/tz.rs` and `verifier-py/crucible_verifier/tz.py`
embed the **same rules** — fixed offsets, the United States rule in force
since 2007, the European Union rule in force since 2002, and zones that
abolished daylight saving — with `TZDB_VERSION = "2025b"`. `on_gap`
(`error`/`shift_forward`) and `on_fold` (`error`/`earlier`/`later`) now work,
and a named zone of the plan resolves.

The table is a **declared excerpt** (D-160): a zone it does not hold is
refused (`PLAN_INADEQUATE` when the plan declares it, `OUT_OF_RANGE` when it
comes from the site's table), and so is a local time before the first year a
rule covers. Southern-hemisphere daylight saving is not modelled.

**Vectors.** `tests/vectors/tz.jsonl` (35 vectors) is checked by Rust
(`crates/crucible-core/tests/test_43_tz_vectors.rs`) and by `verifier-py`
(`vectors.run_tz`); `tests/vectors/keymap.jsonl` gains 4 float-key vectors, one
of which pins that `4471.0` has the key hash of `"4471"`.

## 2. Verified

| Suite | Result |
| --- | --- |
| `cargo test -p crucible-core` | 195 unit + vectors: **passed** (includes the 7 tz unit tests and the 35 pinned tz vectors) |
| `cargo test -p crucible-pipeline --lib` | **332 passed**, 1 ignored (the ODBC end-to-end, which passes with `--ignored`) |
| `cargo test -p crucible-pipeline --test test_gate3_b_poor -- --ignored gate4_reconciles_a_control_end_to_end` | **passed** in 168 s with `CRUCIBLE_VAULTSIM_PYTHON` set: 306 casebooks written, `equal = 1 055 790`, 0 mismatches, 0 missing, 0 unexpected |
| `python -m crucible_verifier vectors --dir tests/vectors` | `canonical 24`, `digest 24`, `keymap 13`, `merkle 7`, `regex 35`, **`tz 35`**, `age 7`, `ops 155` (52 skipped without a rulepack): **ok** |

## 3. What test 98 says about the full run

Test 98 passes, but its reconciliation is **not** the `EXPECTED.json` of
A_control, and the difference is not in the readback:

| Figure | Test 98 today | `A_control/EXPECTED.json` |
| --- | --- | --- |
| pairs | 8 (`AE CM DM EX LB MH QS VS`) | 10 (`+ DS→DS`, `+ SV→event`) |
| item groups | 200 956 | 201 552 |
| item values read back equal | 1 055 790 | 1 079 604 |
| values only in V | 0 | 254 (`rule:R02`, `VS.VSORRES_BMI`) |
| events written | 28 995 | 4 008 (`SV` 3 559, `EOT` from `DS` 195, `LOGS` 254, `UNS` 1 571) |

Two causes, both engine gaps and both on the critical path of the full run:

1. **A dataset may have several `structure` entries** (`DS→DS` and
   `DS→EOT event`), and an entry may target the **event level** (`SV→event`,
   `LOGS event`). `template::structure_of` returns the first entry of the
   dataset, so `DS` is bound to `EOT event` (not a form) and produces no pair,
   and an event-level entry produces nothing at all: no event date is ever
   written.
2. **`assign_unscheduled` is not implemented** (docs/21 §0.7), so every row
   whose event is missing becomes its own instance of the repeating `UNS`
   event group: 28 995 events instead of 4 008.

Queries (388 carried) and attributes (1 913 rows) are also not yet written into
the package: GATE 1 counts them, and no pair carries them.

## 4. Deviations

| Id | What |
| --- | --- |
| D-160 | The pinned time-zone table is an excerpt written as rules; an unknown zone and a local time before the rules are refused, never approximated |
| D-161 | A SAS datetime counts seconds of the **local** clock of its zone |
| D-162 | `zone = site` reads the study's site table (target sites plus the sites the migration adds) |

---

# Addendum — the events of B (the engine gaps behind the A_control figures)

> The owner asked for the runs to match `EXPECTED.json`. Test 98 passed but its
> figures did not match, and the cause was in the engine, not in the readback:
> a dataset could declare only one `structure` entry, an event-level entry
> produced nothing, and every row whose event was missing became its own
> instance of `UNS`. This addendum records what was built and what test 98
> says now.

## 1. What was built

| Piece | What it does |
| --- | --- |
| `plan.event_sources[]` | The events of a plan are declared by **event sources**: `SV→event` (every row is a visit), `DS→EOT event` (dated on the disposition record of a subject with no `EOT` visit) and `LOGS event` (one per subject with a log row). An event is not a contract object, so it does not live in `objects[]` (D-164). |
| `gate3::events` | Builds the table of event instances: `(site, subject, event_group, event_group_seq, event, event_date, did_not_occur, dno_reason)` with the legacy identity of the visit. A group that does not repeat gets sequence `1`; a repeating group is numbered by the declared order (docs/21 §0.6). |
| Placement of a form row | A row is placed in the instance its event source declares: by event name in a group that does not repeat, by the legacy identity of its visit (`EVENTOID`/`EVENTSEQ`, or the visit name through `visit_name_to_legacy_oid`) in a group that repeats. None or several → `HIERARCHY_INCOMPLETE`. |
| `data/events.csv` | Written from the table: the date, the did-not-occur flag and the reason, plus any instance a form row created because no source feeds its group. |
| Unit cells | The unit component targets `<item>:unit` of the item the entry writes (D-165), an `EMPTY` gets the declared `null_map(empty_as = null)` (D-166), a source column binds to its own extract column (D-168) and `order_by` may name the item a mapping writes (D-167). |

## 2. Verified: test 98 against `A_control/EXPECTED.json`

`cargo test -p crucible-pipeline --test test_gate3_b_poor -- --ignored
gate4_reconciles_a_control_end_to_end` with `CRUCIBLE_VAULTSIM_PYTHON` set:
**passed** in 172 s.

| Figure | Test 98 | `EXPECTED.json` |
| --- | --- | --- |
| events | 4 008 (4 048 in the extract, with the 40 of the resident vault) | `events.total` 4 008 |
| event dates | 3 754 | `lineage.b_event_dates` 3 754 |
| `UNS` / `LOGS` | 1 571 / 254 | 1 571 / 254 |
| rows per pair | AE 1 191, CM 7 510, DM 306, DS 596, EX 591, LB 59 580, MH 1 818, QS 121 749, VS 8 211 | `item_groups_by_name` |
| rows held | 0 | `final_row_status.HELD` 0 |
| values read back equal | **1 079 604** | `readback.equal` 1 079 604 |
| unit cells read back equal | 29 635 | `lineage.b_value_cells` − `item_values` = 29 635 |
| `READBACK_MISMATCH` | 0 | 0 |
| values derived only in V | **254** (`rule:R02`, `VS.VSORRES_BMI`) | `only_in_v` 254 |
| casebooks written | 306 | 306 |

## 3. What still differs from `EXPECTED.json` for A_control

| Figure | Now | `EXPECTED.json` | Why |
| --- | --- | --- | --- |
| queries carried | 0 | 388 (12 form-level not transferable) | The side streams of GATE 1 are counted, never written into the package. |
| attribute rows | 54 | 1 913 (`ESIG` 306, `FREEZE` 110, `SDV` 1 497) | Same: `attributes.csv` and the ODM signatures are not carried. |
| `system_queries` | 0 | 5 (`R05`) | Follows from the queries. |
| `snapshot_root_after` | `3f72e4ef…` | `e2ad0080…` | Follows from the queries and the attributes. |

## 4. Deviations

D-163 (the two recognised `when` shapes), D-164 (event sources as a plan
section, several structures per dataset, placement by legacy identity), D-165
(the unit cell), D-166 (the declared `null_map` for `EMPTY`), D-167 (`order_by`
naming an item), D-168 (a source column binds to its own column).

---

# Addendum 2 — the run state machine and the gate methods

## 1. The state machine (docs/22 §2–§9)

`crates/crucible-engine/src/machine.rs` is the only place that decides whether
a gate may run. It holds no data of A or V: a stage, the artifacts each stage
wrote and the history of the transitions.

| Stage | Reached by | Next |
| --- | --- | --- |
| `CREATED` | `run new` | GATE 2 |
| `PLANNED` | `gate.plan` | sign-off 1 |
| `SIGNED_OFF_1` | `gate.signoff1` | GATE 3 |
| `TRANSFORMED` | `gate.transform` (GATE 3 + 3.2) | GATE 4 |
| `CHECKED` | `gate.check` | GATE 4.5 |
| `REHEARSED` | `gate.rehearse` | sign-off 2 |
| `SIGNED_OFF_2` | `gate.signoff2` | cutover |
| `CUTOVER` | `gate.cutover` | GATE 5 |
| `LOADED` | `gate.load` | GATE 5.5 |
| `VERIFIED` | `gate.verify` | report |
| `REPORTED` | `gate.report` | close |
| `CLOSED` | `gate.close` | terminal |

`ABANDONED` and `SUPERSEDED` are terminal (docs/22 §2.2); a run that wrote to
`identity_prod` cannot be abandoned (docs/22 §7.2), and only such a run can be
superseded by a corrective child. **Verified:** 5 unit tests in the engine
(`machine`), including the refusal of a gate out of order, the refusal to
abandon a run that loaded, and the artifacts kept per stage.

## 2. The host methods

`gate.plan`, `gate.signoff1`, `gate.transform`, `gate.check`, `gate.rehearse`,
`gate.signoff2`, `gate.cutover`, `gate.load`, `gate.verify`, `gate.report`,
`gate.close` and `run.state`. Each one checks the capability of the actor
(`PLAN_PROPOSE`/`RUN`, `APPROVE_GATE2`, `APPROVE_GATE4`, `APPROVE_CUTOVER`,
`LOAD`, `AUDIT_VERIFY`, `REPORT`, `APPROVE_CLOSE`), asks the machine, runs the
gate and persists the machine under `runs\<run_id>\machine.json`.

`crates/crucible-engine/src/gates.rs` executes the gates: GATE 2 builds and
compiles the plan; GATE 3 transforms every pair with the event table, checks
the coverage of every pair and runs the two auditors; GATE 4 runs the design
checks and writes the package of `identity_test`; GATE 4.5 loads it into the
target double, extracts and reconciles value by value; GATE 5 writes the
production package; GATE 5.5 loads it, reads it back and closes the lineage
A→B→V per pair. The sink is the double `vaultsim` (`target_kind = simulated`);
a real Vault destination is refused, because nothing here verifies the real API.

## 3. What is **not** done

| Item | State |
| --- | --- |
| A full run **from the host** on A_control, B_poor and C_massive | Not executed. The methods compile and the machine is tested; the run needs a project per set (a `[study]` configuration, a key, an extract) and the harness that drives the methods. |
| The resident migration | Not executed; it needs the three runs. |
| Queries and attributes in the package | Not written (A_control expects 388 queries and 1 913 attribute rows). |
| `assign_unscheduled` (docs/21 §0.7) | Not implemented; B_poor (`POL-UNS`) and C_massive need it. |
| The policies, amendments and row decisions of B_poor and C_massive | Not applied by the engine. |
| H-259 … H-262 | Not started. |
| The 41 UI screens, the delivery package, the signed binaries | Not started. |

## 4. Deviations

D-169 (the two auditors are two executions; the independent implementation is
not wired to B), D-170 (the cutover record and the close act of the run driver
carry the decision; the project-level evidence is assembled by the host),
D-171 (the `[study]` configuration section).
