# `crucible_testdata` — generator framework

Normative spec: `docs/25-test-datasets.md`. This package holds the shared building blocks and one
module per test set. **V_vault** and **A_control** are implemented; B_poor and C_massive are added as new
modules in `crucible_testdata/sets/` on top of the same API.

```text
gen/
  requirements.in            top-level dependencies (the lock is ../requirements.lock)
  ct.lock.json               pinned CDISC CT release (2026-09-25: url, file, sha256; file cached in gen/ct/)
  install_paths.py           writes a .pth so `python -m crucible_testdata` / `python -m vaultsim` work
  crucible_testdata/
    __init__.py              __version__ ("1.0.0", recorded in every MANIFEST.json)
    __main__.py              CLI (§7.4)
    paths.py                 TESTDATA_ROOT, set_dir(), ensure_vaultsim_importable()
    seeds.py                 Seeds / Stream: named sub-seed streams (§7.2)
    determinism.py           FIXED_TIME*, write_text/json/csv, jcs, sha256, SQLite canonical dump (§7.3)
    design.py                the XP-301 design as data + cde() builder (V_vault §2)
    ct.py                    CT release resolution (NCI codes; fails on unknown submission values)
    manifest.py              MANIFEST.json (§6.4) + compare_manifests()
    expected.py              EXPECTED.json scaffolding (§8.2): keys exclusion_register, modes.standalone/resident
    profiles.py              generic_odm source profile: the one closed TECHNICAL list (§6.2), used by every set
    writers/xpt.py           XPT v5 writer (pyreadstat + fixed header times) and reader
    writers/odm.py           streaming ODM 1.3.2 writer (AuditRecord, Signature, xcr extensions) + readers
    writers/csvs.py          legacy queries.csv / attributes.csv / package.json (§6.2)
    writers/inspect_db.py    inspect.db builder (§6.3)
    inject/                  random realistic defect injector and scorer (docs/25 §11):
                             catalogue.py (20 kinds, weights, expected codes), discover.py (metadata/XPT
                             candidate columns), package.py (XPT/ODM/CSV rewrite), engine.py (deterministic
                             plan + INJECTED.json), score.py (SCORE.json/SCORE.md from a run's artifacts)
    sets/__init__.py         set registry (SETS) — register new sets here
    sets/v_vault.py          V_vault (§2)
    sets/c_massive/          C_massive = XP-301 (§5): marginals.py (marginals.json, learn-marginals),
                             model.py (phase A: the study, exact figures), write.py (phase B: streamed XPT/ODM),
                             target.py (template + oracle + item-value count), terms_ae.txt, terms_cm.txt
    sets/r_rave/             R_rave (§5B, W3): synthetic ODM 1.3.2 with public mdsol: extensions,
                             citations.py (unverified element sources)
    sets/i_inform/           I_inform (§5C, W3): synthetic InForm-style ODM + CSV + data dictionary,
                             citations.py (unverified element sources)
```

## Running

```text
uv venv --python 3.12 testdata/.venv
uv pip install --link-mode=copy --python testdata/.venv/Scripts/python.exe --require-hashes -r testdata/requirements.lock
testdata/.venv/Scripts/python.exe testdata/gen/install_paths.py      # once per venv
python -m crucible_testdata V_vault       # one set (writes testdata/V_vault/)
CRUCIBLE_TESTDATA_OUT=<folder> python -m crucible_testdata V_vault   # writes <folder>/V_vault/ instead
python -m crucible_testdata all           # every registered set, then verify
python -m crucible_testdata verify        # regenerate into a temp folder, compare with MANIFEST.json
python -m crucible_testdata list
python -m crucible_testdata resident      # A -> B -> C into one copy of V_vault/vault.db (RESIDENT_EXPECTED.json)
python -m pytest                          # from testdata/ (pytest.ini sets pythonpath)
```

### Random realistic defects (injector)

A deterministic, Python-only defect injector for any `generic_odm` source package (A_control, B_poor,
C_massive, N_nhanes, or another `crucible-generic-odm-package`); R_rave/I_inform are vendor-like formats and
are refused. The catalogue, candidate discovery and expected outcomes are in `docs/25` §11.

