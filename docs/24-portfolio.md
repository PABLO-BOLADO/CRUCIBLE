# 24 — Portfolio: the migration factory (NORMATIVE SPECIFICATION)

> **Origin (H-232).** Until round 4 the plan handled one project at a time. The real workload is a backlog
> of about **170 live clinical studies** that move from legacy EDC systems (Medidata Rave, Oracle InForm,
> other ODM or CSV exports) into Vault EDC. Building and running bespoke tooling per study does not scale.
> This document defines the **portfolio layer**: the study state machine, the portfolio queue, the capacity
> scheduler inside the engine host, the template library, exception-based operation, green-lane batch
> sign-off, segregation of duties, waves, metrics and failure isolation (H-227, H-231 to H-235).
>
> Vocabulary: `docs/19` §12.4. States of a run and of a project: `docs/03` §11.6. Roles and capabilities:
> `docs/03` §12 (single source). Events: `docs/20` §1.1. CLI signatures: the single CLI table in `docs/14`
> §1 (H-179); §10 below lists the portfolio commands and methods but `docs/14` §1 owns their signatures.
> Project and run lifecycle: `docs/22`. Target and sinks: `docs/23`. Reference case: study **XP-301**,
> `docs/10` §0.3 (numbers are not restated here).

---

## 1. Purpose and scope

### 1.1 What the portfolio is

**A portfolio is the set of studies one CRUCIBLE installation migrates.** Each study is **one project**
(`docs/22` §1). The portfolio adds what a single project lacks:

| Need | What provides it | Section |
| --- | --- | --- |
| Know where each of 170 studies is | Study state machine | §2 |
| Decide what runs next | Portfolio queue (priority, readiness, dependencies, waves) | §3.1 |
| Run several studies at once on one machine without one starving the others | Capacity scheduler in the engine host | §3.2–§3.5 |
| Stop rebuilding the mapping per study | Template library (source profiles, mapping templates) | §4 |
| Let one operator cope | Exception-based dashboard: only what needs a human | §5 |
| Sign many clean studies without signing them blind | Green-lane batch sign-off, one signature per study | §6 |
| Stay compliant while one person runs everything | Segregation of duties per study | §7 |
| Coordinate go-lives with sponsors and sites | Waves and per-study cutover | §8 |
| Prove the factory works | Measured metrics and the portfolio report | §9 |

### 1.2 The operating model in one paragraph

**One operator runs the backlog.** The operator enqueues studies, assigns their source profile and mapping
template, and sets priorities and waves. The engine host runs every automatic step of every admitted study
in parallel, within the host's capacity: extract, profile, template-first mapping proposal, transformation,
the two auditors, reconciliation, rehearsal in `identity_test`. Nothing that needs a human decision or a
signature is automated. The operator's dashboard shows **only exceptions**: blocked gates, open patterns,
sign-offs due, failed reconciliations and schedule risk. Studies with zero exceptions go through the
**green lane**: their signers approve them in batch sessions, still one signature per study over that
study's own evidence. Signers are **other named identities** (§7).

### 1.3 What does not change

- **One active run per project** (`docs/04` GATE 0, `docs/22` §2.1, H-178). Parallelism is **between
  studies**, never two runs of the same study.
- **The engine host is the only writer** of project-level state (H-174). The portfolio state is
  installation-level state and has the same single writer (§3.6).
- Every gate, invariant, sign-off and evidence rule of `docs/04` applies to each study unchanged. The
  portfolio adds scheduling, grouping and views. **It never weakens a gate to go faster.**
- Every signature is per study. A batch session is a convenience for the signer, not a portfolio-level
  signature (§6).

### 1.4 Out of scope

- Scheduling people. The portfolio shows when a sign-off is due and how long it has waited; it does not
  manage calendars.
- Operating the vendor's loader. With `sink_edc_migrator_package` (`docs/23` §5.1) CRUCIBLE writes the
  load package; the load itself runs outside CRUCIBLE and the readback comes back in (§3.4).
- Several engine hosts sharing one portfolio. One installation, one host, one portfolio. A second machine
  is a second portfolio (§11.4).

---

## 2. Study state machine

### 2.1 States

The study state (`study_state`) is a **portfolio view** of the project. It does not replace
`project_state` or `run_state` (`docs/03` §11.6); it is **derived by the host** from the project's events
and recorded each time it changes (event **`STUDY_STATE_CHANGED`**, with `from`, `to`, `trigger_event` and,
for `BLOCKED`, the reason).

| `study_state` | Meaning | Entered when (trigger) | `project_state` | Active run |
| --- | --- | --- | --- | --- |
| `INTAKE` | Enqueued; source profile and mapping template declared; nothing read yet | `portfolio add` (**`STUDY_ENQUEUED`**) | `OPEN` | None |
| `PROFILED` | GATE 1 done: the source package is extracted and profiled with the profile's adapter; the study design (CDE, `docs/23` §3) is snapshotted for both identities | `EXTRACT_WRITTEN` **and** the contract snapshot of the run exists | `OPEN` | Created |
| `MAPPED` | GATE 2 done: the plan was proposed **from the template first** (§4.4), the dry run is complete and sign-off 1 is the next step | `plan.propose` result with no compile error, dry run closed (`docs/04` §2.10) | `OPEN` | `ACTIVE` |
| `SIGNED_OFF_1` | Sign-off 1 signed; GATE 3 to 4.5 run automatically | `APPROVAL_SIGNED` (gate 2) | `OPEN` | `ACTIVE` |
| `REHEARSED` | GATE 4 closed and the rehearsal on `identity_test` read back 100 % (H-208); "ready for sign-off 2" | `run.status` reports ready for sign-off 2 (H-185) | `OPEN` | `ACTIVE` |
| `SIGNED_OFF_2` | Sign-off 2 signed, including the loss and exclusion register (`docs/23` §7) | `APPROVAL_SIGNED` (gate 4) **and** `LOSS_REGISTER_SIGNED` | `OPEN` | `ACTIVE` |
| `CUTOVER` | Inside the study's cutover: site data-entry freeze, final extract, delta, go/no-go and production load (§8, `docs/22` §9) | First of: freeze declared in the cutover record, or `GO_NO_GO_RECORDED` with `GO` | `OPEN` | `ACTIVE` (bulk or delta run) |
| `RECONCILED` | GATE 5.5 closed on `identity_prod`: value-level readback compared, every difference classified as migration difference or rule effect (`docs/23` §8, §9), no open migration difference; final report signed | `RUN_CLOSED` of the delivering run | `OPEN` | None `ACTIVE` |
| `CLOSED` | Close act signed by both roles; hypercare and purge hold run per `docs/22` §6 | `PROJECT_CLOSED` | `CLOSED` | None |
| `BLOCKED` | The study cannot reach its next state without something other than its normal next step (§2.3) | A blocking condition of §2.3 appears | `OPEN` | Any |

