# CHECKPOINT 11 - Phase 11 (partial)

> **Phase 11 is partial.** docs/15 section 2 asks for the portfolio layer
> (docs/24, H-232–H-235): the study state machine, the queue and capacity
> scheduler, the template library and promotion, the exception-based
> dashboard, the green-lane batch sign-off, the waves and the per-study
> cutover, the portfolio report and the failure isolation between studies —
> and the full resident-vault run, which needs the test sets. What is here: the
> **state machine, the queue, the admission rule, the exception list, the green
> lane and the report**, as a tested library. What is not: the host methods, the
> template library, the waves beyond their queue fields, and the resident-vault
> run.

## 1. What was built

`crucible-core/src/portfolio.rs`:

| Piece | What it does |
| --- | --- |
| `StudyState` and `derive_state` | The ten states of docs/24 §2.1 and the derivation of §2.4: a pure function of the facts, so the state can never be set by hand. `CLOSED` is never `BLOCKED`; waiting for a sign-off is the normal next step, not a block. |
| `BlockedOn` | The six classes of §2.3: decision, failure, external, loader limit, dependency, hold. |
| `Readiness` and `Study::readiness` | The four readiness values of §3.1, including the `depends_on` relation. |
| `Study::order_key` | The order of §3.1: a study inside its cutover window first, then priority, then **age**, then enqueue order. Ageing raises the effective priority by one step per minute waited, capped at eight steps, and never overtakes a cutover window. |
| `admit` | The admission rule of §3.3: a unit starts only when **all** its reservations fit at once; one active run per study; `max_share` keeps a study from taking more than half of the threads while another `READY` study has work queued; the loader budget per study; and a unit too large to ever fit blocks its study with `FAILURE` instead of waiting forever. |
| `exceptions` | The exception-based dashboard of §5: open exceptions, sign-offs due and SLA risks; a study that only waits for capacity is not listed. |
| `green_lane_eligible` | §6.2: no open exception, no intervention, no amendment item, no undecided loss-register entry. |
| `report` | §9.4: counts per state that sum to the studies, the exception count and the exception rate **in basis points** (H-235: integers, never floats). |

**Verified:** `cargo test -p crucible-core --lib` → 188 passed (9 of them new).

## 2. What is not implemented, and why

| Item | Why |
| --- | --- |
| The host methods `portfolio.add`, `.status`, `.plan`, `.run`, `.set`, `.report` | The portfolio file `crucible.portfolio.v1` and the installation chain need the host; the library is ready for them. |
| The template library and promotion (docs/24 §4) | Not started. |
| The waves and the per-study cutover (§8) beyond the queue fields | Not started. |
| The green-lane batch session (§6.3) | The eligibility rule exists; the session needs the host. |
| The full resident-vault run (A_control, B_poor, C_massive into one vault) | The test sets are being regenerated; nothing was run against `testdata`. |

## 3. What remains, in order

1. The host methods and the portfolio file.
2. The template library, the waves and the batch session.
3. The resident-vault run, once the owner says the test sets are ready.