```text
# inject (copies <set>/source to <out>/source and writes <out>/INJECTED.json)
python -m crucible_testdata.inject --set testdata/N_nhanes --seed 7 --rate 0.01 --out <out>
python -m crucible_testdata.inject --set <set> --seed 7 --rate 0.01 --kinds partial_date,unit_swap,exact_duplicate --out <out>
python -m crucible_testdata.inject --set <set> --seed 7 --rate 0.01 --weights unit_swap=2,whitespace=0.5 --out <out>

# score against the artifacts of an engine run (reads <run>/b/outcomes.json, b/events.json,
# report.json and the project's archive/loss_register.json; writes <out>/SCORE.json and SCORE.md)
python -m crucible_testdata.inject.score --injected <out>/INJECTED.json --run <run dir> [--source <out>/source]
```

Same `(set, seed, rate, kinds, weights)` gives byte-identical `<out>/source` and `INJECTED.json`.
`INJECTED.json` lists every cell defect with `dataset`, 1-based `xpt_row`, `column`, `site`, `subject`,
`raw_original`, `raw_injected`, `expected_reason_codes`, `expected_detection` and `expected_outcome`, plus
`candidate_columns`, `skipped_kinds` and `summary`. No cell receives two defects. Changed CRF cells get a
new last ODM `ItemData` transaction (`Update`, or `Remove`/`IsNull` when cleared); added rows increment
`package.json` `rows`. Tests: `testdata/tests/test_inject.py`.

(`--link-mode=copy` is needed when the folder is under OneDrive: hard links fail there.)

## Writing a new set module

```python
# crucible_testdata/sets/b_poor.py
SET_NAME = "B_poor"
REGENERATED_ONLY = ()                       # relative paths not committed (A_control, C_massive)

def build(out_root=None) -> dict:
    seeds = Seeds(SET_NAME)                 # master seed from seeds.MASTER_SEEDS
    root = set_dir(SET_NAME, out_root)      # testdata/B_poor or <out_root>/B_poor
    remove_tree(root); root.mkdir(parents=True, exist_ok=True)
    ...                                     # write files in canonical order
    write_json(root / "seed.json", seeds.seed_json())
    write_expected(root, expected)          # from what was built/injected, never from CRUCIBLE
    write_manifest(root, SET_NAME, seeds.master)   # always last
    return {"set": SET_NAME, ...}           # summary printed by the CLI
```

Then add `"B_poor": "crucible_testdata.sets.b_poor"` to `sets.SETS` (the order of `SETS` is the
order of `all`). `verify` works for any registered set that has a committed `MANIFEST.json`.

## API reference

### `seeds` (§7.2)

- `Seeds(set_name, master=None)` — master seed defaults to `MASTER_SEEDS[set_name]`
  (V_vault 2501, A_control 2502, B_poor 20250, C_massive 301301).
- `Seeds.stream(name) -> Stream` — seed = first 8 bytes (big-endian) of
  `SHA-256("<master>:<set>:<name>")`. Name streams by purpose (`"VS/values"`, `"casebooks/<subject>"`):
  adding a stream never shifts another.
- `Seeds.faker(name, locale="en_US")` — Faker seeded the same way (site names, filler only; no person names).
- `Seeds.seed_json()` — the content of `seed.json`.
- `Stream` methods: `random()`, `getrandbits(k)` (the stable primitives) and helpers built only on
  them: `below(n)`, `randint(a, b)`, `uniform(a, b)`, `chance(p)`, `choice(seq)`,
  `weighted_choice(items, weights)`, `shuffle(list)`, `sample(seq, k)`, `gauss(mu, sigma)`.
  **Do not call `stream.rng.randint/choice/gauss`** — their algorithms may change between CPython
  versions.

### `determinism` (§7.3)

- `FIXED_TIME`, `FIXED_TIME_ISO` (`2026-01-01T00:00:00Z`), `FIXED_TIME_SAS` (`01JAN26:00:00:00`).
- `write_text(path, str)` (UTF-8, no BOM, LF), `write_bytes(path, bytes)` (for deliberate defects
  such as BP-03), `write_json(path, obj)` (key order as given, 2-space indent, **floats refused**
  unless `allow_float=True`), `json_text(obj)`.