### 2.2 Transitions

```text
              STUDY_ENQUEUED
                   │
                INTAKE ──EXTRACT_WRITTEN + contract snapshot──► PROFILED
                                                                   │ plan.propose (template first) + dry run
                                                                   ▼
   CLOSED ◄─PROJECT_CLOSED── RECONCILED ◄─RUN_CLOSED── CUTOVER    MAPPED
     │                                                   ▲          │ APPROVAL_SIGNED (gate 2)
     │ PROJECT_REOPENED                                  │ freeze   ▼
     └──────────────► (derived again, §2.4)              │ or GO  SIGNED_OFF_1
                                                         │          │ ready for sign-off 2
                                             SIGNED_OFF_2 ◄─────  REHEARSED
                                          APPROVAL_SIGNED (gate 4) + LOSS_REGISTER_SIGNED

   Any state except CLOSED ──blocking condition──► BLOCKED ──condition cleared──► the derived state
```

Rules:

- **Forward moves** happen only on the trigger in §2.1. The scheduler never moves a study forward by
  itself; it only starts the automatic work that produces the trigger (§3.3).
- **Backward moves are derived, not commanded (§2.4).** For example, a withdrawn sign-off 1
  (`APPROVAL_WITHDRAWN`) or a plan made `STALE` by a template change (§4.6) moves the study back to
  `MAPPED`; an intervention after sign-off 2 invalidates it (`APPROVAL_INVALIDATED`, `docs/22` §5.2) and
  moves the study back to `REHEARSED` after the re-rehearsal.
- **`BLOCKED` keeps the state it came from** (`blocked_from`). When the condition clears, the host derives
  the state again; it is normally the one the study came from.
- `CLOSED` is never `BLOCKED`. A problem after the close reopens the project (`docs/22` §6.4).

### 2.3 Blocking conditions

A study is `BLOCKED` when **at least one** of these holds. Each `STUDY_STATE_CHANGED` to `BLOCKED` carries
`blocked_on` (the class below) and the underlying code, which always comes from an existing list (exit
codes `docs/03` §13, `reason_code` `docs/03`, events `docs/20` §1.1).

| `blocked_on` | Condition | Underlying code (examples) | Who clears it |
| --- | --- | --- | --- |
| `DECISION` | A gate stopped with a finding that needs a human decision (exit code 2), and the decision is not a routine sign-off | `OPEN` patterns beyond the green-lane rule; `pending_decision` rows (for example T5 `HIERARCHY_INCOMPLETE`); `UNKNOWN`/`PLAN_BUG` arbitration; `CODELIST_CODE_UNKNOWN`; `NO_TARGET_ITEM` whose triage is `CLINICAL` and whose design change is not yet proposed; `DESIGN_GAP_TOO_LARGE` (more than `max_new_items_per_study` proposed items, H-249) | Supervisor (`DECIDE`, `ARBITRATE`, `INTERVENE`, `APPROVE_DESIGN_CHANGE`); for `DESIGN_GAP_TOO_LARGE`, a review of the design version, template and dataset-to-form mapping |
| `FAILURE` | An invariant broke or the engine failed for this study | Exit codes 3, 5, 6, 9, 10; `READBACK_MISMATCH`; `WORKER_OOM` after `oom_max_halvings`; a migration difference in GATE 5.5 | Operator investigates; usually a re-plan or a child run |
| `EXTERNAL` | Something outside CRUCIBLE is missing | Study design not published or CDE not available; `CONTRACT_DRIFT`; a design change approved but not yet applied by the study designer, or its sponsor sign-off awaited, or its verification `MISMATCH` (H-249); sandbox refresh pending (`LEDGER_RESET`); credentials expired; site freeze not declared; external sign-off (sponsor QA, data manager) awaited past its SLA | Operator chases the owner; the dashboard shows since when |
| `LOADER_LIMIT` | The study's budget against the vendor loader's documented per-study limits would be exceeded (§3.4) | Migrator load count or volume budget used up; package file ≥ 4 GB not splittable | Operator with the vendor's migration team (outside CRUCIBLE) |
| `DEPENDENCY` | A study it depends on (§3.1) is not yet in the required state | The upstream study's state | Clears automatically |
| `HOLD` | The operator put the study on hold | `portfolio set --hold` with a reason | Operator (`portfolio set --release`) |

Not a block:

- **Waiting for a sign-off** in `MAPPED` or `REHEARSED` is the normal next step; the dashboard shows it as
  "sign-off due" (§5), not as `BLOCKED`.
- **Waiting for capacity** is `queued`, a scheduling status (§3.3), not a study state.

### 2.4 Derivation

The host computes the state from the project's chain each time one of the trigger events of §2.1, or a
blocking or unblocking event, is appended. The derivation is a pure function of the events: re-running it
over the chain gives the same sequence of states. `audit verify` re-derives it and checks it against the
recorded `STUDY_STATE_CHANGED` events. Consequences:

- The state cannot be set by hand. There is no `portfolio set --state`.
- After `PROJECT_REOPENED` the state is derived again from the new active run: typically `MAPPED` or
  `SIGNED_OFF_1` for the corrective child run (`docs/22` §2.3).
- After a re-extraction (new extract, new run, `docs/22` §4) the state is `PROFILED` again for that run;
  sign-offs are never carried (`docs/22` §4.3).

---

## 3. Portfolio queue and capacity scheduler

### 3.1 The queue

The queue is the ordered list of studies not yet `CLOSED`. It lives in the portfolio file
`portfolio\portfolio.json` under the data root (artifact **`crucible.portfolio.v1`**, §3.6). Per study:

| Field | Meaning | Set by |
| --- | --- | --- |
| `project_id` | The study's project | `portfolio add` |
| `priority` | Integer 1 (highest) to 9. Default 5 | `portfolio set --priority` (`PORTFOLIO_ADMIN`) |
| `wave` | Wave it belongs to (§8), or none | `portfolio set --wave` |
| `target_cutover` | Planned date of the study's cutover window (declared, not computed) | `portfolio set` |
| `depends_on[]` | Studies that must reach a given state first, with that state. Typical use: a pilot study of a new template must be `RECONCILED` before the rest of the wave starts GATE 2 | `portfolio set --depends-on` |
| `readiness` | Derived: what the study needs before it can be admitted (below) | Host |
| `hold` | On hold, with reason | `portfolio set --hold` |

**Readiness** (derived; a study is admitted only when it is `READY`):

