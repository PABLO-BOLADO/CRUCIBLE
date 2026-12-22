# CHECKPOINT 22b — the act says what the destination confirmed, the two documents exist, `lineage_root_ab` is signed

> Block 22b. `testdata/` and `docs/` are not modified; `FINAL_REPORT.md` is not
> touched. The branch is `wip/blocks-20b-22`: `main` takes work that is verified
> end to end, and this block's C_massive run is still pending by the owner's
> order.

## 0. What the order asks for, and what was done

| The order | Where |
| --- | --- |
| 1. Save the work at once on a `wip` branch, `main` only takes verified work | §1 |
| 2. Say what changed after the 17:11 binary the C_massive run used | §2 |
| 3. `LOADED` comes from the destination, not from a subtraction; the collisions are `ARCHIVED_ONLY`; H-250 exactly; H-181 for a child | §3 |
| 4. `lineage_root_ab` of docs/04 §4.9, signed at sign-off 2 and carried by the act (D-234) | §4 |
| 5. `crucible.loss_register.v1` and `crucible.audit_archive.v1` written whole (D-236) | §5 |
| 6. The memory of GATE 3 and GATE 5, measured and declared | §6 |
| 7. The text of D-226 corrected | §7 |

## 1. The branch

`wip/blocks-20b-22` carries the three blocks (20b, 21, 22) and this one;
`main` is back on `b9b965a` (block 20) until a run verifies the whole chain
end to end. From here on every step ends in a commit on the `wip` branch, even
when a long run is still pending.

## 2. The 17:11 binary and the files dated 18:20

The C_massive run that finished at 20:09 executed
`test_run_from_host-650aa8a597881a9b.exe`, linked at **17:11:13**; the
`machine.json` it wrote and the `Finished in 0.30s` line of its log say the
build was already up to date, so no source changed under it *while it ran*.

What moved afterwards is the **working tree's** mtime, not its content:

| File | mtime | Content |
| --- | --- | --- |
| `crates/crucible-pipeline/src/gate2/build.rs` | 18:20:57 | the same bytes the run used |
| `crates/crucible-pipeline/src/gate2/triage.rs` | 18:20:57 | the same bytes |
| `crates/crucible-engine/src/host.rs` | 20:25:07 | the same bytes |
| `crates/crucible-cli/src/main.rs` | 20:25:07 | the same bytes |
| `crates/crucible-engine/tests/test_run_from_host.rs` | 20:25:07 | the same bytes |

The 18:20 timestamps are the commit-splitting machinery writing each file back
from its per-block state (`commit_apply.ps1` writes with
`WriteAllText`, which rewrites the mtime even when the bytes are identical), and
the 20:25 ones are the checkout of the `wip` branch. The evidence that no
content changed is the backup the states were built from
(`%TEMP%\wt_backup`, `diff.sha` = `75210A8E…C7255C9`, written 17:25:47): every
one of those five files, normalised for line endings, is **byte for byte** the
backup's content and **not** the content of `b9b965a`. So the run did validate
the code that is committed, and the mtimes are a red herring this block's
bookkeeping created.

The one caution that stays: this is an argument from content, not from the
build. A file rewritten with identical bytes cannot change a linked binary, so
the run is valid; had any byte differed, the run would not be.

## 3. `final_row_status`: the destination decides

`crates/crucible-engine/src/final_status.rs` was rewritten. The old
`LOADED_CREATED = rows.sent()` — a subtraction — is gone.

| Piece | What it does now |
| --- | --- |
| `casebook_state(key, before, after, written)` | classifies the casebook of a row of B from the run's own snapshots: `Created` (the destination did not have it and the run wrote it), `Replaced` (it had it and the hash changed), `Unchanged` (same hash), `Collision` (the destination has it and the run wrote nothing into it: `DEST_COLLISION`), `Absent` (the destination does not hold it) |
| `PairRows::attribute(state)` | +1 to `created` / `updated` / `unchanged` / `collision`; an `Absent` casebook adds nothing, so the row stays a row of A that did not reach B |
| `PairRows::loaded()` | `created + updated + unchanged` — what the destination **confirmed**, never `b_rows − x` |
| `PairRows::archived_only()` | `sponsor_declined + collision` — the rows the sponsor declined **and** the rows of a casebook the legacy record already owns (BP-31) |
| `check_partition` | the counts add up to the rows of A **and** `loaded + held + rejected + collision == b_rows` **and** `NOT_SENT == proven` |
| `merge_corrective_child` | H-181 for a project with a corrective child: the rows the child loaded move out of `HELD` / `DEST_REJECTED`; a child that loads a number of rows other than what its parent left pending is **refused** |

