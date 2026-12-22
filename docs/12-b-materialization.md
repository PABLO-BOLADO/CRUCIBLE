# 12 — Queryable B (D-2)

> **Origin of this document.** The original brief described B as *"a database B put in the same format as
> the vault"*. The plan had turned it into immutable Parquet files + manifests. An auditor who wanted
> `SELECT * FROM <table>` with an SQL client could not do it. This document closes deviation D-2.
>
> **Round 5 (H-222, H-225).** The primary target is now Vault EDC casebook data (`docs/23`), so the
> materialized B takes the **casebook shape**: one table per **form definition**, each row placed by its
> structural key (§3). The object shape stays for `sink_vault_objects` and the generic sinks (§3.2). The
> examples use the reference study XP-301 (`docs/10` §0.3), which replaces the retired reference case of
> rounds 1–4 (H-222).

---

## 1. The fundamental distinction

> **Canonical B = immutable artifacts (Parquet + manifests).**
> **Materialized B = a queryable, read-only, regenerable SQL view.**

The canonical artifacts are **the truth**. The materialized database is a **projection** that can be
thrown away and regenerated at any time. This is what gives the best of both worlds:

- integrity and determinism (artifacts);
- ease of querying (SQL).

---

## 2. The command

The signatures below are the ones of the single CLI table in `docs/14` §1, which is authoritative; if they
ever differ, `docs/14` §1 wins (H-179).

```
crucible materialize --project <p> --run <id> --as sqlite [--tables VS,LB] [--no-shadow] [--out <name>]
crucible materialize --project <p> --run <id> --print-key <mat_id>
```

| Option | Effect |
| --- | --- |
| `--as sqlite` | Generates `materialized\<mat_id>.db` in the run folder (a single file, no server, encrypted with SQLCipher). It is the only format |
| `--tables VS,LB` | Only some tables: forms for the EDC sinks, objects otherwise |
| `--no-shadow` | Excludes the `__src_*` columns (included by default) |
| `--out <name>` | Changes only the file **name**. The folder is always the run's `materialized\`, under the data root |
| `--print-key <mat_id>` | Shows the key of that database (§5.4). Capability `MATERIALIZE_KEY` |

> **`--out` restricted to the data root (H-59).** Previously `--out <target>` accepted any path, including
> a OneDrive folder or a USB drive: a full copy of B with PHI outside the perimeter. Now a path with
> separators, a drive or `..` is rejected (exit code 1), and the final folder is checked as in GATE 0 #1
> (not synchronized, on the encrypted volume).

> **SQLite only in the MVP (H-36).** Materializing into PostgreSQL requires a server that **listens on a
> socket** and stores PHI outside the controlled volume, which clashes with GATE 0 #7 and with the egress
> attestation. It remains a later option, declared outside the egress perimeter and with explicitly
> accepted risk. There is no `--as postgres`.

---

## 3. What it contains

### 3.1 Casebook shape (EDC sinks, H-225)

One table per **form definition** of the study design (`cde.json`, `docs/20` §11.6) with the rows of **all**
its tranches. A row is one **item group instance**: the place given by its structural key, with one column
per item of that item group. XP-301, form `VS`:

```sql
CREATE TABLE "VS" (
  block_id         TEXT    NOT NULL,    -- "VS/b0" (blocks per source dataset, docs/02 §B.3)
  tranche          TEXT    NOT NULL,    -- "VS/VS/b0/T1"
  __src_object     TEXT    NOT NULL,    -- source dataset or union_tag
  __src_row        INTEGER NOT NULL,    -- row_ordinal in the extract (0-based)
  __src_idx        INTEGER NOT NULL,    -- explode index (0 if none)
  idempotency_key  TEXT    NOT NULL,    -- over the study and the structural key (docs/23 §2.1)
  -- structural key (docs/23 §2.1); form is the table itself
  site             TEXT    NOT NULL,    -- "014"
  subject          TEXT    NOT NULL,    -- "XP301-014-0237"
  event_group      TEXT    NOT NULL,    -- "WK08"
  event_group_seq  INTEGER NOT NULL,
  event            TEXT    NOT NULL,    -- "WK08"
  form_seq         INTEGER NOT NULL,
  item_group       TEXT    NOT NULL,    -- "VS"
  item_group_seq   INTEGER NOT NULL,    -- 1 when the item group does not repeat
  -- one column per item, in design order
  "VSTIM"                TEXT,          -- HH:mm (docs/23 §4.1)
  "VSORRES_WEIGHT"       TEXT,          -- canonical decimal as text
  "VSORRES_WEIGHT:unit"  TEXT,          -- unit code (docs/05 §1.6.3)
  ...
  "__src_F"              TEXT,          -- RAW value of column F of A (here VS.WEIGHT), in its comparison form (docs/20 §10.1)
  ...
  PRIMARY KEY (__src_object, __src_row, __src_idx),
  UNIQUE (site, subject, event_group, event_group_seq, event, form_seq, item_group, item_group_seq)
);
```