| Readiness | Condition |
| --- | --- |
| `NOT_READY_SOURCE` | No source package declared, or project-level GATE 0 not passed (`docs/22` §4.1) |
| `NOT_READY_DESIGN` | The study design is not available as a CDE for `identity_test` (`docs/23` §3) |
| `NOT_READY_DEPENDENCY` | A `depends_on` entry is not met |
| `READY` | None of the above, and not on hold |

**Order.** Among `READY` studies with automatic work pending, the scheduler takes them by: (1) a study
inside its wave's cutover window first (§8), (2) `priority`, (3) **age** (§3.3, fairness), (4) enqueue
order. Priorities are a preference, not a pre-emption right: a running step is never stopped to make room
(§3.3).

### 3.2 Resources

The scheduler admits **work units**, not studies. A work unit is the next automatic step of a study:
GATE 1 extraction, GATE 2 proposal and dry run, GATE 3 to 4.5 of a tranche set, a package write, a
readback. Each unit declares an **estimate** before it starts; the scheduler reserves it and releases it
at the end.

| Resource | Pool | How a unit's estimate is computed | Source of the limit |
| --- | --- | --- | --- |
| **CPU threads** | The host's worker threads, `n_workers` (`docs/14` §2) | Tranches ready to run × 1 thread each, capped by `max_share` (§3.3) | `[runtime]` of the installation config |
| **Memory** | (a) the worker byte semaphore (`n_workers × worker_mem_bytes`); (b) **active-run slots**: each run whose coordinator job is loaded costs `coordinator_mem_bytes` | (a) per batch, by admission control on metadata (`docs/01` §7.2); (b) 1 slot per loaded coordinator job | `docs/01` §7.2 item 5: `n_workers × worker_mem_bytes + active_runs × coordinator_mem_bytes + reserve ≤ RAM` |
| **Disk** | Free bytes of the data-root volume minus `min_free_disk_bytes` | From the extract manifest (bytes per block) and the plan's expansion factor; for a first extract, from the declared source package size × 2 | `min_free_disk_bytes` (`docs/14` §2) |
| **API budget per identity** | One budget per destination vault and identity (`test`, `prod`), held by the egress-broker | Calls and logins the unit will make: readback pages, `sink_edc_api` set-data calls, CDE snapshot | Public API limits: burst limit per 5-minute window, logins per minute, items per call (`docs/23` §10). Whether the burst limit is per vault or per user is ⚠️ unverified: the budget is per vault, the conservative reading |
| **Loader limits per study** | Per study and per environment | Each `PACKAGE_WRITTEN` meant for a load counts one load and its bytes | The vendor loader's documented per-study load count and volume limits and the per-file size limit (`docs/23` §5.1, §10) |

Defaults for a factory host (declared, to be **measured** in the full rehearsal, H-235): 16 cores, 64 GiB
RAM, 2 TB NVMe. With the defaults of `docs/14` §2 this gives `n_workers = min(16 − 2, (64 − 4) / 2) = 14`
and, keeping 8 GiB for the workers' peak margin, up to **6 active-run slots**. These are starting values;
the portfolio report shows the measured utilisation of each pool (§9).

### 3.3 Admission, fairness and parking

**Admission rule.** A work unit starts only if **all** its reservations fit at once: threads, worker
memory, an active-run slot for its study, disk, API budget and loader budget. Otherwise it stays `queued`
and the scheduler tries the next unit in queue order (§3.1). A unit that is too large to ever fit (its
estimate exceeds the whole pool) does not wait forever: its study goes to `BLOCKED` with `FAILURE` and the
estimate in the reason, so the operator splits the work or changes the host.

**Granularity.** The scheduler decides at **step boundaries**: between tranches, between gates, between
load batches. It never interrupts a tranche or a batch in flight; that is what keeps sealed artifacts
whole (`docs/04` §3.2).

**Fairness.**

- **`max_share`**: no study takes more than half of the worker threads while another `READY` study has
  work queued (default 50 %). A large study such as XP-301 still uses every thread when it is alone.
- **Ageing**: each minute a unit waits raises its effective priority, so a priority-9 study does progress
  when higher priorities keep arriving. Ageing never overtakes a study inside its cutover window.
- **Cutover first**: units of a study in `CUTOVER` (final extract, delta run, readback) are admitted ahead
  of everything else, because the sites are frozen while they run (§8).

**Parking.** A study that is `BLOCKED`, waiting for a sign-off or `queued` for longer than
`park_after_minutes` (default 10) has its coordinator job **parked**: its state is already persisted
(`state.db`, run manifest, chains; `docs/01` §6.2), so the job is unloaded and **releases its active-run
slot, its threads and its memory**. When the condition clears, the job is resumed from disk exactly as
after a host restart. **A blocked study therefore never holds capacity that another study needs.**

