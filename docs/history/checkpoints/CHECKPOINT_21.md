# CHECKPOINT 21 — D-169: Auditor 2 of GATE 3.2 is `verifier-py`

> The owner's order, block 21:
>
> «Añade a verifier-py el modo `crucible_verifier transform`: lee el extracto
> de A y el plan; aplica las operaciones con su propio ops.py, sin llamar a
> nada de Rust; calcula los digests de B por bloque; entra en el protocolo de
> compromiso de GATE 3.2 como Auditor 2. Cuando A_control, B_poor y C_massive
> pasen GATE 3.2 con el Auditor 2 en Python, los artefactos dicen
> auditor2_independent = true. Añade un test: si se introduce una diferencia en
> un valor, GATE 3.2 debe rechazar el run. Terminado = los 3 runs en verde con
> el Auditor 2 independiente, CHECKPOINT_21.md y commit en main.»

## 0. What the auditor reads and what it writes

`python -m crucible_verifier transform --config <study.toml> --run <run dir>
--extract <extract dir> [--design <cde.json>] [--design-changes <dir>]
[--applied <applied.json>] --out <document.json>`

It reads **only** what Auditor 1 reads — the extract of A, the plan, the
rulepack, the template, the design in force and the signed decisions of the
run — and it never reads B, never reads the engine's outcomes and never calls
Rust. It writes one document:

```json
{
  "schema": "crucible.auditor2.v1",
  "auditor": "auditor2",
  "implementation": "verifier-py",
  "extract_hash": "b3:…", "plan_hash": "b3:…",
  "pairs": [{
    "pair": "AE→AE",
    "rows_digest": "b3:…", "held_digest": "b3:…",
    "totals": { "a_rows": …, "a_cells": …, "b_rows": …, "b_cells": …,
                "held_rows": …, "skipped_rows": …, "manual_review_count": … },
    "by_profile": { "T1": 152 },
    "tranches": [{ "tranche_id": "AE/AE/0/T1", "block": 0, "profile": "T1",
                   "rows_digest": "b3:…", "b_rows": 152, "b_cells": 1670 }]
  }],
  "verdict": "PASS"
}
```

No value of A is in it: pairs, digests, counts and tranche identifiers only.

## 1. The independent implementation

| Module | What it re-implements |
| --- | --- |
| `parquet.py` | the Parquet subset of `crucible.parquet_layout.v1` (Thrift compact metadata, `PLAIN`, uncompressed, v1 data pages, `REQUIRED` columns); anything outside the subset is **refused**, never guessed |
| `extract.py` | `manifest.json`, the snapshot of every block, the canonical RAW decoding of every cell (`canonical.raw_decode`) |
| `design.py` | the CDE-like design of docs/25 §2.8 and the neutral contract view of docs/23 §3.2, with the items whose source column is dropped marked derived |
| `plan.py` | `crucible.plan.v1`: the pairs in load order, the mappings with their chains, the structure and the event sources |
| `decisions.py` | the signed decisions: row decisions by delivery index, date policies per site, `assign_unscheduled`, `did_not_occur` |
| `chain.py` | the queue runner of docs/21 §0.2, the wire format of docs/23 §4.1, the structural key, the sort values of docs/21 §0.6 rule 3, the digests of a row |
| `events.py` | the event table: the event sources, the derived entries, the declarations, `assign_unscheduled` and the placement of a form row |
| `transform.py` | the drafts, `assign_sequence` over the partitions of the union, the rows of B, the held rows and the tranches |
| `auditor.py` | the inputs as the engine resolves them and the document |

The operations are `ops.py`, already pinned by the 214 vectors of
`tests/vectors/ops.jsonl`; the digests are `blake3.py` and the canonical form
`jcs.py`. **No code is shared with the crates.**

## 2. The protocol in the engine

`crates/crucible-engine/src/auditor2.rs` starts the process **before** the
engine's own transformation and reads its document only after Auditor 1's
verdicts exist, so both auditors run in parallel and Auditor 2 never learns
Auditor 1's verdict from the fact of running (docs/04 §3.2.1). The engine no
longer runs the transformation a second time: a second execution of the same
code proves determinism, not correctness.

