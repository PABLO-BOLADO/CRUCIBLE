# Validation listings and custom SQL reviews

This directory contains a small, self-contained validation kit for a CRUCIBLE
migration run.  It reads a legacy source package (SAS XPORT v5 files, CSV
queries/attributes and ODM XML), a closed-run host workspace (destination
`vault.db`, close act, loss register and run decisions) and the destination
extract, and materialises a single SQLite **review database** in which source,
destination and run artefacts sit side by side.  Plain SQL queries then act as
validation scripts / custom listings, each producing a CSV and a summary.

Everything is standard-library Python and standard SQLite SQL; no external
packages are required to build the database or run listings.  `pytest` is only
needed for the test module.

## How to run

Three commands (from this directory):

```bash
python build_review_db.py --source <package_dir> --run-root <workspace_dir> --project <project_id> --out <review.db>
python run_listings.py --db <review.db> --sql sql --out <output_dir>
python -m pytest test_listings.py --basetemp <temp_dir>
```

`--run-root` may point to the host workspace root (holding `target/vault.db`
and `projects/<project>/...`), to the project directory, or to a specific
`runs/run_*` directory; the layout is discovered from it.  The close act's
first/last closed run with `decisions.json` is used.

Useful options:

* `run_listings.py --fail-on WARNING` also exits 1 when a `WARNING` listing with
  `expect: empty` returns rows (`--fail-on INFO`, `--fail-on NONE` are also
  accepted; the default is `ERROR`).
* `build_review_db.py` exits non-zero if an XPT file cannot be parsed or its
  row count differs from `package.json`.

Tests read `B_poor` by default; override the locations with `LISTINGS_SOURCE`,
`LISTINGS_RUN_ROOT` and `LISTINGS_PROJECT` environment variables when needed.

## Review database layout

`build_review_db.py` writes the following tables (insertion order is fixed and
no timestamp or random value is stored; the same inputs produce the same
logical database, and in practice the same SQLite bytes):

* `src_<DATASET>` - one table per XPT dataset, all XPT columns as `TEXT` plus
  `xpt_row` (`INTEGER`, 1-based).  Character cells are stripped of trailing
  XPT padding and decoded with `latin-1`; numeric cells are IBM hexadecimal
  floats converted exactly to `Decimal` and rendered with up to 15 significant
  digits; SAS missing numerics are `NULL`.
* `src_encoding_issues` - character cells whose raw XPT bytes are not valid
  UTF-8 (`raw_bytes_hex`, `latin1_value`).
* `src_queries`, `src_attributes` - the CSV files as delivered, one row per
  CSV row (`csv_row` is the 1-based CSV line number after the header).
* `src_columns` - `package.json` columns: dataset, `"column"`, item_oid, label,
  role.
* `src_odm_items` - one row per ODM `ItemData` element in document order
  (`seq`, hierarchy keys, `record_id`, transaction type, `value`, `value_latin1`,
  `audit_records`).  `value_latin1` re-encodes the ODM string the way the XPT
  latin-1 reader represents valid UTF-8 bytes, so it can be compared in SQL.
* `dst_<table>` - copies of the destination application tables from `vault.db`:
  `site`, `subject`, `event_group`, `event`, `form`, `item_group`, `item`,
  `attribute`, `query`, `query_message`, `vault_audit`, `load_log`,
  `load_report`, `design_changes`.  The engine-internal `meta` table is
  intentionally not copied.
* `act_final_row_status` - close act `final_row_status` flattened to mapping,
  source/target dataset, status, rows; `act_row_outcomes` - close act
  `row_outcomes`.
* `run_decisions` - run `decisions.json` flattened one row per decision entry
  (section, seq, common keys, canonical JSON payload); scalar `query_status_map`
  entries are expanded to rows.
* `loss_register` - archive `loss_register.json` entries flattened, plus the
  canonical payload JSON; totals are in `review_meta`.
* `review_meta` - schema version, project, run id, profile, row counts.

