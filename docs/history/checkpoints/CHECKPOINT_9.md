# CHECKPOINT 9 - Phase 9 (the sinks)

> **Phase 9 is implemented as libraries and verified against doubles; it is not
> wired to a destination.** docs/15 section 2 asks for `sink_edc_api` (the
> public Clinical Data API, through the broker), `sink_vault_objects`
> (secondary, H-240) and a `sink_edc_internal` conformance test against a stub,
> **after** the Phase 1 spike. What is here: the shaping of the calls, the
> public limits, the value formats, the mapping of the answers and the
> conformance suite. What is not: a transport — no destination exists on this
> machine, and the broker is the only component allowed to open a socket.

## 1. What was built

| Milestone | What it is |
| --- | --- |
| 9a | `crucible-load/src/edc_api.rs`: the calls of the public Clinical Data API with their **public limits** (100 subjects, 100 events, 25 forms × 100 items, 1,000 records per retrieve page), the **value formats** of docs/23 §4.1 (code, number, value + unit code, `yyyy-MM-dd` with `UN`, ISO 8601 UTC with `Z`, `HH:mm`, `true`/`false`, text with the ASCII hyphen-minus only), the splitting of form data into calls, the mapping of an upsert answer and the rate budget (2,000 calls per five-minute window, 20 logins per minute). |
| 9b | `crucible-load/src/vault_objects.rs`: the bulk `/vobjects` request with its two limits (500 records, 50 MB), the uniqueness of `idParam`, the headers (`X-VaultAPI-ClientID` generic per installation, migration mode and No Triggers **only** where the plan declares them), the mapping of docs/20 §9.2.1 in input order with the `id_param_value` check, and the burst back-off near 10 %. |
| 9c | `crucible-load/src/internal.rs`: `sink_edc_internal` as an **interface** with a conformance suite — idempotence by key, agreement of `exists` and `read_back` with what was written, coherence of the declared capabilities — plus a stub that passes and a stub that fails and is named. |

**Verified:** `cargo test -p crucible-load --lib` → 71 passed (14 of them new);
`cargo clippy -p crucible-load --all-targets -- -D warnings` clean.

## 2. What the sinks declare they cannot do

These are declarations, not gaps (docs/23 §5.2, ✅ CONFIRMED S1):

- **No original user or original date** on the data endpoints of
  `sink_edc_api`: the legacy author and time stay in the audit archive.
- **No rule deactivation**: every submitted form runs the study rules, and
  their effects are classified at GATE 5.5.
- **No sign, freeze or lock** endpoints: those attributes go to the loss
  register when this sink is used.
- **An upsert answers `SUCCESS:UPDATED` even when nothing changed**, so the
  answer can never give `LOADED_UNCHANGED`; GATE 5.5 decides it from the
  ledger's digest, and a value already equal after `readback_normalize` is not
  sent at all (`not_resent`).

## 3. What is not here, and why

| Item | Why |
| --- | --- |
| A transport | The broker is the only component allowed to open a socket, and its executable does not exist yet (Phase 7). `deny.toml` bans every HTTP stack in the engine's graph; the only sanctioned transport here would be WinHTTP through `windows-sys`. |
| A run against a real destination | No Vault, no Clinical Data API and no internal loader exist on this machine. The mapping is verified against the documented shapes only. |
| The exact body of the `/vobjects` bulk request | The documents pin the limits, the order of the results, `idParam` and the headers, but not the body; the shape used here is declared (IMPLEMENTATION_NOTES.md D-155) and marked ⚠. |
| The `sink_edc_api` rate headers | Whether the Clinical Data API returns the same headers as the platform API is ⚠ (#45); the budget counts calls against the documented burst limit when the headers are absent. |

## 4. What remains, in order

1. The broker executable, which is what turns these calls into requests.
2. A run against a real destination, which only the owner can authorise.
3. Phases 10, 11 and 12.