- **The key is still B's row identity** (`docs/02` §B.5), a pure function of the row of A. The structural
  key is a **unique** constraint: two B rows at the same place in the casebook would be a broken invariant,
  and the materialization fails rather than hide it.
- **Item columns** carry the values in the form the design accepts (`docs/23` §4): codelist **codes**,
  never labels; value and unit code as two columns; dates `yyyy-MM-dd` with `UN`; times `HH:mm`; checkbox
  `true`/`false`. They are written from INTERP in the `cast → text` form (`docs/21` §3).
- **A form fed by several sources** (`LB` from `LB` and `LBLOC` in XP-301) is one table; `__src_object` is
  the `union_tag` that tells them apart.
- **Events** go in a table `__events` (structural key down to the event, event date, did-not-occur flag and
  reason) and **casebooks** in `__casebooks` (site, subject, subject status), because the package sink writes
  them as their own file (`docs/23` §5.1).
- **A view `item_values`** unpivots every form table into one row per item value:
  `(site, subject, event_group, event_group_seq, event, form, form_seq, item_group, item_group_seq, item,
  value, __src_object, __src_row)`. It is the shape the value-level reconciliation compares against the
  readback (`docs/08` §10.2), so an auditor can repeat a comparison by hand.
- **Held rows** go in `<form>__held` with the hold and its reason (`HIERARCHY_INCOMPLETE` rows are not in B
  at all: they are T5 and live in the defect register until decided, `docs/03` §5.2).
- **Optional, when present in the run:** `__loss_register` (one row per entry of `crucible.loss_register.v1`,
  no values, `docs/20` §11.1) and `__readback_outcome` (one row per item value with its GATE 5.5 class:
  equal, migration difference, `RULE_EFFECT`, `DEST_REJECTED`, `HELD`; `docs/08` §10.3). Both are copies of
  signed artifacts and enter the logical hash like any table.
- A view `<form>__origin` computes the address in A of each item value from the plan (`docs/02` §B.9
  rule 3), as for objects.

### 3.2 Object shape (`sink_vault_objects` and the generic sinks)

One table per target object, with the same identity columns (`block_id`, `tranche`, `__src_*`), the
idempotency field, one column per target field and the shadow columns. There is no structural key; the
rest of this section applies unchanged.

### 3.3 Rules common to both shapes

- **One table per target form or object**, with `block_id` and `tranche` columns. (One table per block
  forced the auditor to `UNION` dozens of tables.)
- **The key is B's row identity** (`docs/02` §B.5), a pure function of the row of A. The previous version
  used a global `b_row` and a per-row `__src_addr` column, which could neither be computed in parallel nor
  tell the origin of each field (H-56, H-79). A field's address in A is derived from the plan
  (`docs/02` §B.9 rule 3); the database includes a view `<table>__origin` that computes it for `derived`
  fields.
- **Values:** written from the INTERP layer in the `cast → text` form (`docs/21` §3): date `YYYY-MM-DD`,
  instant ISO 8601 in UTC, canonical decimal as text, `LIST` as JSON. `NULL` is SQL `NULL` and `EMPTY` is
  `''`.
- **The shadow columns are present:** the auditor can see the original RAW next to the transformed value.
  A RAW with no comparison form (`RAW_FLOAT`, `RAW_BYTES`, `RAW_ERROR`) goes as hexadecimal with a type
  prefix.
- **Held rows** (`B/held/`) in a separate table `<table>__held` with disposition and reason.
- **Read only:** no write commands are exposed.

---

## 4. What an auditor can do with it

XP-301 examples (`docs/10` §0.3):

```sql
-- See the item group instance that comes from LBLOC!C9877 (row 9877, 1-based)
SELECT * FROM "LB" WHERE __src_object = 'LBLOC' AND __src_row = 9876;

-- Find a casebook value by its place in the casebook
SELECT "VSTIM", "VSORRES_WEIGHT", "VSORRES_WEIGHT:unit", "__src_F"
FROM "VS"
WHERE site = '014' AND subject = 'XP301-014-0237' AND event = 'WK08';

-- Pattern P-024: weights converted from pounds (original next to the result)
SELECT site, subject, event, "__src_F", "VSORRES_WEIGHT", "VSORRES_WEIGHT:unit"
FROM "VS"
WHERE site IN ('…') AND "VSORRES_WEIGHT:unit" = 'KG';

-- Search by idempotency key
SELECT * FROM "VS" WHERE idempotency_key = 'cr1-…';

-- Every value of one subject, in casebook order, as the reconciliation compares it
SELECT form, event, form_seq, item_group, item_group_seq, item, value
FROM item_values
WHERE subject = 'XP301-014-0237'
ORDER BY event_group, event_group_seq, event, form, form_seq, item_group, item_group_seq, item;

-- Repeat a GATE 5.5 outcome by hand: values that differ after the load
SELECT * FROM __readback_outcome WHERE outcome = 'migration_difference';

-- Check a block's count
SELECT COUNT(*) FROM "VS" WHERE block_id = 'VS/b0';  -- must match the manifests
```