- `write_csv(path, header, rows) -> n` (RFC 4180 minimal quoting, LF, `None` → empty), `csv_text`,
  `count_csv_rows`.
- `jcs(obj) -> bytes` (RFC 8785 for integer-only documents), `jcs_sha256(obj)`,
  `sha256_bytes`, `sha256_file`.
- SQLite: `sqlite_connect_new(path)` (fixed page size, no WAL), `sqlite_finalize(con)` (commit +
  VACUUM + close), `sqlite_canonical_dump(path) -> bytes` (schema sorted; tables by name; rows by
  primary key, or by all columns when there is none; values as text, NULL explicit; one JSON array
  per line), `sqlite_dump_sha256(path)`.
- `remove_tree(path)`.

### `writers.xpt` (§6.2)

- `XptColumn(name, label="", type="char"|"num")`.
- `write_xpt(path, dataset, columns, rows, file_label="") -> n` — enforces v5 limits (names
  `[A-Z_][A-Z0-9_]{0,7}`, labels ≤ 40, char values ≤ 200 UTF-8 bytes; raises `XptLimitError`),
  writes via pyreadstat, overwrites every header date-time with `FIXED_TIME_SAS`, re-reads to check.
  Character values are written as UTF-8 bytes; `None` is blank / SAS missing. Zero-row datasets work.
  A long legacy name is the **label** (`XptColumn("ETHOTH", "ETHNIC_OTHER_TEXT")`).
- `read_xpt(path, raw=False) -> (meta, rows)` — in-house reader (single member); `raw=True`
  returns char cells as `bytes` (to inspect deliberate encoding defects). `xpt_row_count(path)`.
- Deliberate byte-level defects (BP-01 truncation, BP-03 cp1252 bytes, BP-37 one changed byte):
  write the clean file, then patch bytes with `write_bytes`. Keep a cp1252 patch the **same byte
  length** as the slot (`É`=1 byte in cp1252 vs 2 in UTF-8: pad with a space) or rewrite the
  record width.

### `writers.odm` (§6.2)

- `OdmWriter(path, file_oid, study_oid, mdv_oid, admin=AdminData(...))` as a context manager;
  nested context managers `subject(key, site_ref=, signature=, audit=, ext=)`,
  `event(oid, repeat_key)`, `form(oid, repeat_key, signature=)`,
  `item_group(oid, repeat_key, record_id=)`; then
  `item(oid, value, transaction_type, audit=AuditRecord(...), unit_ref=, ext=)`.
  `value=None` writes `IsNull="Yes"` (use with `Remove`).
- History = several `item()` calls for the same `ItemOID` in one item group, in time order
  (`Insert` then `Update`s). Every `AuditRecord` carries `UserRef`, `LocationRef`,
  `DateTimeStamp`, optional `ReasonForChange`, `SourceID` (= the XPT `RECORDID`).
- `AdminData(users=[User(oid, login_name, ...)], locations=[Location(oid, name)],
  signature_defs=[SignatureDef(oid, meaning, legal_reason)])`. Locations get the required
  `MetaDataVersionRef`.
- Extensions: namespace `urn:crucible:testdata:legacy`, prefix `xcr`. `record_id` writes
  `xcr:RecordID`; any `ext={"Name": "value"}` writes `xcr:Name` (sorted).
- `writer.counts` (`OdmCounts`: subjects, study_events, forms, item_groups, item_data,
  audit_records, signatures, by_transaction) feeds `EXPECTED.json`.
- Output is streamed (fixed 2-space indentation, LF, fixed attribute order): fine for C_massive.
- Readers: `iter_odm_item_data(path)`, `iter_odm_signatures(path)` (streaming `iterparse`).

### `writers.csvs` (§6.2)

- `QueryMessage(QUERYID, SITEID, SUBJID, EVENTOID, EVENTSEQ, FORMOID, FORMSEQ, IGOID, IGSEQ, ITEMOID,
  LEVEL, MSGSEQ, STATUS, MSGTEXT, USER, DATETIME_LOCAL, TZ)` → `write_queries_csv(path, msgs,
  check=True)`. `check=False` lets a generator write invalid rows on purpose (BP-28).