The XPT reader lives in `xpt.py` and is independent of the CRUCIBLE test-data
writers and engine (`python xpt.py file.xpt` prints a short summary).

## Listing conventions

Every `.sql` file has a fixed comment header and exactly one SQLite `SELECT`
statement (a `WITH ... SELECT` counts as one statement):

```sql
-- id: S01
-- title: ...
-- purpose: ...
-- severity: ERROR|WARNING|INFO
-- expect: empty|rows
```

* `expect: empty` means any returned row is a finding: status `PASS` when 0
  rows, `FINDING` otherwise.
* `expect: rows` is an inventory/report expected to return rows: status `INFO`
  when it returns rows, `FINDING` if it unexpectedly returns none.
* Exit code: 0 unless an `expect: empty` listing at or above the failure
  threshold returned rows; default threshold `ERROR`; use `--fail-on WARNING`
  to include warnings.  `run_listings.py` writes `<id>.csv` (UTF-8, header row),
  `SUMMARY.md` and `summary.json` (no timestamps, deterministic bytes).

## Listings in this package

The `rows on B_poor` column is the result of running this package against the
companion B_poor example run; it is illustrative, not part of the listing
headers.

| id | title | severity | expect | rows on B_poor |
| --- | --- | --- | --- | ---: |
| R01 | Source dataset row counts vs close act final row status | ERROR | empty | 0 |
| R02 | Close act loaded rows vs destination loaded records | ERROR | empty | 0 |
| R03 | Close act row outcomes vs final row status aggregation | ERROR | empty | 0 |
| R04 | Subject counts per site: source DM vs migrated destination | WARNING | empty | 1 |
| R05 | Source DM subjects with no migrated destination form | INFO | rows | 2 |
| R06 | Destination migrated subjects absent from source DM | ERROR | empty | 0 |
| R07 | Source SV visits of migrated subjects absent from destination events | ERROR | empty | 0 |
| R08 | Destination scheduled events absent from source SV | ERROR | empty | 0 |
| R09 | Source form row counts vs destination forms adjusted for close act unloaded rows | ERROR | empty | 0 |
| R10 | Source form records absent from destination loaded forms | INFO | rows | 43 |
| R11 | Destination migrated forms not traceable to a source record | ERROR | empty | 0 |
| R12 | Source query threads not migrated to destination | INFO | rows | 13 |
| R13 | Destination migrated queries not traceable to a source thread | ERROR | empty | 0 |
| R14 | Source query latest status differs from destination migrated status | ERROR | empty | 0 |
| R15 | Source attributes vs destination loaded attributes | ERROR | empty | 0 |
| R16 | Value-by-value comparison of direct-mapped items | ERROR | empty | 0 |
| S01 | Duplicate source record key (RECORDID) | ERROR | empty | 2 |
| S02 | Duplicate lab test within the same subject visit (LB) | ERROR | empty | 6 |
| S03 | Subject referenced outside DM but absent from DM | ERROR | empty | 2 |
| S04 | Form data without a visit code | ERROR | empty | 2 |
| S05 | Form data referencing a visit absent from SV | ERROR | empty | 3 |
| S06 | Scheduled visit code outside the protocol schedule (SV) | WARNING | empty | 4 |
| S07 | SV visit with no clinical data | WARNING | empty | 0 |
| S08 | Partial dates in source date fields | WARNING | empty | 16 |
| S09 | Impossible calendar date | ERROR | empty | 2 |
| S10 | Ambiguous numeric date (DD/MM vs MM/DD) in LBLOC | WARNING | empty | 14 |
| S11 | Non-numeric value in a numeric vital-sign result | ERROR | empty | 3 |
| S12 | Temperature value with more than one decimal place | WARNING | empty | 2 |
| S13 | Physiological range outlier in vital signs | ERROR | empty | 5 |
| S14 | Non-metric weight or height unit (LB / IN) | WARNING | empty | 161 |
| S15 | Coded value outside the visible code list | ERROR | empty | 4 |
| S16 | Display label used instead of a code | WARNING | empty | 28 |
| S17 | Unit not in the allowed protocol unit list | ERROR | empty | 2 |
| S18 | Sentinel or non-result token in a lab result | ERROR | empty | 5 |
| S19 | AETERM continuation exceeds the 200-character field width | ERROR | empty | 2 |
| S20 | Test canary token in free text | ERROR | empty | 3 |
| S21 | Invalid UTF-8 byte sequence in XPT character data | ERROR | empty | 4 |
| S22 | Typographic dash or minus character in free text | WARNING | empty | 8 |
| S23 | Blank value in a required CRF field | ERROR | empty | 5 |
| S24 | Systolic blood pressure not greater than diastolic | ERROR | empty | 3 |
| S25 | Age inconsistent with birth date and consent date | ERROR | empty | 3 |
| S26 | AE or CM end date before start date | ERROR | empty | 0 |
| S27 | Result recorded without its unit | WARNING | empty | 0 |
| S28 | Legacy query thread does not start with OPEN | WARNING | empty | 1 |
| S29 | Legacy query thread with DELETED status | WARNING | empty | 2 |
| S30 | Legacy query message longer than 255 characters | WARNING | empty | 2 |
| S31 | Legacy query at FORM or SUBJECT level | WARNING | empty | 7 |
| S32 | Legacy query thread with consecutive ANSWERED messages | WARNING | empty | 1 |
| S33 | Open legacy queries (latest message OPEN) | INFO | rows | 24 |
| S34 | Attribute references a form absent from source data | WARNING | empty | 2 |
| S35 | ODM latest transaction value differs from XPT value | ERROR | empty | 4 |
| S36 | ODM ItemData without an AuditRecord | WARNING | empty | 3 |
| V01 | Referential orphans in the destination hierarchy | ERROR | empty | 0 |
| V02 | did_not_occur event with data or inconsistent attributes | ERROR | empty | 0 |
| V03 | Duplicate destination records or source identifiers | ERROR | empty | 0 |
| V04 | Destination load report rejection rows | ERROR | empty | 0 |
| V05 | Destination query status inconsistent with its message thread | ERROR | empty | 0 |
| V06 | Migrated destination items with incomplete source provenance | WARNING | empty | 83474 |
| V07 | Destination audit trail summary by action | INFO | rows | 12 |
| V08 | Destination empty containers | WARNING | empty | 0 |