`NOT_SENT` is no longer "the residual, and the proven rows have to fit in it":
it must be **exactly** the proven rows (`held_in_gate3 + no_information`), which
is what H-250 says. The unit tests pin both directions — one row fewer proven
than `NOT_SENT` is refused, and one row more is refused too.

Where the numbers come from: `gates::settled_rows` walks the rows of B of a pair
and asks `casebook_state` about each one, using the before/after snapshots and
the set of casebooks GATE 5.5 confirmed it wrote. It is recorded per pair in the
`VERIFIED` artifacts (`row_a:<pair>`, `row_created:<pair>`, `row_collision:<pair>`,
…), and `gates::project_final_row_status` assembles the project's act from them,
merging a corrective child by H-181 and refusing any other multi-run shape
instead of guessing.

**The harness now compares the act**, pair by pair, against the rows the
destination holds and against `EXPECTED.json`, in all three sets
(`compare_act` in `test_run_from_host.rs`): `LOADED_CREATED`, `HELD`,
`DEST_REJECTED`, `NOT_SENT`, `ARCHIVED_ONLY`, the rows the act accounts for and
the rows the destination confirmed.

### 3.1 B_poor, which is where the defect was

The act of the run **before** this block said:

```text
row_outcomes.LOADED = 10723        (and DM 50, VS 534, AE 152, CM 200, SC 50,
                                    LB 9614 + 1, LBLOC 123)
```

The destination holds **10 284** (AE 148, CM 187, DM 48, SC 48, VS 512,
LB 9 341); the extra 439 are the two casebooks `V_vault` already had
(`XP301-001-9001`, `XP301-001-9002`, `BP-31`), which `EXPECTED.json` closes as
`ARCHIVED_ONLY` and the act was counting as loaded. With this block the act of
the same run says:

```text
act · AE->AE  LOADED_CREATED=148  ARCHIVED_ONLY=4
act · CM->CM  LOADED_CREATED=187  ARCHIVED_ONLY=13
act · DM->DM  LOADED_CREATED=48   ARCHIVED_ONLY=2
act · SC->SC  LOADED_CREATED=48   ARCHIVED_ONLY=2
act · VS->VS  LOADED_CREATED=512  NOT_SENT=2   ARCHIVED_ONLY=22
act · LB->LB  LOADED_CREATED=9218 ARCHIVED_ONLY=397
act · LBLOC->LB LOADED_CREATED=123
act · rows accounted for        10726
act · rows the destination confirmed 10284
```

and `row_outcomes.LOADED = 10284`. The 439 rows show as `ARCHIVED_ONLY`, never as
loaded. Every figure matches `EXPECTED.json`.

## 4. D-234: `lineage_root_ab`, computed in GATE 4 and signed at sign-off 2

`crates/crucible-pipeline/src/gate4/lineage.rs` now shares the leaves of the
pre-load closure with the A→B→V closure (`push_cells_of_a`, `push_cells_of_b`)
and exposes `close_ab_streamed`, the B ↔ A closure of docs/04 §4.9 over the same
leaves, streamed. GATE 4 runs it pair by pair — **before** anything is loaded —
and records `lineage_root_ab:<pair>` plus the Merkle root over the pairs as
`lineage_root_ab` in its artifacts.

Sign-off 2 reads that root from the `CHECKED` artifacts and **signs it**:
`signoff2.json` now carries `lineage_root_ab`, and the artifact is on the
`SIGNED_OFF_2` stage. A sign-off 2 whose GATE 4 did not compute the closure is
refused. The close act carries the hash sign-off 2 signed and refuses a run whose
sign-off 2 has none (it is no longer `null`).

## 5. D-236: the two documents exist

`crates/crucible-engine/src/archive.rs` is new and writes both, before the act is
assembled, validating each against the schema **the repository ships** (compiled
in with `include_str!`). The close refuses while either is missing
(`CloseAct::check` now demands both, criteria 10 and 11 of docs/22 §6.2).

**`crucible.audit_archive.v1`** (`projects/<id>/archive/audit_archive.json`) — the
legacy trail as a certified `.age` archive, encrypted with age to the
installation's archive identity (`keys/archive.age`, generated on the first close
and wrapped by the DPAPI like the signing key):

| File | Kind |
| --- | --- |
| `queries.csv.age` | `queries` |
| `signatures.csv.age` | `signatures` |
| `join_index.csv.age` | `join_index` — the `(SUBJECT, RECORDID, SOURCE)` key of every audited record |
| `odm.xml.age` | `odm_1_3_2`, when the source still holds it |

with `files_root` over the archived files, the `counts` of the extract's own
`odm` section and its side streams, the `join_index` block (rows, keys, the run
that completed it, the records with no `AuditRecord`) and the certification
(`hash_and_sign` / `verifier-py`).