- `LegacyAttribute(SITEID, SUBJID, EVENTOID, EVENTSEQ, FORMOID, FORMSEQ, IGOID, IGSEQ, ITEMOID, LEVEL,
  ATTRIBUTE, VALUE, REASON, USER, DATETIME_LOCAL)` → `write_attributes_csv`. Key columns below the
  level are empty. (`LEVEL` is an addition to the §6.2 list, for readability.)
- `query_sort_key`, `attribute_sort_key` give the canonical row order.
- `write_package_json(path, study, source_system, datasets=[...])` — CRUCIBLE's own
  `package.json` (`format: crucible-generic-odm-package`); each dataset lists its file, kind
  (`crf` / `lab_transfer`), rows, whether it is in the ODM, and the XPT-name ↔ ItemOID map.

### `writers.inspect_db` (§6.3)

`build_inspect_db(source_dir, out_path, extra_tables={"defects": (cols, rows)}) -> counts`: one
table per XPT (text columns + `xpt_row`, 1-based), `odm_itemdata`, `odm_audit`, `odm_signature`,
`queries`, `attributes`, plus the extra tables. Written once with VACUUM.

### `manifest` (§6.4)

`write_manifest(set_root, set_name, seed, upstream=None, rows=None, exclude=())` — lists every file
except `MANIFEST.json`, path-sorted; `sha256` for files, `sha256_canonical_dump` for `*.db`;
`rows` for `.xpt`/`.csv` (override per path with `rows=`). `generator.lock_sha256` is the hash of
`requirements.lock`, so upgrading a dependency changes every manifest (a reviewed change, §7.1).
`compare_manifests(expected, actual) -> [differences]`.

### `expected` (§8.2)

`new_expected(set_name, design_sha256)` returns the §8.2 skeleton; helpers `pair_entry`,
`profile_counts`, `final_row_status_counts`, `cell(dataset, xpt_row, column)`, `defect_entry`,
`write_expected(root, obj)`. Cells use the generator's coordinates (`xpt_row` is 1-based).

### `design` (V_vault §2)

Constants every set maps onto: `STUDY`, `CASEBOOK_VERSION`, `SCHEDULE`, `SCHEDULED_EVENTS`,
`FORMS` (`ItemDef` per item), `items_of(form)`, `item_def(form, item)`, `CODELISTS`,
`codelist_codes(name)`, `codelist_label(name, code)`, `UNIT_CODELISTS`, `RULES`, `site_plan()`
(48 sites, fixed country/tz), `CENTRAL_LAB_TESTS` (18 tests with unit, normal range and generation
parameters), `VITALS`, `site_users(site)`, `DM_REVIEWER`, `CRA_MONITOR`, `cde()`.
The set's `sites.csv` (with Faker names) is in `testdata/V_vault/sites.csv`; read it rather than
regenerating names.

### `vaultsim` from a generator

`paths.ensure_vaultsim_importable()` then `from vaultsim import db, template, loader`.
`vaultsim.template.write_package(dir, design, forms=..., events=...)` writes an ideal CRUCIBLE
package in vaultsim's template schema (useful to compute expected readback);
`vaultsim.loader.load_package(db, pkg, rules=, inject=)` loads it. See `testdata/vaultsim/README.md`.

## C_massive notes

- `python -m crucible_testdata C_massive` writes `testdata/C_massive/` (≈ 20 min; `source/` and `inspect.db`
  are regenerated only, docs/25 §6.1). `CRUCIBLE_C_MASSIVE_NO_INSPECT=1` skips `inspect.db`.
- `crucible_testdata.sets.c_massive.plan()` runs phase A only (seconds) and returns `(seeds, plan)`;
  `model.lb_pair_rows(seeds, plan, i)` regenerates the 18 central-lab rows of occurred event `i`, and
  `target.package_rows(plan, seeds, subjects)` the ideal vaultsim package of any subjects (tests use it to load the
  6 rejected subjects with `inject/reject.json`).
- `python -m crucible_testdata learn-marginals` rebuilds `C_massive/marginals.json` from `A_control/inspect.db`
  (a reviewed change: regenerate C_massive afterwards). The committed file starts hand-set (`provenance`).