Notes on B_poor results:

* `R04` returns one finding: site 001 has 18 source DM subjects and 16 migrated
  destination subjects.  The difference of 2 is real and expected: subjects
  `XP301-001-9001` and `XP301-001-9002` are the two `DEST_COLLISION` subjects
  of `DM->DM` ARCHIVED_ONLY (sponsor decision SPN-03); the close act's
  `DM->DM` rows are LOADED_CREATED 48 + ARCHIVED_ONLY 2 = 50 source DM rows.
  `R05` lists these two subjects; `R06` is empty.
* `R12` lists 13 source query threads not migrated to destination (form/subject
  level, deleted status, first message not OPEN, message longer than 255
  characters, repeated ANSWERED); destination has 107 migrated queries plus 4
  site/system queries.  Two source legacy queries with long `LEGACY-QUERY-...`
  ids are migrated under hashed `QH-...` ids and are reconciled by first-message
  content, so `R13` and `R14` pass.
* `R10` lists 43 source form records absent from destination loaded forms
  (AE 4, CM 13, DM 2, SC 2, VS 22), matching close-act ARCHIVED_ONLY.  The two
  `VS->VS` NOT_SENT duplicate rows share the loaded record id, so they appear
  in `R01`/`R02`/`R09` counts rather than in `R10`.
* `V06` returns 83,474 rows on B_poor: 82,962 LB/LBLOC item rows have
  `source_system` populated but no per-item `source_id`, and 512 VS items
  written by rule R02 have no source provenance (`source_system` and
  `source_id` both null).  This is a provenance-gap report, not a load-count
  mismatch.
