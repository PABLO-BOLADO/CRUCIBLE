# CHECKPOINT 6 - Phase 6

> **Phase 6 of `docs/15` section 2 is complete.** It asks for the full
> `verifier-py` with its seventeen operations and its own age decryptor, and
> for the **Excel** and **SQL-over-ODBC** sources. All of it is implemented,
> tested and committed.

## 1. What was built

| Milestone | Commit | What it is |
| --- | --- | --- |
| 6a | this commit | The fourteen remaining operations of docs/21 in `verifier-py`: `trim`, `parse_timestamp`, `normalize_case`, `map_enum`, `null_map`, `regex_extract`, `split`, `concat`, `normalize_unit`, `to_json`, `coalesce`, `constant`, `resolve_ref` and `explode`, with the rulepack's sentinel lists, unit conversions and enum tables. D-137. |
| 6b | this commit | `verifier-py/crucible_verifier/age.py`: an age v1 decryptor in pure Python (X25519, ChaCha20-Poly1305, HKDF-SHA256, HMAC-SHA256, scrypt, Bech32), reading files written by the reference `age` crate of the engine. D-139. |
| 6c | this commit | `crucible-pipeline/src/source/excel.rs`: the Excel source of docs/04 section 1.0.1, read with `calamine` 0.40. D-147. |
| 6d | this commit | `crucible-pipeline/src/source/odbc.rs`: the SQL-over-ODBC source, read with `odbc-api` 30.1 (`prompt` disabled: it would pull `winit` and `tokio`). D-148, D-149, D-150. |
| 6e | this commit | The source type table gains the two connectors (`excel`, `odbc`) with 19 entries and 26 vectors; `tests/vectors/source_types.jsonl` is now **generated** and the table is pinned per connector. D-151. |

## 2. What the verifier now reproduces

| File | Vectors | Result |
| --- | --- | --- |
| `canonical.jsonl` | 24 | green |
| `digest.jsonl` | 24 | green |
| `keymap.jsonl` | 9 | green |
| `merkle.jsonl` | 7 | green |
| `regex.jsonl` | 35 | green |
| `ops.jsonl` | **193 of 193** | green |
| `age.jsonl` | 7 (written by the reference `age` crate) | green |
| `source_types.jsonl` | 51 (generated) | green |

`cargo xtask ci` step 4 runs the vectors and the five tests of
`test_113_verifier_lineage.rs` with the same interpreter; the gate is green.

The operations were ported with their exact semantics, not approximately: the
reason codes (`TYPE_MISMATCH`, `PLAN_INADEQUATE`, `OUT_OF_RANGE`,
`LENGTH_EXCEEDED`, `AMBIGUOUS_FORMAT`, `KEY_CONFLICT`, `ORPHAN_REFERENCE`,
`REQUIRED_MISSING`, `PICKLIST_VALUE_ABSENT`, `CODELIST_CODE_UNKNOWN`), the
`NULL`/`EMPTY`/`WHITESPACE`/`SENTINEL` classification, the exact decimal
arithmetic of docs/21 section 0.5 and the `HALF_EVEN`/`HALF_UP` rounding.

## 3. The Excel and ODBC sources

### Excel (D-147)

`ExcelSource::open_declared(path, &SourceDecl)` reads the sheet and the range
the declaration names (`Hoja1!A1:AZ*`), with `calamine`. What the tests pin,
against a workbook **built byte by byte in the test** (a stored ZIP, so that no
writer crate enters the graph):

* every number, dates included, arrives as the binary64 Excel stores
  (`RAW_FLOAT`, rule 4) and the declared date system is recorded, never
  applied;
* an empty cell is `RAW_NULL`, a text of length 0 is a text, a boolean is
  `RAW_BOOL`, an ISO-8601 date cell is `RAW_TEXT`, and an error cell is
  `RAW_ERROR` with its literal (rule 6);
* the physical position of a row is its address range, `Hoja1!A2:F2`;
* a declaration that is not `utf-8`, a sheet that is not in the workbook, a
  header that is not a text and a range without a data row are refused.

### SQL over ODBC (D-148, D-149, D-150)

`odbc::describe` and `odbc::stream` read the statement the declaration names.
The pure parts are unit-tested: the isolation statement of each dialect, the
buffer plan of every SQL type, and the exact decimal (which never truncates and
never guesses). The **end-to-end read** runs against the 64-bit Microsoft
Access Text Driver, which needs no server:

```text
cargo test -p crucible-pipeline --lib source::odbc -- --ignored
```

It passes here and pins `RAW_INT`, `RAW_TEXT`, `RAW_FLOAT`, `RAW_BOOL` and
`RAW_DECIMAL` **at the scale the column declares** (`1234` in a `Currency`
column arrives as `12_340_000` at scale 4), plus the recorded driver and the
reported `single_transaction = false` of a driver that cannot open a
transaction. It is `#[ignore]`d and **not** part of `cargo xtask ci`: docs/14
section 7 says the ODBC drivers are an external dependency that can block.

**What is not covered:** a real SQL Server, Oracle, PostgreSQL or MySQL server
does not exist on this machine, so those drivers were never exercised; the
connector is the same code path, and the type mapping is the ODBC one, common
to every dialect.

### The age decryptor: interoperability with the reference crate

The engine writes age with the **reference `age` crate**
(`crucible-core/src/age.rs`: identity, recipient, one stream per Parquet row
group with its sidecar index, H-200), and `verifier-py/crucible_verifier/age.py`
reads an age v1 file in pure Python: the header and its stanzas, the X25519 and
scrypt recipients, the header MAC and the STREAM payload, one 64 KiB chunk at a
time, **to memory** (docs/14 section 4.2).

**What the seven vectors prove:** `tests/vectors/age.jsonl` is written by the
engine (`cargo run -p crucible-core --example emit_age_vectors`) and read by
`verifier-py`, so they are **interoperability with the reference
implementation**: four payload sizes (including exactly one chunk and two
chunks) and the refusal of a tampered header, a tampered payload and a wrong
identity.

**What they do not prove:** `verifier-py`'s own encryptor (CRUCIBLE never
writes age from Python) and its **scrypt** path, for which no reference file is
pinned (`IMPLEMENTATION_NOTES.md` D-139).

## 4. What remains, in order

1. The vendored Unicode tables of the declared version (docs/02 A.5b), which
   only a real evidence package needs.
2. Phases 7 to 12.
