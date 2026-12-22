# vaultsim — CRUCIBLE's test double of the Vault EDC target

Spec: `docs/25-test-datasets.md` §2.9. vaultsim simulates **only behaviour the public
documentation states** (items S7, S9–S13, S15 of `docs/23` §1.1). It never claims to reproduce the
vendor's loader: a difference found in a rehearsal is fixed here, not in CRUCIBLE.

```text
python -m vaultsim init --design cde.json --sites sites.csv --study XP-301 --out vault.db [--label L]
python -m vaultsim load --stdin --db <db> [--rules on|off] [--inject <file>] [--migration <id>]   (L1 stream)
python -m vaultsim extract <db> --stdout                                                          (L1 stream)
python -m vaultsim load-package <pkg> --db <db> [--rules on|off] [--inject <file>]   [legacy]
python -m vaultsim report <db> --load <n> [--out <dir>]
python -m vaultsim extract <db> --out <dir>                                         [legacy]
python -m vaultsim edit <db> --key <item key> --value <v> [--unit U] [--user U] [--reason R]
python -m vaultsim apply-design-change <change.json> --db <db> [--design <cde.json>] [--out-design <cde.json>]
python -m vaultsim add-sites <db> --sites <sites.csv>
python -m vaultsim snapshot <db> [--out <hashes.json>]
python -m vaultsim set-migration <db> --id <migration id>
python -m vaultsim serve <db> [--host 127.0.0.1] [--port 8765] [--user U --password P]
```

The optional HTTP front (W4) is described in "HTTP API (test double)" below; it binds **127.0.0.1
only** and uses the Python standard library (`http.server`).

Python: `vaultsim.design.apply_design_change(db_path, change: dict) -> int` (new casebook version),
`vaultsim.ops.add_sites(db, sites_csv)`, `vaultsim.snapshot.snapshot(db) -> dict`.

`load-package`, `edit`, `apply-design-change` and `add-sites` change the database **in place**: run them on a copy of
`testdata/V_vault/vault.db`. Exit code 2 = package refused (nothing loaded) or edit refused.

## Keys

Object keys join the structural key (`docs/23` §2.1) down to the object's level with `|`; sequences
are integers. Item: `001|XP301-001-9001|SCR|1|SCR|DM|1|DM|1|AGE`; form:
`002|XP301-002-0004|WK08|1|WK08|VS|1`; item group: `…|VS|1|VS|1`.

## Package (template schema `crucible-vaultsim-template/1`)

The vendor's CSV template columns are not public (I16). vaultsim declares its own versioned
template schema, derived from the design (`vaultsim/template.py`; its SHA-256 is in
`V_vault/EXPECTED.json` → `template_schema`). CRUCIBLE's `sink_edc_migrator_package` must write
this schema version when the target is vaultsim.

- `data/<FORM>.csv`: `site, subject, event_group, event_group_seq, event, form, form_seq,
  item_group, item_group_seq`, every **non-derived** item of the form in design order with
  `<ITEM>__UNIT` after each unit item, then `source_system, source_id, source_user, source_type,
  source_created`. One row per item-group record. Empty cell = no value.
- `data/events.csv`: `site, subject, event_group, event_group_seq, event, event_date,
  did_not_occur (true/false), dno_reason`, provenance columns. **Every event a form row needs must
  be here (or already in the vault)**, including the dateless `LOGS` event.
- `data/queries.csv`: `query_id, level (EVENT|ITEM), <structural key>, msg_seq, status (1|2|3),
  text, time_local`.
- `data/attributes.csv`: `level (subject|event_group|event|form|item_group|item), <key>,
  attribute (ILB, ILB_REASON, DMR, SDV, FREEZE, LOCK, ESIG), value`.
- `crucible_manifest.json` is optional; when present its `study` must match the vault.
  `mapping/` is ignored. `vaultsim.template.write_package()` writes a valid package.

## Load behaviour

| Behaviour | Basis |
| --- | --- |
| Partial hierarchy (missing site/event/key part, form not scheduled in the event, event did not occur) dropped **silently**, listed only in `Orphaned` | S12, docs/23 §2.3 |
| Value not valid for its item (docs/23 §4.1 formats; Unicode hyphens) → the form is `Failed_Skipped` (detail lists the values); its item groups are `Failed-Parent`; nothing of it is stored | S12 |
| Provenance fields stored as received | S13 |
| Rules off during the load; with `--rules on` R01–R06 run once after it, on this load's records only | S7, docs/25 §2.6 |
| Queries: event/item level only; first message Open; statuses 1/2/3 only; no two Answered in a row; text ≤ 500; id 1–50; attributed to `cdms.migration.user` | S10 |
| Attributes ILB, ILB_REASON, DMR, SDV, FREEZE, LOCK, ESIG; ESIG sets the forms below to `submitted` | S9 |
| 8th load or > 100 GB per study **migration** refused; the migration id comes from `--migration`, the package manifest's `migration_id` or `meta.migration` (`set-migration`), and is stored in `load_log.migration` (column added on first use); without an id every load of the vault counts | S11, H-253 |
| Report listings capped at 10,000 rows (counts are not capped) | S12 |

