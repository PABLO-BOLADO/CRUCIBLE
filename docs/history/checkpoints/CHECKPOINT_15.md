# CHECKPOINT 15 — the signed decisions of a run, and B_poor up to GATE 4.5

> The owner's order, item 1, continued: B_poor from the host. This checkpoint
> covers the **decisions layer** (the policies, the amendments, the row
> decisions, the column decisions and the sponsor's external sign-offs, plus
> `assign_unscheduled` and the declared did-not-occur events) and states
> exactly what still blocks the B_poor run. A_control is unchanged and still
> matches its `EXPECTED.json`; B_poor reaches GATE 4.5 and its vault already
> agrees with the oracle on the subjects.

## 1. What a run can now decide

Six host methods record a signed decision in `decisions.json` of the run
directory; GATE 3 reads that file and transforms A with it. The harness plays
the scripted human of `decisions.json` and calls only `Host::dispatch`.

| Method | What it records | What GATE 3 does with it |
| --- | --- | --- |
| `plan.declare` | the events that did not occur, the load dependencies, the status map of the legacy queries | the declared instances enter the event table (`did_not_occur`, reason, no date) |
| `policy.decide` | a date policy (`date-dmy` for one site and one column) or a `CHANGE_OPS` policy (`assign_unscheduled`) | the rules of every `parse_date` of that column become the policy's rule for the rows of that site; `assign_unscheduled` opens the instances |
| `amendment.apply` | an amendment of a pattern (`ACCEPT`, `normalize_unit`) | recorded; the operations the amendment names are the ones the template already declares |
| `row.decide` | one row: `CORRECT` with its signed values, `SKIP` with its proof, or `SPONSOR_DECLINED` with the external sign-off | a `CORRECT` replaces the item by the **target wire value** of the decision, or the component of the structural key it names; `SKIP` and `SPONSOR_DECLINED` keep the row out of B with its outcome |
| `column.decide` | a column that is not carried, with its triage and its outcome | recorded (the plan's `dropped` list already carries the same column) |
| `sponsor.signoff` | the external decision of the sponsor's data owner | recorded |

**Nothing of A is overwritten.** The shadow columns keep the RAW cell and its
digest; a corrected component of the structural key is derived from the
corrected cells while the archive keeps joining on the RAW identity
(D-189).

## 2. What else this block changed

- **`assign_unscheduled`** (docs/21 §0.7) is implemented in the event module:
  it scans the event sources and the pairs, keeps the rows whose event does
  not exist for their subject in a group an event source feeds, groups them by
  subject and `group_by`, numbers the instances per subject by event date and
  then by `group_by`, and opens them in the design's unscheduled event group.
  A form row that finds no instance is placed in the instance its legacy
  identity names.
- **Two cell dispositions** (`no_information`, `sponsor_declined`, codes 2 and
  3) so that a row a decision keeps out of B ends in an outcome in the
  coverage matrix and in the lineage closure (D-186).
- **The event date of an event source** comes from the `(event).event_date`
  mapping entry when the structure entry declares none (D-187): without it
  every event of B_poor was written without a date.
- **A design change the sponsor declined** applies nothing and is recorded
  (D-188): `DC-B_poor-04` stopped the first run at GATE 2.
- **The events of a held casebook are not written** (D-191): holding only the
  rows of B still created the casebooks of the two collision subjects.
- **GATE 4 rehearses against the casebooks the destination already holds**, so
  the `DEST_COLLISION` hold is the same in the rehearsal and in production.

## 3. Where the B_poor run stands

The run reaches **GATE 4.5** (`gate.transform` and `gate.check` pass) and the
rehearsal reports `394 mismatches, 363 missing`. Against the oracle's vault
(`tools/oracle_diff_b_poor.py`):

| Table | Oracle | Run | What differs |
| --- | --- | --- | --- |
| `subject` | 68 | 68 | only the provenance columns (a known deviation, D-181/D-183) |
| `event_group` | 622 | 620 | the two `UNS` instances of the `BP-08` `LBLOC` rows are missing |
| `event` | 622 | 620 | those two instances, and the dates of three visits whose `SV` row was corrected |
| `form`, `item_group`, `item` | — | — | provenance and the load number (the run loads once, the oracle three times) |

### What blocks the run

1. **D-190 — the address of a row decision.** `xpt_row` is the row of the XPT
   file; it is **not** `row_ordinal + 1` in the extract for every dataset. In
   B_poor the extract row 357 is `SV-002-8016-WK08-1-1` while XPT row 358 is
   `SV-002-8016-WK16-1-1`, so the `CORRECT` of `event_date` landed on the
   wrong visit. A decision must be resolved by the identity of the row
   (`RECORDID` for every dataset that declares one) and refused when the row
   cannot be identified; the six `BP-06` decisions name no `RECORDID`, so
   their resolution needs the row index of the source.
2. **The two `BP-08` instances.** `assign_unscheduled` does not open the
   instance of the two `LBLOC` rows whose visit has no `SV` row.
3. **The load plan.** The run writes one package and loads once; B_poor
   declares `DEP-LB-VS` (the `LB` item groups go in a second load and are held
   with `PARENT_NOT_LOADED` when the `VS` form of the same event is rejected),
   the double rejects one `VS` form through `inject/reject.json`, and a
   corrective child run loads the rejected form and its 18 `LB` item groups.
   None of that is implemented yet.
4. **The exclusion register** (35 entries) and the B_poor figures of the
   harness comparison (`queries` 107/13, `attributes` 101/99, `per_level`,
   `readback`, `lineage`, `decisions_summary`).

## 4. Verified

| Check | Result |
| --- | --- |
| `cargo test --workspace` | green (core 196, pipeline 336 + 11, load 71, engine 74 + 39, ledger 69, xtask 4, harness 5 with 3 ignored) |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets` | no error |
| A_control from the host | unchanged: every figure of `EXPECTED.json` still matches |
| B_poor from the host | reaches GATE 4.5; the vault diff above |

## 5. What is **not** done

- The four items of §3 (D-190 first: without it a row decision can be applied
  to the wrong row, which is worse than not applying it).
- C_massive from the host, and the resident migration (H-253).
- D-169 (Auditor 2 independent), D-170 (the complete cutover record and close
  act), H-259…H-262, the 41 UI screens, the Phase 12 delivery package.