`transform_and_audit` then compares, pair by pair:

* the pair's `rows_digest` (every row of B, in order);
* the digest of the RAW digests of its **held** rows, so a held row is audited
  too;
* its control totals and its rows per profile;
* every tranche: the `rows_digest`, `b_rows` and `b_cells` of each
  `<form>/<source>/<block>/<profile>`;
* the extract and the plan the auditor declares it read.

The first difference refuses the run (`gate3.2: the independent auditor
disagrees on <pair>: <what> <mine> != <theirs>`, docs/04 §3.2.4 level 1: no
discussion). The commitment protocol now ends with the **reveal**: Auditor 1's
verdict is revealed after Auditor 2 has spoken and checked against the
commitment published before it. The artifacts record
`auditor2_implementation = verifier-py` and `auditor2_independent = true`; a
run whose Auditor 2 does not speak is refused — there is no fallback.

## 3. The test: one value that differs

`a_difference_in_one_value_makes_gate_3_2_refuse_the_run`
(`crates/crucible-engine/tests/test_run_from_host.rs`) drives B_poor from the
host up to sign-off 1, calls GATE 3.2 with the auditor and asserts the artifacts
say `auditor2_independent = true`; then it copies the extract, changes **one
text cell of A** in the snapshot of its first object (re-encoded canonically and
written back as a Parquet file of the layout) and calls GATE 3.2 again with the
tampered extract in the auditor's inputs. The engine reads the clean extract,
the auditor reads the tampered one, and the gate refuses the run.

## 4. The three runs

| Run (`--release`) | Result | Wall clock |
| --- | --- | --- |
| `a_control_runs_from_the_host_and_matches_its_expected` | **green** — every figure of `EXPECTED.json`, `auditor2_independent = true`, `auditor2_implementation = verifier-py`, and the project closed with a valid act | 411.29 s |
| `b_poor_runs_from_the_host_and_matches_its_expected` | 1 difference, the known **D-216** (`GATE 4 · event dates 514 != 512`); GATE 3.2 agreed with the Python auditor and the project closed with a valid act | 40.59 s |
| `c_massive_runs_from_the_host_and_matches_its_expected` | **green** — 27 `ok`, 0 `diff`, `auditor2_independent = true` on `run_1` and on its corrective child `run_2`, and `project.close -> "CLOSED" runs=2` with a valid act | 10 058.72 s |

### 4.1 C_massive: the first attempt, where the auditor was the side that was wrong

```text
gate3.2: the independent auditor disagrees on AE→AE:
rows_digest b3:LqCKpZiJcAvqSxdnm2DSGoUvLqdifYIA8yaZ6NVCp50 != b3:_-rYM9rKUDwPNRJwR6OKFiaz75TN-iD70bsL3AB_YDk
```

The auditor's own document (`runs/run_1/auditor2/document.json`) said what it did:

| Pair | rows of A | rows of B it wrote | rows it **held** |
| --- | --- | --- | --- |
| `DM→DM` | 6 000 | 0 | **6 000** |
| `VS→VS` | 61 212 | 0 | **61 212** |
| `AE→AE` | 14 950 | 10 | **14 940** |
| `CM→CM` | 21 330 | 39 | **21 291** |
| `LB→LB` | 1 101 816 | 1 101 816 | 0 |
| `LBLOC→LB` | 12 480 | 12 480 | 0 |

The engine does **not** hold those rows: the C_massive run of the same engine code
before the auditor was wired in (block 20b, 13:42) passed **every** figure of
`EXPECTED.json`, and the driver asserts `held_rows == 0`. So the defect was in
`verifier-py`, not in the engine and not in the data.

**Two gaps, both in the auditor's operations, both making it stricter than the
engine:**