**Choices not stated publicly** (vaultsim's own, ⚠️): an object that already exists is
`Failed_Skipped` with `ALREADY_EXISTS` (no upsert), except that a form already in the vault accepts new
item-group records whose (item group, sequence) key does not exist yet (corrective child loads, H-250); a package whose headers do not match the
template schema, is not UTF-8 or has a BOM is refused as a whole; required items are not enforced
at load; loaded forms are `in_progress` unless ESIG; `--rules` defaults to `off`; the report sheet
columns are CRUCIBLE's own; a rejected `VS` form lists only its **own** item groups as
`Failed-Parent` — cross-form dependencies (XP-301's 23 `LB` item groups) are declared by
CRUCIBLE's plan, which holds them (`HELD`, `PARENT_NOT_LOADED`), not by the loader.

## Design changes (H-249; CRUCIBLE's own model ⚠️)

`apply-design-change` reads a `crucible.design_change.v1` document and publishes casebook version
`n + 1` in `meta` (`casebook_version`, `cde_json`, `cde_sha256`, `design_changes`) and in table
`design_changes` (one row per change: id, versions, canonical SHA-256 of the change, items/forms/codes
added, skipped items, casebooks moved). Rules:

- An item is added only when its `review.decision` is `APPROVED` **and** `review.external_signoff_role` is
  set; `REJECTED_TO_ITEM` / `SPONSOR_DECLINED` items are recorded as skipped. Items of a `new_forms[]` entry
  are approved through the matching `items[]` entry (same form, item group, item) or their own `review`.
- `new_forms[]`: one form with one item group (`repeating` applies to both unless `form_repeating` /
  `item_group_repeating` are given), appended to the forms of every event of the listed `event_groups`.
- `codelist_extensions[]` add a code to a codelist (or a unit to a unit codelist); `new_codelist` on an
  approved item adds a codelist.
- **Refused as a whole (exit 2, nothing written):** wrong schema or study, base version not current, change
  already applied, unknown form / item group / event group / codelist, an added item with
  `required != false`, an approval without the sponsor's sign-off role, no approved addition, and anything
  that would remove or alter an existing event, form, item group, item, codelist code or unit (a name that
  already exists is an alteration).
- Existing casebooks are moved to the new version **without changing any stored value**: the per-casebook
  hashes of `snapshot` are unchanged (the version is reported beside them, not inside them).

## Snapshot (H-253)

`snapshot` writes one SHA-256 per casebook (`<site>|<subject>`) over the canonical dump of its subject,
event group, event, form, item group, item, attribute, query and query-message rows (every column, key
order), the casebook version and `root` = SHA-256 of the sorted `"<casebook> <hash>
"` lines. The resident
harness compares snapshots before and after each migration.

## Inject files

```json
{"description": "optional",
 "reject":        ["<form key>"],
 "mutate":        [{"key": "<item key>", "value": "...", "unit": "optional"}],
 "drop_unlisted": ["<item-group key>"]}
```

`reject` → `Failed_Skipped` (`REJECTED`) + `Failed-Parent`; `mutate` → the stored value differs from
the sent one, nothing reported; `drop_unlisted` → the item group is lost and counted as loaded.

## Rules (`docs/25` §2.6, read from `cde.json` → `rules[]`)

| Id | Function | Effect |
| --- | --- | --- |
| R01 | `age_years(from, to)`, complete dates only | overwrites `AGE` (`written_by = rule:R01`) |
| R02 | `bmi(weight, height, scale=1, HALF_UP)`, kg / cm | writes `VSORRES_BMI` (`rule:R02`) |
| R03 | `gt(SYSBP, DIABP)` | system query when false |
| R04 | `date_ge(AEENDAT, AESTDAT)` | system query when false |
| R05 | `range_by_unit(C=[35.0,42.0], F=[95.0,107.6])` | system query when outside |
| R06 | `date_ge(DSSTDAT, DM.RFICDAT)` (same subject) | system query when false |

System queries: `query_id = SYS-L<load>-<n>`, `origin = system`, `rule_id` set, one Open message
with the rule's `message`, time in the site's local time zone.

## Extract (study-data-extract double; layout ⚠️ CRUCIBLE's own)

`<FORM>.csv` per form (structural key + every item incl. derived + `__UNIT` columns),
`events.csv`, `queries.csv` (one row per message with `origin`, `rule_id`), `attributes.csv`,
`audit_export.csv` (vault audit trail + provenance of the object). Pre-existing ("only in V") data
is exported too.

## Stream mode (`vaultsim.stream.v1`, L1; docs/20 §12)

`load --stdin` reads a package and `extract <db> --stdout` writes an extract as one byte stream,
so `vaultsim` never reads package CSVs from nor writes extract CSVs to disk in this mode (the
whole stream is validated in memory before loading). Framing: one manifest JSON line
(`schema: vaultsim.stream.v1`, `kind: package|extract`, `files: [{name, bytes, sha256}]`), then
each file as `@@vaultsim.stream.v1 file <name> bytes=<N> sha256=<hex>\n` + exactly N bytes +
`@@vaultsim.stream.v1 end <name>\n`, then `@@vaultsim.stream.v1 eof\n`. A hash mismatch, wrong
kind, truncation or trailing bytes is refused as a whole (exit 2, nothing loaded). `package_hash`
is identical to the file mode. The file-based `load-package` and `extract --out` forms remain
and are marked `[legacy]` in `--help`. The tests are `testdata/tests/test_vaultsim_stream.py`.

## HTTP API (test double, W4)

`vaultsim/http_api.py` (stdlib `http.server`, `ThreadingHTTPServer`) exposes over one `vaultsim`
SQLite database the public Vault REST **shapes** that `crates/crucible-load` uses
(`edc_api.rs` and `vault_objects.rs`). It binds **127.0.0.1 only**; another host is refused
(`ValueError`). No third-party dependency, no other socket. `VaultApiServer(db, port=0, users=...)`
is usable in process (context manager: `start()` / `stop()`, `base_url`); `vaultsim serve <db>`
runs it from the command line. The tests are `testdata/tests/test_vaultsim_http.py`.

### Endpoints and public sources

| Method and path | What it is | Public source (also in `http_api.py`) |
| --- | --- | --- |
| `POST /api/{v}/auth` (form `username`, `password`) and `GET /api/{v}/auth?username=&password=` | Session login; returns `sessionId`, `userId`, `vaultIds[]`, `vaultId` | docs/09 §2 (F1, F3, G1); the GET/POST conflict is declared in docs/09 §2; 20 logins per minute, over it 429 (`LOGINS_PER_MINUTE` in `edc_api.rs`, docs/23 §10) |
| `POST /api/{v}/keep-alive` | Renew the session | docs/09 §2 |
| `GET\|POST /api/{v}/query?q={VQL}` | VQL readback with `CONTAINS (...)`, `PAGESIZE`, `next_page`/`page_url`, `X-VaultAPI-DescribeQuery: true` | docs/09 §5.1 (D1–D5, H-216); GET ≤ 6,000 and POST ≤ 50,000 characters |
| `POST /api/{v}/vaultsim/load?rules=on\|off&migration=<id>` | Load one `vaultsim.stream.v1` package from the request body (`Content-Type: application/vnd.vaultsim.stream.v1`, ≤ 60 MiB); returns the load JSON; `400 INVALID_STREAM`/`PACKAGE_REJECTED` leaves the vault unchanged | docs/20 §12 (L1; own format, not a Vault endpoint) |
| `GET /api/{v}/vaultsim/extract` | Return one `vaultsim.stream.v1` extract stream (`Content-Type: application/vnd.vaultsim.stream.v1`) | docs/20 §12 (L1; own format, not a Vault endpoint) |
| `POST /api/{v}/vobjects/{obj}` | Bulk upsert of object records: `{"records": [{"idParam": ..., fields}]}`, ≤ 500 records / 50 MB, headers `X-VaultAPI-ClientID`, `X-VaultAPI-MigrationMode`, `X-VaultAPI-NoTriggers`; response `data.results` in input order (`SUCCESS`/`created__sys`, `SUCCESS`/`updated__sys`, `WARNING` unchanged, `FAILURE` rejected); burst headers | docs/09 §7.1–§7.2 (A4, A5, B1–B3, F4, G1); `vault_objects.rs` |
| `GET /api/{v}/vobjects/{obj}` | Read back the object's records (`?idParam=` filters) | docs/09 §7.1 (`GET /vobjects/{obj}`) |
| `POST /api/{v}/clinicaldata/subjects` | Create subjects (1–100); creates the first event group and event, not their dates | docs/23 §5.2, §10 (S1); body = `Call::CreateSubjects::to_json` in `edc_api.rs` |
| `POST /api/{v}/clinicaldata/events/dates` | Set event dates (1–100), `YYYY-MM-DD` with `UN` parts | docs/23 §5.2, §10 (S1); `Call::SetEventDates::to_json` |
| `POST /api/{v}/clinicaldata/events/did-not-occur` | Mark events did-not-occur (1–100), optional `reason` | docs/23 §5.2, §10 (S1); `Call::MarkDidNotOccur::to_json` |
| `POST /api/{v}/clinicaldata/forms/data` | Set form data (1–25 forms × 1–100 items), `WireValue` JSON including `{"value","unit"}` and `change_reason`; `externally_owned` accepted | docs/23 §5.2, §10 (S1); `Call::SetFormData::to_json` |
| `POST /api/{v}/clinicaldata/forms/submit` | Submit one form (FormKey); sets `submitted` and runs rules R01–R06 on that form | docs/23 §5.2 (S1: "equivalent to Complete; runs the study rules"); `Call::SubmitForm::to_json` |
| `GET /api/{v}/clinicaldata/jobs/{jobId}` (and `GET /api/{v}/jobs/{jobId}`) | Job status; every mutating call is synchronous and leaves a `COMPLETED` job | docs/23 §5.2, §10 (job status, 1 call per 10 s; S1) |

Base public references: Clinical Data API 26.1 <https://developer-cdms.veevavault.com/api/26.1> (S1),
platform API <https://general.veevavault.dev/vault-api/api-reference/> and the `/vobjects` page
`…/25.3/vault-objects/create-upsert-object-records/`.

### Documented choices of the double (⚠️ not vendor statements)

- **Clinical Data API paths and the job endpoints are chosen for the test double** (`/api/{v}/clinicaldata/…`,
  `/clinicaldata/jobs/{id}`). `docs/23` and `docs/09` record the call shapes and limits of S1 but not the
  exact path strings; the JSON bodies and limits are exactly those of `edc_api.rs`.
- Every mutating call advances vaultsim's logical clock once and records a job in memory (not
  persisted); responses carry `responseStatus`, `results`, `jobId`, `jobStatus` and the rate headers
  `X-VaultAPI-BurstLimit`, `X-VaultAPI-BurstLimitRemaining`, `X-VaultAPI-ResponseDelay`,
  `X-VaultAPI-ExecutionId`. Upsert statuses are `SUCCESS:CREATED`, `SUCCESS:UPDATED` and `FAILURE`
  (`map_upsert_response` in `edc_api.rs`); `SUCCESS:UPDATED` is returned for an existing form even
  when nothing changed (docs/23 §5.2).
- API-written casebook rows have `load_no = NULL` (they are not Migrator loads), `written_by = 'api'`
  and no provenance fields (the public API cannot carry original user/date, docs/23 §5.2).
  `externally_owned` is accepted and reported per result but has no column in the vaultsim schema.
- `set form data` addresses item group sequence 1 of each item group of the form (the FormKey of
  `edc_api.rs` has no item-group part); a `null`/other non-WireValue fails the form; an empty string
  clears the stored value. Failures are per form: nothing of the failed form is written. Rules on
  `submit form` use `run_rules(..., load_no=None, only_form_key=…)`, so a system query gets an id
  `SYS-API-<n>`.
- `/vobjects` creates table `vobject_record` **lazily** on its first write, so a vault that never
  uses the secondary sink keeps its `docs/25` §2.8 schema and canonical dump. Duplicate `idParam` in
  one batch fails the whole batch (400); no schema validation is applied to fields; the upsert is
  idempotent by `(object, id_param)`; `WARNING` is returned when the stored fields are identical
  (mapped to `unchanged` by `vault_objects.rs`). Vault audit rows get `object_level = 'vobject'`.
- VQL supported subset: `SELECT <fields|*> FROM <object> [WHERE <field> CONTAINS ('a','b') |
  <field> <op> <literal> AND …] [ORDER BY <field> [ASC|DESC]] [PAGESIZE n]`. Objects `item`
  (alias `casebook_item`), `form`, `event`, `subject`, plus any `/vobjects` object name (fields from
  `vobject_record`, with `id`/`id_param`). `IN` relationship subqueries, `OR` and arithmetic
  expressions are not supported (400 `INVALID_QUERY`). `PAGESIZE` defaults to 1,000, `PAGESIZE 0`
  returns the count in `responseDetails.total`, `next_page` is a stateless base64 cursor over the
  same query (readback should resume from the last key as H-216 says). Sessions and jobs live in
  memory; session inactivity/hard-cap expiry is not simulated. Unauthenticated or unknown-session
  calls return 401 `INVALID_SESSION_ID`.

## Determinism

vaultsim uses a logical clock (`meta.clock`, starting at the vault's `generated_at`,
`2026-01-01T00:00:00Z`) that advances one minute per step, never the wall clock: the same package
loaded into the same vault gives the same database (tested).

## `vault.db` schema additions to docs/25 §2.8

`load_no` on hierarchy rows, attributes and queries (NULL = entered in the target);
`attribute.object_key`; `vault_audit.object_level`; `load_log.started/finished/rules/inject_sha256`;
table `load_report` (listings per load); `meta.cde_json` (the design, so `load-package` needs no
`--design`) and `meta.clock`.