**Automatic versus human steps.** `portfolio run` (§10) lets the scheduler start these steps on its own,
on behalf of the operator who ran it (the actor recorded on each event is that operator's SID): extract,
contract snapshot, plan proposal from the template, dry run, `run start` (GATE 3 to 4.5, including the
rehearsal in `identity_test` and its scoped `reset-test`), package write for the test environment,
readback. The scheduler **never** starts: any sign-off, `decide`, `review-rows`, `intervene`, `arbitrate`,
template promotion, cutover go/no-go, any write to `identity_prod`, any purge.

### 3.4 Loader budget

With `sink_edc_migrator_package` the load is executed by the vendor's loader, outside CRUCIBLE
(`docs/23` §5.1). Its public documentation limits the number of loads and the volume per study, and the
size of each file. The scheduler keeps, per study and environment:

| Counter | Increments on | Effect |
| --- | --- | --- |
| `loads_used` | `PACKAGE_WRITTEN` of a package handed over for a load | At the limit, a new package for that environment is refused and the study goes to `BLOCKED` (`LOADER_LIMIT`) |
| `bytes_used` | Size of the handed-over package | Same |
| Largest file | Each file of the package | A form file at or above the limit is split by the sink if the format allows it (`docs/23` §5.1); otherwise `BLOCKED` (`LOADER_LIMIT`) |

Planning rule: **a standard study uses at most two loads in test (bulk rehearsal and final rehearsal) and
two in production (bulk and cutover delta)**, so the budget keeps a margin for one corrective reload per
environment. Whether rehearsal loads in a test environment count against the same limit is ⚠️ unverified;
the scheduler counts them, the conservative reading.

**One load per study at a time (I21 default, H-243).** The scheduler hands over the next package of a study
only after the previous load of that study has been read back (GATE 5.5 of that load), so a rejected parent
is known before its dependents are written. The planning rule above is the default for a standard study; a
plan may declare more loads within the documented limit. XP-301 splits production into three loads plus a
corrective one, 4 of the 7 (`docs/10` §0.3.5).

With `sink_edc_api` (`docs/23` §5.2) the API budget (§3.2) applies instead and `loads_used` is not used.

### 3.5 What happens when a study blocks

1. The host records `STUDY_STATE_CHANGED` to `BLOCKED` with `blocked_on` and the code.
2. The units of that study already running finish their current step (a tranche, a batch); no new unit of
   that study is admitted.
3. After `park_after_minutes` its coordinator job is parked (§3.3) and its reservations return to the
   pools.
4. The scheduler admits the next units of **other** studies in queue order.
5. The study appears in the exception list of the dashboard (§5) with its reason, age and owner.
6. When the condition clears (decision recorded, design published, dependency met…), the host derives the
   state again, the study re-enters the queue with its **original age** (it does not lose its place), and
   its job resumes from disk.

No study waits for another study's block, with one declared exception: a `depends_on` relation (§3.1),
which the operator set on purpose.

### 3.6 Portfolio state and its writer

- `crucible.portfolio.v1` (`docs/20`) holds the queue fields of §3.1, the capacity settings (pool sizes,
  `max_share`, `park_after_minutes`), the waves (§8) and, per study, the last derived `study_state`. It
  holds **no PHI**: identifiers, states, dates, counts.
- **The engine host is its only writer** (H-174), with temporary file + flush + atomic rename like every
  host-owned file (`docs/01` §6.2). Every change is an event in the host's installation chain:
  `STUDY_ENQUEUED`, `STUDY_STATE_CHANGED`, and `CONFIG_CHANGED` for priority, wave, dependency, hold and
  capacity changes (with the field and the old and new value).
- The study state is **also** recorded in the project's own chain, so a project moved to another
  installation keeps its history (§11.4).

---

## 4. Template library

### 4.1 Two kinds of reusable asset

| Asset | What it bundles | Versioned | Promoted by |
| --- | --- | --- | --- |
| **Source profile** | A source adapter, its configuration for one legacy system's export layout, a **PHI-free rulepack seed** and the default mapping template | Yes | Supervisor (`PROMOTE_TEMPLATE`) |
| **Mapping template** (`crucible.mapping_template.v1`) | Source dataset/column → Vault item definition mappings for a standard form set, with their transformations | Yes | Supervisor (`PROMOTE_TEMPLATE`) |

Both live under the data root in `templates\` (`docs/20` §8), are written only by the host, carry no PHI
and are kept for the regulatory retention period (`docs/14` §4.1). They are installation assets: one
library serves every study of the portfolio.

### 4.2 Source profiles

| Profile | Source | Adapter (H-224) | Notes |
| --- | --- | --- | --- |
| `rave` | Medidata Rave exports | CDISC ODM 1.3.2 ClinicalData (with `AuditRecord`, `Signature`, `Annotation` and query extensions) and/or SAS datasets | Export layout ⚠️ unverified (no access): declared as configuration of the profile, never hard-coded |
| `inform` | Oracle InForm exports | ODM 1.3.2 and/or SAS or CSV | Same: ⚠️ unverified, declared as configuration |
| `generic_odm` | Any ODM 1.3.2 ClinicalData export plus optional SAS XPT/sas7bdat | ODM + SAS | Used by XP-301 and by the test sets A_control, B_poor, C_massive (`docs/25`) |
| `generic_csv` | CSV exports with a declared data dictionary | CSV | Encoding, dialect and time zone declared per extract (`docs/04` §1.0.1) |

A profile declares: which adapter reads which file; how datasets map to the canonical source structure
(site, subject, visit or event, form, repeat keys); which legacy fields carry audit trail, queries,
signatures and statuses (`docs/23` §6); and the profile's **rulepack seed**: rules and patterns only, no
value sets drawn from real data. Each project drafts its own rulepack from its own profile output
(`docs/13`); the seed only gives the draft a head start.

### 4.3 Mapping templates

A mapping template (`crucible.mapping_template.v1`) is identified by `<profile>/<name>@<version>`, for
example `generic_odm/cdash-core@3`. It contains:

| Part | Content |
| --- | --- |
| Header | Name, version, profile, form set (CDASH-aligned forms it covers), predecessor version, `template_hash`, promotion event |
| Item mappings | Per (source dataset, source column) → target item definition (form, item group, item) and the transformation chain from the closed vocabulary (`docs/21`). Structural keys and sequence derivation follow H-225 (`docs/04` §2.2) |
| Unions and splits | Declared unions (for example local and central lab into one `LB` form with `union_tag`) |
| Codelist value maps | Legacy controlled value → **codelist code** of the design (`docs/23` §4). Only controlled terms; never a free-text value seen in a study |
| Approved exclusions | Source columns that the template marks as **known `NO_INFORMATION`** (for example a decode of a mapped code, or a legacy record id), each with its triage class and the register text. They are **hints**: the triage re-proves the class on 100 % of the rows of each study, and they still appear item by item in each study's register (`docs/23` §7). A clinical column is never an approved exclusion (H-249) |
| Design additions seen (H-249) | Items, forms and codes added by approved and applied design changes in earlier studies of the same source profile, with the source column and the design change hash. They let the team ask the study designer for the item **before** a new study is built; the template never applies them |
| Supplemental columns seen (H-265) | Source columns that earlier studies of the same profile loaded into a supplemental form (`docs/23` §3.7), with the evidence studies. Seen in three studies, a column is proposed to the study designers as a **standard casebook item** for the next studies: study → template library → resident vault |
| Matching hints | Column and item name patterns that let GATE 2 match a study's actual column names to the template's |
| Evidence | The studies whose signed mappings fed this version, by `project_id` and `plan_hash` |

**A template never changes a study design.** If a template maps to an item that a study's design lacks,
that mapping is simply not applicable in that study and the source column goes through the normal GATE 2
path (and, if nothing fits, to the triage and, for clinical data, to a design change, `docs/23` §3.4–§3.5).
This is the "no item without proof" rule (H-226, H-249). When a design change is applied and promoted
evidence shows the same addition in several studies, the template's next version records it as a
**design addition seen**.

### 4.4 How GATE 2 uses a template (H-227)

1. **Template first.** GATE 2 matches the study's source columns and design items against the pinned
   template and fixes the matched pairs as **claimed** pairs before scoring, the same mechanism as a
   rulepack re-proposal (`docs/22` §5.3, `docs/04` §2.6).
2. **Scoring for the rest.** Columns the template does not cover, or whose match fails the template's
   evidence checks on this study's profile, go through normal scoring and assignment (`docs/04` §2.5,
   §2.6).
3. **Diff against the template.** The proposal is presented as a **diff against the approved template**:
   pairs taken unchanged, pairs taken with a different transformation, pairs not covered, template pairs
   not applicable. **Sign-off 1 reviews that diff**, not the whole mapping. Taken-unchanged pairs are
   listed and counted; their evidence is still in the package.
4. A study whose diff is **empty** (every pair taken unchanged, every uncovered column an approved
   exclusion) is a green-lane candidate for sign-off 1 (§6.2).

### 4.5 Building and promoting templates

```text
crucible template draft   --from-project <p> --run <r> --template <profile>/<name>
crucible template promote --template <profile>/<name> --draft <id>
```

- **Draft** (method `template.draft`, capability `PLAN_PROPOSE`): takes the **signed** plan of a study
  (sign-off 1 must exist) and produces a template draft: the mappings, unions, codelist value maps and
  exclusions, stripped of anything study-specific (study codes, site ids, values). The host refuses to put
  in a draft any value that is not a codelist term of the design.
- **Promote** (method `template.promote`, capability **`PROMOTE_TEMPLATE`**, Supervisor): reviews the
  draft as a diff against the current version and promotes it as the next version. Event
  **`TEMPLATE_PROMOTED`** with `template_hash`, predecessor and the evidence studies. Promotion **needs
  re-authentication** (`docs/03` §12.3, the single list), because one promotion affects many studies.
- Promotion and template use are separated: the Supervisor who promotes a version may not be the only
  signer of sign-off 1 for a study whose diff is empty against that same version (§7.2).
- **Maturity.** A template version is **mature** when at least **three** studies that used it unchanged
  have reached `RECONCILED` without a migration difference attributed to the template. The dashboard shows
  each version's maturity; the ≤ 1 working day target applies only to mature templates (§9.3).

### 4.6 Impact of a template change across studies

Each study pins its template version in `project.json` (`docs/22` §1.1). A new version **never** changes a
pinned study silently. On `TEMPLATE_PROMOTED` the host computes the **template impact matrix** (method
`template.impact`, also callable before promotion on a draft):

| Study state | Effect of a new template version | What the study needs |
| --- | --- | --- |
| `INTAKE`, `PROFILED` | The study is re-pinned to the new version automatically (no plan exists yet) | Nothing |
| `MAPPED` (sign-off 1 not signed) | Offered: re-propose from the new version. The proposal becomes `STALE` only if the operator accepts | A new proposal and its diff |
| `SIGNED_OFF_1`, `REHEARSED`, `SIGNED_OFF_2` | Kept on the pinned version. Adopting the new one is a **rulepack-like change** of the impact matrix (`docs/22` §5.2): sign-off 1 of the diff, the affected tranches re-run, and sign-off 2 again if it was signed | Operator's choice; the dashboard lists the studies |
| `CUTOVER` | Kept on the pinned version; adoption is refused until `RECONCILED` | Nothing during cutover |
| `RECONCILED`, `CLOSED` | Never changed. If the new version **fixes a defect** of the pinned version (the promoter marks it so, with the defect description), the matrix lists every reconciled or closed study whose plan used the faulty pair | The Supervisor decides per study whether a corrective child run is needed (`docs/22` §2.3; reopening first if `CLOSED`, §6.4) |

The impact matrix is part of the `TEMPLATE_PROMOTED` evidence: which studies are affected, how, and what
each needs. It carries no values.

---

## 5. Exception-based dashboard

The **Portfolio** screen (`docs/10`) shows, by default, **only what needs a human**. Everything inside
tolerance runs and is counted, not shown. Its content (H-233):

| Panel | What appears | Source |
| --- | --- | --- |
| **Blocked** | Each `BLOCKED` study with `blocked_on`, the code, since when, the owner of the next action, and a link to the study's own screen | §2.3 |
| **Decisions** | Open patterns and `pending_decision` rows per study, grouped by pattern, with the number of cells and whether the pattern also appears in other studies of the same template (a template issue shows up as the same pattern in many studies) | `decisions.list` per study |
| **Sign-offs due** | Studies in `MAPPED` or `REHEARSED`, split into **green lane** (§6) and **needs review**, with how long each has waited | §2.1, §6.2 |
| **Reconciliation** | Studies whose GATE 5.5 found migration differences, or rule effects that the rule list could not explain (`docs/23` §9) | GATE 5.5 |
| **Schedule risk** | Studies whose `target_cutover` is at risk: projected lead time (from measured stage times, §9) beyond the planned date; external sign-offs past their SLA; loader budget nearly used | §3.4, §8, §9 |
| **Templates** | Template drafts awaiting promotion; impact matrices with studies to act on (§4.6) | §4 |
| **Design changes** (H-249) | Every study with a design change, always an exception: items proposed, under review, approved, rejected, applied, waiting for the sponsor's sign-off or for the study designer; studies `BLOCKED` with `DESIGN_GAP_TOO_LARGE`; age and owner of the next step | `crucible.design_change.v1` and its events |
| **Capacity** | Pool utilisation, queued units and the oldest queue age; only shown as an exception when a unit has waited longer than `queue_age_alert_minutes` (default 60) | §3 |

Rules:

- **Counts, not lists, for what is fine.** The header shows the number of studies per state and the
  number in the green lane; clicking a count opens the list.
- **No cell values on the portfolio screen.** It shows identifiers, counts and codes. Values are seen only
  inside a study's own screens, with `READ_PHI` (`docs/03` §12).
- **Owner and age on every exception.** An exception with no owner is itself an exception.
- The same content is available as `portfolio status --json` (§10) for scripting.

### 5.1 Sample portfolio view

Illustrative, with made-up study codes except XP-301:

```text
PORTFOLIO · 172 studies · host 14 threads / 6 run slots · 4 active · 2 queued (oldest 7 min)
INTAKE 61 · PROFILED 9 · MAPPED 6 · SIGNED_OFF_1 5 · REHEARSED 4 · SIGNED_OFF_2 3 · CUTOVER 1
RECONCILED 2 · CLOSED 74 · BLOCKED 7                                  Green lane: 5 (sign-off 1: 3, sign-off 2: 2)

BLOCKED (7)                                                                        owner        since
  XP-301   SIGNED_OFF_1  DECISION   37 rows HIERARCHY_INCOMPLETE (LBLOC)          Supervisor   2 h
  ON-114   MAPPED        EXTERNAL   CDE not published for identity_test           Study design 3 d
  CV-208   REHEARSED     FAILURE    READBACK_MISMATCH 4 items                     Operator     40 min
  RS-044   PROFILED      LOADER_LIMIT test loads 4 of 4 planned used              Operator     1 d
  NE-019   INTAKE        DEPENDENCY waits NE-011 RECONCILED (wave W3 pilot)       —            5 d
  …
DECISIONS (open patterns)
  P-017  date ambiguity dd/mm vs mm/dd  XP-301 4,104 cells · also in 2 studies of generic_odm/cdash-core@3
SIGN-OFFS DUE                                                    green lane     needs review
  Sign-off 1 (Supervisor)                                        3 (oldest 1 d)  2
  Sign-off 2 (Release)                                           2 (oldest 4 h)  2
SCHEDULE RISK
  Wave W2 cutover 2027-02-15: RS-044 projected +6 d (loader budget)
TEMPLATES
  generic_odm/cdash-core@4 draft d14 awaiting promotion · impact: 6 studies MAPPED, 0 closed affected
```

---

## 6. Green-lane batch sign-off

### 6.1 What it is

A signer may approve **several studies in one session**. It still produces **one signature per study**,
each over that study's own evidence, exactly as if signed one by one (H-233). The session only removes the
repeated navigation; it does not merge evidence or create a portfolio-level approval.

### 6.2 Who qualifies (the green lane)

A study is in the green lane for a sign-off only if it has **zero open exceptions** for that sign-off:

| Sign-off | Green-lane conditions (all must hold) |
| --- | --- |
| **Sign-off 1** (`APPROVE_GATE2`) | Not `BLOCKED`. Template **mature** (§4.5). Diff against the template **empty** (§4.4): every pair taken unchanged; every uncovered column an approved exclusion re-proved `NO_INFORMATION`. **No design change of any status** (H-249). No `OPEN` pattern. No `pending_decision`. No `value_set_extension`. No `STALE_EVIDENCE` or `STALE_MAPPING` verdict. Dry-run coverage complete (`docs/04` §2.10) |
| **Sign-off 2** (`APPROVE_GATE4`) | Not `BLOCKED`. 0 `OPEN` patterns and 0 `pending_decision` (H-192). No amendment and no intervention in the run. Auditors agree on every tranche with no arbitration. Rehearsal current and read back 100 % (H-208) with no migration difference. Loss register contains only approved-exclusion items of the template (`NO_INFORMATION` with proof) and query items `QUERY_NOT_TRANSFERABLE` of the standard kind (`docs/23` §6, §7); no `SPONSOR_DECLINED` entry. **No design change in the study**, applied or not (H-249). External sign-offs required for sign-off 2 attached |

A study that fails any condition is shown under **needs review** and is signed one by one on its own
screen. The engine re-checks the conditions at signing time; it does not trust the list the screen
showed.

XP-301 is **not** green-lane at either sign-off: it has open patterns (P-017 before sign-off 1; the
amendment and the T5 rows before sign-off 2), a loss register with study-specific items and the design
change `DC-C-01` (H-249; `docs/10` §0.3). It is signed on its own screens.

### 6.3 The session

```text
crucible approve batch --gate <2|4> --projects <p1>,<p2>,…
```

1. The client asks the host for the **session manifest**: for each listed study, its active run, the hash
   it would sign (the plan hash for sign-off 1; the Merkle root of the sealed tranche manifest set and the
   loss register hash for sign-off 2, `docs/20` §3.5, H-210a), and the green-lane check result. Studies
   that fail the check are removed from the session and reported.
2. The signer sees, per study, the **green-lane summary card**: counts, the template version, the coverage
   figures, the loss register items one by one (H-228 d), the rehearsal result. Each card has its
   required evidence items to acknowledge (`EVIDENCE_ACKNOWLEDGED` per study, `docs/04` §2.16, §4.5.1).
   A card cannot be acknowledged without being opened.
3. The signer re-authenticates **once for the session**. The SSPI exchange (`docs/14` §1.3) is bound to
   the hash of the session manifest, which lists every (project, run, hash).
4. The host emits, **per study**, the same events as a single sign-off (`APPROVAL_SIGNED` +
   `CHAIN_ANCHORED` in that study's chain, and `LOSS_REGISTER_SIGNED` for sign-off 2), each with the
   study's own fixed signature text. Then it emits one **`BATCH_SIGNOFF_SESSION`** in the installation
   chain listing the session manifest hash and the event id of each per-study signature.
5. If one study fails its re-check at step 4, that study is not signed and the others are. No partial
   signature exists for a study.

Limits:

- **At most `batch_max_studies` per session** (default 10), so a session stays reviewable.
- Only sign-off 1 and sign-off 2. **Close acts, cutover go/no-go, `ACCEPT_UNLOADED`, `PURGE_DEST` and
  every two-person action are never batched.**
- A withdrawal (`approval.withdraw`) is per study, as always (`docs/22` §7).

---

## 7. Segregation of duties

### 7.1 What is claimed, honestly (H-234)

"One person manages 170 migrations" is true for **running** them and false for **approving** them. The
plan states it plainly:

- **One operator can run the whole portfolio**: enqueue, schedule, launch, investigate, prepare evidence.
- **GxP sign-offs need at least one other named identity per study.** Sign-off 1, sign-off 2 and the close
  act of a study cannot all be given by the identity that ran it. The signers are a Supervisor and a
  Release (`docs/03` §12), or the sponsor's data manager or QA as **external sign-offs** recorded with
  `signoff attach` (`ATTACH_SIGNOFF`, H-202).
- The two-person rules stay as they are: `APPROVE_CLOSE` (Supervisor and Release), `PURGE_DEST` (Release
  executes, Supervisor confirms), `ACCEPT_UNLOADED` (both).
- In the MVP an identity is a Windows account and a sign-off is **not** a personal electronic signature
  (`docs/14` §1.3). That limitation is in every report and applies to batch sessions too.

### 7.2 What the engine enforces per study

| Rule | Enforcement |
| --- | --- |
| The SID that proposed the plan (`plan.propose`) does not sign that study's sign-off 1 | Refused with exit code 7 |
| The SID that promoted the pinned template version is not the **only** signer of sign-off 1 for a study whose template diff is empty | Refused with exit code 7 unless an external sign-off for the mapping is attached |
| At least one of the two close-act signatures comes from an SID that did not run GATE 2 or GATE 5 for the study | Refused with exit code 7 |
| Same person holding Supervisor and Release signing both sign-offs | Recorded as `SAME_ACTOR_BOTH_APPROVALS` (I2, `docs/17`), as today |

### 7.3 A realistic team for 170 studies

| Role | People | Load |
| --- | --- | --- |
| Operator | 1 | Runs the portfolio; holds `PORTFOLIO_ADMIN` |
| Supervisor | 1–2 | Sign-off 1, decisions, template promotion |
| Release | 1–2 | Sign-off 2, go/no-go, production loads, close acts |
| Sponsor data manager / QA | Per sponsor | External sign-offs |

This is a declared assumption, not a measured result. The measured human time per study (§9) tells
whether it holds.

---

## 8. Waves and per-study cutover

### 8.1 Waves

A **wave** is a group of studies whose cutovers are planned in the same calendar period, usually by
sponsor, legacy system or template. A wave has: an id, a list of studies, a calendar window, and
optionally a **pilot study** that the other studies depend on (§3.1). Waves are stored in
`crucible.portfolio.v1` and changed with `portfolio set --wave` (`PORTFOLIO_ADMIN`).

A wave is a **planning unit, not an execution unit**:

- Each study of the wave has its **own** cutover: its own freeze, final extract, delta run, go/no-go,
  load, readback and close (`docs/22` §9). No step is shared across studies.
- A study that slips leaves the wave's calendar (or moves to the next wave) **without affecting the other
  studies** of the wave.
- `portfolio plan` (§10) checks a wave's calendar against capacity: overlapping cutover windows must fit
  the host's capacity (§3.2) and each study's loader budget (§3.4); it reports conflicts before any
  window is agreed with the sites.
- **One target, several sources: the resident model (H-253).** When several studies of a wave load into
  the **same** target study (for example several legacy sources consolidated into one Vault study, the
  model of the test sets' resident run, `docs/25` §1), they are migrated **one at a time**, each through
  its full lifecycle, ordered with `depends_on` on the previous study's `CLOSED` state. A design change
  applied by one (H-249) is the design the next one maps against: its GATE 2 and sign-off 1 run on the new
  casebook version. After each load the **non-regression check** proves, with a per-casebook hash snapshot
  taken before and after, that every casebook the load did not write is unchanged; a changed one blocks
  that study's close and is reported as a finding of that study only (§11).

### 8.2 Per-study cutover of a live study (H-231)

Live studies keep collecting data during the migration. The per-study cutover follows `docs/22` §9 with
these study-specific points:

| # | Step | Notes |
| --- | --- | --- |
| 1 | **Bulk load** (optional) on `identity_prod` before the freeze | Used when the study is large; counts as one load against the loader budget (§3.4) |
| 2 | **Site data-entry freeze** window starts: the sites of the study stop entering data in the legacy EDC | Declared in the cutover record by the study's data manager (outside CRUCIBLE), with the reference of the communication to sites. The study enters `CUTOVER` |
| 3 | **Final extract** with `--previous` | Diff by key (`docs/22` §4.2) |
| 4 | **Delta run**, sign-off 1 of the diff, re-rehearsal, sign-off 2 (loss register included) | `docs/22` §9.2 steps 4–6 |
| 5 | **Go/no-go** (`APPROVE_CUTOVER`, Release) | The checklist adds: freeze declared; loader budget left for this load and one corrective reload |
| 6 | **Production load** (GATE 5) through the study's sink; GATE 5.1 re-checks the source fingerprint | With the Migrator package, the load is run outside CRUCIBLE and its completion declared |
| 7 | **GATE 5.5**: value-level readback and classification (migration difference vs rule effect) | `docs/23` §8, §9. The study enters `RECONCILED` when it closes clean |
| 8 | Sites resume data entry **in Vault EDC**; the freeze ends | Communications log (`docs/22` §9.7) |

The freeze window is the binding constraint of a live study: sites cannot enter data while it lasts. The
scheduler therefore gives `CUTOVER` units absolute priority (§3.3), and the go/no-go checklist compares the
measured duration of steps 3 to 7 from the study's own rehearsal with the agreed freeze window
(`docs/22` §9.5).

Study environments map to CRUCIBLE identities: the study's development and test environments to `test`,
production to `prod` (H-231).

---

## 9. Metrics and portfolio report

### 9.1 Principle (H-235)

Every efficiency figure is **measured, not promised**. The plan gives targets; the portfolio report gives
the measured values and how they were measured. A target that is not met is reported as not met.

### 9.2 What is measured

| Metric | Definition | How it is measured |
| --- | --- | --- |
| **Human time per study** | Active human time spent on one study from `STUDY_ENQUEUED` to `PROJECT_CLOSED`, **excluding time waiting for external sign-offs** | Sum of (a) UI focus time on that study's screens, from the client's activity heartbeats (idle over 2 minutes not counted; no PHI in heartbeats); (b) duration of CLI commands run by people for that study; (c) declared time for work outside the tool (calls with sites, emails), entered by the operator per study. The three parts are reported separately |
| **Lead time per stage** | Calendar time spent in each `study_state`, and in `BLOCKED` per `blocked_on` | From the `STUDY_STATE_CHANGED` timestamps |
| **Exception rate** | Exceptions per study and per 100,000 item values: patterns decided, `pending_decision` rows, interventions, arbitrations, migration differences at GATE 5.5 | From the study's events |
| **Green-lane rate** | Share of sign-offs given in the green lane | From `BATCH_SIGNOFF_SESSION` |
| **Throughput** | Studies reaching `CLOSED` per week; item values loaded per hour per study (measured, `docs/22` §9.5) | From events and load timings |
| **Capacity use** | Utilisation of each pool (§3.2), queue age, parked time | From the scheduler |
| **Template effect** | Per template version: pairs taken unchanged / total, exceptions per study, studies that needed a corrective reload because of it | From GATE 2 diffs and the impact matrices |
| **Design changes** (H-249) | Per study, per template version and per source profile: items proposed, approved, edited, rejected (with destination), applied, `SPONSOR_DECLINED`; studies `BLOCKED` with `DESIGN_GAP_TOO_LARGE`; time from proposal to applied | From `DESIGN_CHANGE_PROPOSED`, `DESIGN_CHANGE_APPROVED`, `DESIGN_CHANGE_APPLIED` and `EXTERNAL_SIGNOFF_ATTACHED` |

### 9.3 Targets

| Target | Value | Condition |
| --- | --- | --- |
| Human time per **standard** study from a **mature** template | **≤ 1 working day (8 h)**, excluding waiting for external sign-offs | Standard study: its source profile is one of §4.2 with a promoted configuration; its design is built from the template's form set; no form outside template coverage. Mature template: §4.5 |
| Parallel studies | Not a fixed number: limited by host capacity (§3.2) and **measured in the full rehearsal** (`docs/15` §5) | The rehearsal runs several C_massive-size and A_control-size studies together (`docs/25`) |
| Exception rate and lead times | No fixed target in the MVP: the first 10 studies give the baseline | Reported per template version |

XP-301 is **not** a standard study for this target: its patterns and orphans are there on purpose
(`docs/25` §5). Its measured human time is reported, but outside the target population.

### 9.4 Portfolio report

`crucible portfolio report` (§10) produces a signed report (the tool's signature, `docs/14` §1.3) for a
period: the metrics of §9.2 per study, per template version and per wave; the target table of §9.3 with
measured values; the studies closed and their close-act hashes; the exceptions by kind; the design change
counts of §9.2 (proposed, approved, rejected, applied items) per study and in total (H-249). It carries no PHI
and follows the report formats of `docs/20` §6.1.

---

## 10. CLI and methods

**`docs/14` §1 is the only CLI table** (H-179) and owns the signatures; this list names the commands and
methods so the rest of this document can be read. Portfolio and template commands are **installation
scope**: they take no `--project` except to name the study they act on.

| Command | Method | Capability | Event |
| --- | --- | --- | --- |
| `crucible portfolio add --project <p> [--priority <n>] [--wave <w>]` | `portfolio.add` | `PORTFOLIO_ADMIN` | `STUDY_ENQUEUED` |
| `crucible portfolio status [--blocked] [--wave <w>] [--json]` | `portfolio.status` | `BOARD` | — |
| `crucible portfolio plan [--horizon-days <n>]` | `portfolio.plan` — dry schedule: admission order, capacity forecast, wave calendar conflicts, loader budgets. No side effects | `BOARD` | — |
| `crucible portfolio run [--stop]` | `portfolio.run` — starts or stops the scheduler's automatic steps (§3.3) | `PORTFOLIO_ADMIN` (+ the capabilities of the steps it starts: `EXTRACT`, `PLAN_PROPOSE`, `RUN`) | `CONFIG_CHANGED` |
| `crucible portfolio set --project <p> [--priority] [--wave] [--depends-on <q>:<state>] [--target-cutover <date>] [--hold <reason> \| --release]` / `portfolio set --capacity <key>=<value>` | `portfolio.set` | `PORTFOLIO_ADMIN` | `CONFIG_CHANGED` |
| `crucible portfolio report [--from <date>] [--to <date>]` | `portfolio.report` | `REPORT` | `REPORT_SIGNED` |
| `crucible template list [--profile <p>]` | `template.list` | `BOARD` | — |
| `crucible template draft --from-project <p> --run <r> --template <profile>/<name>` | `template.draft` | `PLAN_PROPOSE` | — |
| `crucible template promote --template <profile>/<name> --draft <id>` | `template.promote` | `PROMOTE_TEMPLATE` | `TEMPLATE_PROMOTED` |
| `crucible template impact --template <profile>/<name>@<version>` | `template.impact` | `BOARD` | — |
| `crucible approve batch --gate <2\|4> --projects <p1>,<p2>,…` | `approve.batch` | That of the sign-off (`APPROVE_GATE2` or `APPROVE_GATE4`) | `APPROVAL_SIGNED` per study + `BATCH_SIGNOFF_SESSION` |

- **The source profile and the mapping template are declared at `project create`** and recorded in
  `project.json` (`docs/22` §1.1); `portfolio add` enqueues an existing project.
- `PORTFOLIO_ADMIN` is an Operator capability; `PROMOTE_TEMPLATE` is a Supervisor capability
  (`docs/03` §12, which is also the only re-authentication list).

Example for the reference study:

```bat
:: Operator — creates the study's project with its profile and template (docs/22 §8.1), then enqueues it
crucible project create --project prj_xp-301 --config config\xp-301.toml
crucible portfolio add --project prj_xp-301 --priority 3 --wave W2
:: Operator — checks the schedule, then lets the scheduler run the automatic steps
crucible portfolio plan --horizon-days 30
crucible portfolio run
:: Anyone — exceptions only
crucible portfolio status --blocked
```

---

## 11. Failure isolation between studies

### 11.1 What is isolated by construction

| Asset | Isolation |
| --- | --- |
| Keys | One K, one data key per project; `K_idem` per idempotency domain (`docs/14` §4.3, H-175). A compromise or a lost key affects one study (or one domain) |
| State | Each project has its own `project.json`, chains, ledgers, extracts and runs. No study reads another study's artifacts |
| Locks | One run lock per project (H-178); no lock spans studies |
| Templates | Studies pin a template version; a new version never changes a pinned study silently (§4.6) |
| Evidence | Each study's evidence, sign-offs and close act stand alone. `BATCH_SIGNOFF_SESSION` only lists them |
| Failures in a step | A failed tranche, an `WORKER_OOM`, a broken invariant or a gate stop affects only its study; the study goes `BLOCKED` and is parked (§3.5) |

### 11.2 What is shared, and how each shared failure is handled

The factory runs in **one engine host process** and **one egress-broker**. Sharing them is what makes the
factory possible; it is declared, not hidden.

| Shared element | Failure | Effect | Containment |
| --- | --- | --- | --- |
| Engine host process | Crash, power loss, restart | Every running study stops | Each study resumes from its own persisted state (`docs/01` §6.2); no study's recovery depends on another's. A panic inside one study's coordinator task is caught and turns that study `BLOCKED` (`FAILURE`, exit code 10) without stopping the host |
| Worker pool and memory | One study's units exhaust memory | `WORKER_OOM` for that unit | Admission control and the byte semaphore (`docs/01` §7.2); `max_share` (§3.3) |
| Disk | The volume fills | No new unit is admitted for any study | Disk reservations per unit (§3.2); the dashboard alerts before the margin; units already running finish or fail cleanly |
| Egress-broker | Destination down, credentials expired, rate limit | Only studies using that vault and identity wait | API budgets per vault and identity (§3.2); the broker backs off per identity; other identities keep working |
| Template library | A faulty template version | Studies that pinned it | Impact matrix (§4.6); maturity rule (§4.5) |
| Portfolio file | Corrupt or lost | The queue and settings | It is rebuilt from the installation chain and the projects' own chains (the derived states are re-derived, §2.4); no study data depends on it |

### 11.3 Tests

The full rehearsal (`docs/15` §5) runs several studies in parallel from the test sets of `docs/25`
(XP-301 = C_massive, A_control, B_poor) and must show: a study made to fail (B_poor with an injected
invariant break) goes `BLOCKED` and is parked while the others finish with identical results to a solo
run; a host kill in the middle resumes every study; a template promoted mid-run changes no pinned study.

### 11.4 Moving a study between installations

A project carries its own chains, including its `STUDY_STATE_CHANGED` events (§3.6), and its keys move
through escrow (`docs/14` §4.3). Moving a study to another installation (another factory host) is the
planned machine move of `docs/14` §12.3 applied to one project; the receiving installation enqueues it with
`portfolio add` and derives its state from its chain.