**`crucible.loss_register.v1`** (`archive/loss_register.json`) — one entry per
thing of the source that does not reach the target as data: the columns the
signed plan drops (category `data_item`, with their reason code and the digest of
their proof), the rows a decision kept out of B (`data_row`, `ARCHIVED_ONLY`,
`SPONSOR_DECLINED`), the rows of a casebook the legacy record owns (`data_row`,
`ARCHIVED_ONLY`, `DEST_COLLISION`), the rows proven `NO_INFORMATION`
(`data_row`, `NOT_SENT`), and the queries, attributes, audit records and
signatures that travel as an archive. Each entry carries addresses, a count, a
digest of the **declaration** and the decision that authorises it — never a cell
value — and an `archive_ref` to the join index. The totals are computed from the
entries, not typed in.

The digest the act binds is the digest of the JCS bytes written to disk, so what
is signed is what is on disk.

## 6. Memory: the real figures

Measured with the probe that reads the engine's own `machine.json` (block 20b's
methodology), private memory in MB, `--release`:

| Set | GATE 1 | GATE 2 | GATE 3 | GATE 4 | GATE 4.5 | GATE 5 | GATE 5.5 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| A_control | 510 | 102 | **1 381** | 1 235 | 837 | 1 185 | **1 167** |
| B_poor | — | — | **94** | 57 | 50 | — | **82** |

Both sets are far below the 6 GB the order asks for, in **every** gate.

**C_massive is not measured in this block**, by the owner's order ("no lances
C_massive ni el residente: se ejecutan una sola vez al final, con los datos
regenerados"). The last measurement of it is block 20b's, with the same code
minus this block: GATE 3 **14 276–14 331 MB** (plus 7 010–7 336 MB of the Python
auditor in its own process) and GATE 5.5 **8 278–8 351 MB**. Those figures are
**over** the target, and nothing in this block was written to lower them: this
block changes what the act counts, not how much of B the engine holds. **The
6 GB target for C_massive stays open**, and it is the first thing the final run
has to measure.

## 7. D-226, corrected

The row of `IMPLEMENTATION_NOTES.md` had two mangled spots — `a  estdata/
problem` and `vents.csv`, where a backtick pair and its first character had been
lost. Both are restored: the path `testdata/` is written with its backticks and
so is the file `events.csv`; the duplicated sentence about the casebook hash is
gone. D-226 still says the provenance rule belongs to the owner of `testdata/`;
it is not implemented here.

## 8. Verified

| Check | Result |
| --- | --- |
| `cargo test --workspace` | **green** (no failure) |
| `cargo fmt --all -- --check` | clean |
| `cargo check --workspace --all-targets` | no error |
| `a_control_runs_from_the_host_and_matches_its_expected` | **green**, 442.46 s: every figure of `EXPECTED.json`, every figure of the act, `lineage_root_ab` signed, both archive documents written |
| `b_poor_runs_from_the_host_and_matches_its_expected` | **1 difference**, the known **D-216** (`GATE 4 · event dates 514 != 512`); the act matches `EXPECTED.json` pair by pair |
| `archive::tests` | the compiled schemas are the repository's; a document that does not conform never reaches the disk |
| `final_status::tests` | 9 tests: a first load, a collision casebook, an updated and an unchanged casebook, an absent one, `NOT_SENT` exact in both directions, held and rejected rows, an unaccounted row, the corrective child |

## 9. Not done

- **C_massive and the resident run**: not executed, by the order. The three
  blocks and this one have never run all together on the big set.
- **The 6 GB target for C_massive** (§6): unverified, and the last measured
  figures are over it.
- **H-181 beyond the corrective child**: a project whose second delivering run
  is not a corrective child is refused, not merged (docs/22 §2.2, H-180).
- **D-216**: B_poor's `lineage.b_event_dates` (514 against 512).
- **The provenance rule of docs/23 §6.4** (§7): the owner of `testdata/` has to
  state it and regenerate the data.
- `main` does not carry 20b, 21, 22 or 22b until a run verifies them.

## 10. Commands

```powershell
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-msvc"
$env:CRUCIBLE_VAULTSIM_PYTHON = "$PWD\testdata\.venv\Scripts\python.exe"
$env:CRUCIBLE_VERIFIER_PYTHON = "$PWD\testdata\.venv\Scripts\python.exe"

cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets

cargo test --release -p crucible-engine --test test_run_from_host a_control_runs -- --ignored --nocapture
cargo test --release -p crucible-engine --test test_run_from_host b_poor_runs     -- --ignored --nocapture
# C_massive and the resident run: the final run, on the regenerated data only.
```