| Decision | What the engine does | What the auditor did | Effect |
| --- | --- | --- | --- |
| **D-239** (D-208) | a rule names its month table by locale (`en-upper-3`) **or** by the format token (`MON`, `mon`, `MONTH`, `Month`) | only the two locale names | C_massive's rule writes `month = "MON"`: no month resolved, `parse_date` raised `TYPE_MISMATCH` and every row of `DM`, `AE` and `CM` was held |
| **D-240** (D-207) | `normalize_unit` converts only the unit `when_unit` names, writes every other row unchanged, and takes the `factor` from the operation when it carries one | ignored `when_unit` and `factor`, looked every row up in the rulepack | every row of `VS` (`when_unit = "LB"`, `factor = 0.45359237`) was refused as `AMBIGUOUS_FORMAT` |

A_control and B_poor use `en-upper-3` and a `normalize_unit` whose conversion
is in the rulepack, which is why they passed with the same auditor.

Both are fixed in `verifier-py/crucible_verifier/ops.py`, mirroring the engine's
order of checks (`when_unit` before the analyte and before the type of the
value; the operation's `factor` before the rulepack) and its six month-table
names. The pinned vectors (`crucible_verifier vectors`) still pass: 214 checked,
0 failed. No check was relaxed and no expected figure was touched.

### 4.2 C_massive again, with the fixed auditor

`c_massive_runs_from_the_host_and_matches_its_expected`, `--release`, started
17:21 and finished 20:09 (`%TEMP%\c23run.log`):

```text
run_1: gate.transform -> "TRANSFORMED"    (GATE 3.2 with Auditor 2: PASS)
… → gate.close -> "CLOSED" → run_2 (child of run_1)
run_2: gate.transform -> "TRANSFORMED"    (GATE 3.2 with Auditor 2: PASS)
… → gate.close -> "CLOSED"
c_massive: project.close -> "CLOSED" runs=2
test result: ok. 1 passed; 0 failed; … finished in 10058.72s
```

27 checks `ok`, 0 `diff`, 0 `FAIL`. The auditor's own document of each run says
the same thing (`runs/<run>/auditor2/document.json`): `verdict = "PASS"`,
`implementation = "verifier-py"`, and `held_rows = 0` in all six pairs of both
runs — the 6 000 / 61 212 / 14 950 / 21 330 rows the broken `_month_of` and
`normalize_unit` held are delivered and their digests agree with the engine's.

| Pair | rows of A | rows of B | held |
| --- | --- | --- | --- |
| `AE→AE` | 14 950 | 14 950 | 0 |
| `CM→CM` | 21 330 | 21 330 | 0 |
| `DM→DM` | 6 000 | 6 000 | 0 |
| `LB→LB` | 1 101 816 | 1 101 816 | 0 |
| `LBLOC→LB` | 12 480 | 12 480 | 0 |
| `VS→VS` | 61 212 | 61 212 | 0 |

The artifacts record `auditor2_implementation = verifier-py` and
`auditor2_independent = "true"` on both runs, and the close act of the project
names both runs `CLOSED`. The block's target — the three runs through GATE 3.2
with the Python auditor — is met.

## 5. What is not done

* The auditor applies no design change: a change that is not in `applied.json`
  and carries an approved addition makes it **refuse** the run (the engine has
  to hand it the design in force). The three sets apply their changes before
  GATE 3.
* The Unicode tables of the interpreter are not the declared 18.0.0; the
  document records both versions and the digests are the arbiter (the vectors
  are checked against their pinned bytes).

## 6. Commands

```powershell
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-msvc"
$env:CRUCIBLE_VAULTSIM_PYTHON = "$PWD\testdata\.venv\Scripts\python.exe"
$env:CRUCIBLE_VERIFIER_PYTHON = "$PWD\testdata\.venv\Scripts\python.exe"

cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets

cargo test --release -p crucible-engine --test test_run_from_host a_difference_in_one_value -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host a_control_runs_from_the_host -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host b_poor_runs_from_the_host -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host c_massive_runs_from_the_host -- --ignored --nocapture
```