> **This is B's "human" interface.** An auditor who does not want to learn the CLI can use an SQL client
> with SQLCipher support (§5.4).

---

## 5. Guarantees and caveats

### 5.1 What materialization guarantees

- **Reproducible in content:** `materialize` over the same artifacts produces the same **logical hash**
  (§5.3). The file is not byte-for-byte identical, and that is not promised.
- **Not a source of truth:** if the database and the artifacts disagree, **the artifact wins**.
- **Recorded:** event `MATERIALIZED` with `mat_id`, logical hash and list of included blocks.

### 5.2 What it does NOT guarantee

- **It is not transactional with the pipeline:** it is a snapshot at a point in time.
- **It does not replace the Parquet files:** deleting and regenerating it is normal and expected.
- **It cannot be used for writing:** if it is modified by hand, the logical hash stops matching and the
  database is discarded.

### 5.3 Logical hash (H-137)

> **Origin (H-137).** SQLCipher encrypts each page with a random salt and IV: the file hash changes on every
> materialization even if the content is the same. A `materialized_hash` over the file proved nothing.

`logical_hash = BLAKE3( JCS({table: table digest}) )`, with each table's digest computed over its rows **in
primary key order**, and each row as the sequence of `interp_encode` of its fields in the table's column
order (shadows with `raw_encode`). It does not depend on the page format, the SQLite version or the
encryption. `crucible materialize --verify <mat_id>` recomputes it.

### 5.4 Encryption, key and clients (H-137)

- **One key per materialization**, random, wrapped with the KEK in `keys\` (`docs/14` §4.3). It is no
  longer derived from the data key: revealing one database's key reveals nothing else.
- **Viewing the key is an audited act:** `--print-key` requires `MATERIALIZE_KEY` (Supervisor, Auditor),
  asks for re-authentication and records `MATERIALIZE_KEY_REVEALED`. The UI shows it in a window excluded
  from screen capture and does not copy it to the clipboard (`docs/14` §6).
- **Supported clients** (⚠️ unverified, tested in **Phase 10**, where materialization is built, H-211):
  `sqlcipher` (command line), DB Browser for SQLite in its SQLCipher edition, and DBeaver with an
  SQLCipher driver. **Excel cannot open it**: it does not read SQLCipher. The previous version cited it as
  a client; that was false.
- `PRAGMA key` is the first operation; `PRAGMA cipher_version` must answer (the library is SQLCipher), and after the close the file must not start with the plain SQLite header. (`cipher_status` named here before does not exist in SQLCipher; found when the feature was first built, 2026-12-17.)

### 5.5 It contains PHI

- Same encryption and retention rules as B (`docs/14` §4).
- It lives in the run's `materialized\`, under the data root (`docs/20` §8).
- At the end it is deleted together with its key by the purge (command form in `docs/14` §1), at the time
  set by the **single retention table** in `docs/14` §4.1 (H-179, H-205); this document does not restate
  it.

---

## 6. When to use it

| Case | Materialize? |
| --- | --- |
| An auditor wants to explore with SQL | **Yes** |
| GATE 5.5 verification | No: it reads the Parquet files directly. The `item_values` view and `__readback_outcome` let an auditor **repeat** a comparison, not make it |
| Capability required | `MATERIALIZE` (all roles, `docs/03` §12) |
| Compare two plans over the same data | **Yes**, very useful |
| Investigate a specific discrepancy | **Yes** |
| Review a study's casebook before sign-off 2 (one subject, one event) | **Yes**: the casebook shape (§3.1) is browsable by site, subject and event |
| Build the Migrator package | **No**: `sink_edc_migrator_package` writes it from the Parquet files (`docs/23` §5.1) |
| Load into the target | **No**: GATE 5 does that from the Parquet files |

---

## 7. Performance

- Materialization is **a single write pass** over the Parquet files (sequential read).
- At 10⁹ cells: ~15–30 min and ~20 GB of SQL database (more than Parquet, because SQL does not compress as
  well).
- A single study is far smaller. XP-301 has about 8 million item values (`docs/10` §0.3), so a full
  casebook-shape materialization is a matter of minutes; the `item_values` view is computed on query and
  takes no space. These are estimates; Phase 10 measures them.
- **It is not materialized by default:** only on request.

---

## 8. Why this is not "another source of truth"

| Risk | Mitigation |
| --- | --- |
| Divergence between database and artifacts | The logical hash (§5.3) is recomputed against the artifacts; if it does not match, it is regenerated |
| Someone edits the database | Per-table digest inside the logical hash; an edit is detected and the database is discarded |
| The database is used to load | GATE 5 and `package.write` read only from the Parquet files, never from the materialization |
| PHI in a forgotten "temporary" database | It can only live under the data root (§2); the purge includes it; it is encrypted like B |