* `S17` checks units against the protocol unit list: `K` temperature units are
  flagged; `mmol/L` in LBLOC is an accepted label of the template's
  `lb_unit_to_code` mapping (design change DC-B_poor-03 extends the codelist
  with `MMOL_L`), so it is not flagged as unknown.
* `S08` returns 16 partial dates: 6 in AE, 8 in CM and 2 in DM (including the
  two DM.RFICDAT values `UN MAR 2025`).  `S35` compares the latest ODM
  transaction per record/item with the XPT value and excludes cells with
  invalid UTF-8 bytes (reported by `S21`); AE `AETERM` is compared as
  `AETERM || AETERM2`.

## How to add a listing

1. Copy an existing file in `sql/` as `sql/<prefix><NN>.sql` (`S`, `R` or `V`)
   and fill the five header lines.  The `id` must match the file name and be
   unique.
2. Write one SQLite `SELECT` (CTEs are fine) against the review database.
   Return columns that identify the record (site, subject, event, form, item,
   `xpt_row`, ...).  Do not use SQLite extensions such as `REGEXP` or JSON1
   functions; standard SQLite `GLOB`, `instr`, `char`, `CAST`, window functions
   remain within core SQLite.
3. Run `python run_listings.py --db ... --sql sql --out out` and
   `python -m pytest test_listings.py`.  The test checks headers, a single
   `SELECT`, id order and `EXPLAIN` against the review database.

## Honest limits

* Only the `generic_odm` source profile and the `generic_odm/cdash-core@3`
  template used by B_poor are assumed.  The listings reference the concrete
  dataset/column names of that profile (DM, SV, VS, LB, LBLOC, AE, CM, SC) and
  its visible code lists; another profile or template needs edited SQL and
  code lists.
* SQLite only.  The SQL is deliberately plain SQLite SQL; dialect differences
  (e.g. string concatenation, `GLOB`, `substr`) are not ported.
* XPT character values are decoded latin-1, as required for byte-faithful
  source review.  Valid UTF-8 multi-byte characters therefore appear as
  latin-1 mojibake in `src_*` tables (the raw bytes are recoverable by
  re-encoding to latin-1); invalid UTF-8 bytes are listed separately in
  `src_encoding_issues`.  The ODM comparison compensates with `value_latin1`.
* Reconciliation listings (`R*`) depend on the template mapping of B_poor:
  form-like datasets map one source row to one destination form, LB/LBLOC map
  to destination LB item groups split by `LBSRC` (`CENTRAL` for LB, `LOCAL` for
  LBLOC), SV visits map to events with non-scheduled visit codes assigned to
  `UNS` by the `assign_unscheduled` policy, and `LOGS` is a constant event for
  AE/CM.  If a template changes these rules, the affected `R*` SQL must change
  with it.
* Value-by-value comparison (`R16`) is deliberately limited to trim-only
  mappings with per-item provenance: `CM.CMINDC` and `LBLOC.LBORNRLO/HI`.
  Most template entries are transformed (dates, enums, units, concat), some
  cells are corrected by run decisions, LB rows have no per-item `source_id`,
  and ODM/engine decisions live in `run_decisions`; those comparisons are not
  forced into a generic equality test.
* `V06` returns one row per item, so on a large migration its CSV can be big;
  it is meant as a gap inventory to filter or aggregate downstream.
* The ODM reader expects the legacy ODM structure used by this package
  (`SubjectData/StudyEventData/FormData/ItemGroupData/ItemData` with
  `xcr:RecordID`).  It does not interpret signatures or audit history beyond
  counting `AuditRecord` children.
* The review database is a read-only snapshot for one closed run; rerunning
  `build_review_db.py` overwrites the output file.

## Reuse as dbt models

The files in `sql/` are plain `SELECT` statements (no SQLite-only procedural
code) and can be reused as dbt models with minimal changes: add dbt model
configuration/aliases, replace the header comments with model documentation
or schema entries, and point `src_*` / `dst_*` / `act_*` references at the
corresponding sources/refs.  This directory does not contain or require a dbt
project.
