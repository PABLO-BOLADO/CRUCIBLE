# 02 — Canonicalization (NORMATIVE SPECIFICATION)

> **This is the most important document of the project.**
> Without it, `verifier-py` cannot exist, two implementations cannot agree, and auditability is
> decorative. **It is the first thing written in Phase 0.**

It contains three specifications: the **two-layer canonical cell encoding** (G1), the **human-readable
A1-style cell address** (G10), and the **canonical JSON** of manifests.

> **Audit change (H-01, D15).** The earlier version had a single encoding that depended on the rulepack: a
> sentinel (`999`) or a whitespace-only text was encoded **without its value**. Since the digests of A are
> computed in GATE 1, **before** an approved rulepack exists, that was a contradiction, and also a lossy
> encoding (`999` and `9999` gave the same digest). Now there are **two layers**: RAW (lossless,
> independent of the rulepack) for A, and INTERP (interpreted) for B.

---

# PART A — Canonical cell encoding (G1)

## A.1 Why it exists

The whole verification system rests on digests: of cells, rows and columns. A digest is key + bytes. If
the bytes are not specified, two implementations that "do the same thing" produce different digests.

## A.2 Two layers, two different questions

| Layer | Question it answers | Where it is used | Depends on the rulepack? | Lossy? |
| --- | --- | --- | --- | --- |
| **RAW** (`raw_encode`) | *What exactly was in A?* | Extract, cell index, GATE 1 digests, B shadow columns, Auditor 1 (A side) | **No** | **No** |
| **INTERP** (`interp_encode`) | *What does this value mean in the destination?* | B fields, B digests, Auditor 2, GATE 4–5.5 | **Yes** (sentinels, formats) | Yes, **declared** by the plan |

**Rule (D15):** no digest of A depends on the rulepack, on the plan config or on the Unicode version.
Changing the rulepack **never** changes a digest of A; it only changes digests of B.

## A.3 RAW layer — lossless

```
RAW value  →  prefix (1 byte)  ‖  payload
```

| Byte | RAW type | Payload | Notes |
| --- | --- | --- | --- |
| `0x10` | **RAW_NULL** | none | The source engine returned NULL |
| `0x11` | **RAW_TEXT** | length u32 BE ‖ UTF-8 **as is** | No NFC, no trim. `""`, `"   "` and `"999"` are different texts |
| `0x12` | **RAW_INT** | i64 BE | Integers that fit in i64 |
| `0x13` | **RAW_DECIMAL** | scale u8 ‖ i128 BE | Scale **as declared by the source** (`7.20` ≠ `7.2`), 0–38 |
| `0x14` | **RAW_FLOAT** | IEEE-754 binary64 BE | Only to **capture** a source float without loss. Never a business value (D13) |
| `0x15` | **RAW_DATE** | days since 1970-01-01, i32 BE | Date typed in the source |
| `0x16` | **RAW_TIMESTAMP** | seconds since epoch i64 BE ‖ nanos u32 BE ‖ offset in minutes i16 BE | Offset `0x7FFF` = no zone (naive). Covers year 9999 (`9999-12-31` is a common sentinel; with nanos in i64 it overflowed) |
| `0x17` | **RAW_BOOL** | 1 B: `0x00` false / `0x01` true | Boolean typed in the source |
| `0x18` | **RAW_BYTES** | length u32 BE ‖ bytes | Binary, native UUID (16 B), or text that does not decode with the declared encoding |
| `0x19` | **RAW_ERROR** | code u16 BE ‖ length u32 BE ‖ bytes read | The engine could not read the value; whatever there is gets stored |
| `0x1A` | **RAW_TIME** | nanos since midnight u64 BE | Time without date |
| `0x1B` | **RAW_BIGDEC** | length u32 BE ‖ canonical ASCII (`-?digits(.digits)?`) | Decimals with more than 38 digits or with negative scale (PostgreSQL `numeric`, Oracle `NUMBER`) |

`RAW_ERROR` codes: `1` truncated · `2` driver conversion failed · `3` value out of the type's range · `4` I/O ·
`65535` other (with the driver's message in the bytes).

### A.3.1 RAW rules

1. **No normalization.** No NFC, no trim, no case folding. `"José"` in NFD and in NFC are different RAW
   values, because in A they **were** different.
2. **Text with length.** The length prefix makes concatenation unambiguous.
3. **Integers outside i64** (e.g. Oracle `NUMBER(38)`) → `RAW_DECIMAL` with scale 0.
4. **Excel dates** are captured as the serial number, **always `RAW_FLOAT`** (Excel stores every number as
   binary64), **not** as a date: converting them is interpretation (see `docs/04` §1.0.1 and `docs/21` §4).
4b. **Types with no representation of their own** (JSON, arrays, intervals, geometries): captured as
   `RAW_TEXT` with the textual representation the engine delivers, and the connector declares it in the
   extract manifest. `NaN` and infinities fit in `RAW_FLOAT` (their bits).
4c. **The source type → RAW type mapping is a fixed table per connector**, versioned and with vectors
   (`tests/vectors/source_types.jsonl`). Two connector versions with different tables produce different
   `extract_hash` values.
4d. **`byte_len`** in the cell index is the length of the **value payload**: the bytes of the text or the
   binary, or the fixed size of the type; it does not count the prefix or the length field.
4e. **SAS missing values (H-224).** In SAS datasets (XPT, `sas7bdat`) the ordinary numeric missing value
   `.` is `RAW_NULL`. The special missing values `._` and `.A`–`.Z` are captured as `RAW_TEXT` of their
   literal (`".A"`), so they are not lost and a rulepack may declare them as sentinels (`docs/13` §4).
   A blank SAS character value is `RAW_TEXT` of length 0, as in any source.
4f. **SAS dates, times and datetimes (H-224)** are captured as the stored number (`RAW_FLOAT`, or
   `RAW_INT` if the connector reads an integer without loss), **not** as a date, exactly like Excel
   serials (rule 4): the SAS display format is metadata and converting is interpretation
   (`docs/21` §4, §5; `docs/13` §3.3).
5. **The source encoding is declared** (D12). A text that does not decode with it is `RAW_BYTES`, and an
   `ENCODING_INVALID` defect is recorded.
6. **`RAW_ERROR` is a type, not an exception.** The cell exists with its address and is not omitted from
   the index.

## A.4 INTERP layer — the layer of B

```
B cell value  →  type_prefix (1 byte)  ‖  payload
```

| Byte | Type | Payload | Notes |
| --- | --- | --- | --- |
| `0x00` | **NULL** | none | Absence of data |
| `0x01` | **EMPTY** | none | Zero-length string |
| `0x02` | **WHITESPACE** | UTF-8 of the text | Whitespace only (`White_Space`, list in `docs/21` §0.3). **Carries its content**: `"  "` and `"    "` are different |
| `0x03` | **SENTINEL** | none | Value from the rulepack's **approved** sentinel list. **Intermediate type**: it exists between plan steps, never in a B file (rule 3b) |
| `0x04` | **TEXT** | UTF-8 **NFC**, no BOM | — |
| `0x05` | **INTEGER** | i64 **big-endian** (8 B) | — |
| `0x06` | **DECIMAL** | scale (1 B) ‖ i128 **big-endian** (16 B) | Scale 0–38, **that of the contract field** |
| `0x07` | **DATE** | days since 1970-01-01, i32 BE | No time zone |
| `0x08` | **INSTANT** | seconds since epoch i64 BE ‖ nanos u32 BE ‖ offset in minutes i16 BE | See rule 6 |
| `0x09` | **BOOLEAN** | 1 B: `0x00` false / `0x01` true | — |
| `0x0A` | **BINARY** | length u32 BE ‖ bytes | — |
| `0x0B` | **ERROR** | none | The transformation could not produce a value |
| `0x0C` | **LIST** | n u32 BE ‖ per element: length u32 BE ‖ UTF-8 NFC | Multi-value picklist. Elements **sorted by bytes, without duplicates**: the destination's order does not matter |
| `0x0D` | **REFERENCE** | three fields with u32 BE length: parent object ‖ lookup field ‖ `interp_encode` of the key | Output of `resolve_ref`. **Contains no destination id** (`docs/04` §2.7) |

### A.4.1 INTERP rules

1. **The type prefix is mandatory.** Without it, `NULL`, `""` and `0` collide and D11 cannot be verified.
2. **`NULL` and `EMPTY` have different digests** (D11).
3. **A sentinel carries no payload.** `999` and `9999`, if both are approved sentinels, mean the same.
   **The exact value is not lost**: it lives in the RAW layer and in the shadow column `__src_<col>`.
3b. **`SENTINEL` is an intermediate type (H-112).** `null_map` produces it and the following steps
   (`coalesce`, `concat`) may consume it, but **the final value of a B field is never `SENTINEL`**: the
   destination has no way to receive it (`docs/21` §2). That is why `null_map` converts to `NULL` by default
   (`docs/21` §8), and a plan whose last step can leave `SENTINEL` does not compile. A B file with byte
   `0x03` in a value column is invalid and the verifier rejects it. How many nulls of B came from a sentinel
   is counted from the shadow (level 7, `docs/04` §4.1).
   `EMPTY` can reach B, but only in fields with `distinguishes_empty = true` (`docs/21` §2).
4. **NFC is applied before hashing**, and its Unicode version is recorded in the manifest.
5. **Floats do not exist in this layer.** A `RAW_FLOAT` is converted to `DECIMAL` with the contract's scale
   (`HALF_EVEN` rounding, declared as a lossy op) or rejected (D13).
6. **DECIMAL and INSTANT are normalized** before encoding: DECIMAL to the scale of the destination field;
   INSTANT keeps its offset if the field declares `tz_semantics = Local`, and is moved to offset 0 if it
   declares `UTC`. The rule applied is recorded in the plan.
6b. **The destination field's type decides the numeric encoding**, not the value: a `Number` field without
   decimals → always INTEGER (`0x05`); a field with `decimal_scale` → always DECIMAL (`0x06`) with that
   scale. So the same value never has two encodings.
6c. **Vault EDC item types without an INTERP type of their own (H-226).** A `Date` item that allows
   unknown parts (`unknown_parts = true`, `docs/05` §1.6.2) is **always TEXT** in the partial-date grammar
   `YYYY-MM-DD` · `YYYY-MM-UN` · `YYYY-UN-UN` (`docs/21` §4.1), even when the date is complete; a `Date`
   item without it is always DATE. A `Time` item is always TEXT `HH:mm`. A `Codelist` item and the unit
   component of a `UnitCodelist` item are TEXT holding the **code**. A `Checkbox` is BOOLEAN. As in rule
   6b, the item's type decides the encoding, so one item never has two encodings. The full table is in
   `docs/05` §5.1.
7. **The digest is `BLAKE3_keyed(K, canonical_bytes)`** in both layers. Never plain (D6): a plain digest of
   a low-entropy field (`SEX ∈ {M, F, U}`) can be inverted by enumeration.

## A.5 Mapping RAW → `raw_kind` of the cell index

The cell index (`docs/04` §1.3) stores a **class** per cell, not the value. It is derived only from the RAW
layer, so it is also independent of the rulepack:

| `raw_kind` | Assigned when… |
| --- | --- |
| `NULL` | `RAW_NULL` |
| `EMPTY` | `RAW_TEXT` of length 0 |
| `WHITESPACE` | Non-empty `RAW_TEXT` made only of `White_Space` |
| `TEXT` | Any other `RAW_TEXT` |
| `NUMBER` | `RAW_INT`, `RAW_DECIMAL`, `RAW_BIGDEC`, `RAW_FLOAT` |
| `DATE` | `RAW_DATE`, `RAW_TIMESTAMP`, `RAW_TIME` |
| `BOOLEAN` | `RAW_BOOL` |
| `BINARY` | `RAW_BYTES` |
| `ERROR` | `RAW_ERROR` |

> **`SENTINEL` is no longer a `raw_kind`.** That `999` is a sentinel is an interpretation by the rulepack,
> not a fact about A. It is computed in GATE 2 (`docs/04` §2.4) and stored in the profile, not in the index.
>
> **`RAW_TIME` and `RAW_BIGDEC` (H-141).** The two RAW types added in the second round had no class:
> `RAW_TIME` goes to `DATE` (it is temporal data; the index does not distinguish date, instant and time)
> and `RAW_BIGDEC` goes to `NUMBER`. So there are still **9 classes**, those of `docs/03` §3.

## A.5b Unicode and NFC: the same version in every implementation

Recording the Unicode version is not enough: Rust and Python each ship their own.

- **The version is set by the crate**, not by the config: it is the version of the tables the engine
  embeds (that of the normalization crate pinned in `Cargo.lock`). Changing it means changing the engine
  version (`docs/14` §11).
- **The config only checks it.** `unicode_version` in the `[semantics]` section of `config/crucible.toml`
  declares the expected version; if it does not match the embedded one, GATE 0 does not start. Writing
  another version in the config does **not** change the tables. (The text used to say that the version "is
  set in the config" and that the engine "embeds those tables", as if the config could choose them, H-141.)
- The effective version is written to the extract manifest, and `verifier-py` uses **vendored tables of
  that version**; if it does not have them, it refuses to run. It never uses the interpreter's
  `unicodedata` without checking `unidata_version`.

## A.6 Derived digests

```
cell_digest(c)        = BLAKE3_keyed(K, encode(c))                      // encode = raw_ or interp_
row_digest(r)         = BLAKE3_keyed(K, n_cols(u32 BE) ‖ cell_digest(c1) ‖ … ‖ cell_digest(cn))
col_block_digest(j,b) = BLAKE3_keyed(K, n_rows(u64 BE) ‖ cell_digest(r1,j) ‖ … ‖ cell_digest(rn,j))
```

- Each digest has a **separate domain**: the key is derived with `derive_key("crucible raw v1", K)` or
  `derive_key("crucible interp v1", K)`. A RAW digest can never match an INTERP digest.
- **Column order:** the object's `col_ordinal`, not the name.
- **Row order:** ascending `row_ordinal`.
- Row and column×block digests **verify**; the cell digest is recomputed on demand when narrowing.

## A.7 Key custody

See the full key inventory in `docs/14` §4.3. Summary for `K`:

| Item | Where |
| --- | --- |
| Digest key (`K`, 32 B) | **One per project** (H-175). Generated when the project is created. Stored **wrapped** by a TPM-backed CNG key (non-exportable) |
| Unlocking | Only in the engine host process (`docs/01` §6, H-174) |
| Delivery to workers | None: workers are threads inside the host (H-210c), so `K` never leaves the process; never on a command line or in environment variables. In the MVP `K` is protected with DPAPI (`docs/15` §1) |
| Escrow | A copy of `K` wrapped with the escrow public key (age/X25519), kept off the machine. **Escrow is per project** (H-175). Without escrow, nobody could verify the data in 25 years |
| Rotation | **`K` cannot be rotated** (H-175): external ids derived from it already live in Vault |

> **The TPM key wraps K; it is not K.** That is why escrow is possible: what cannot be exported is the
> wrapping key, not K.

### A.7.1 Key domains (H-175)

> **Origin (H-175).** One K per installation would link pseudonyms across studies, block moving a project,
> and let one compromise hit everything. One K per run would break idempotency across runs, extract diffs
> and child reloads. One K per study only works if one study is one project.

| Key | Scope | Rule |
| --- | --- | --- |
| `K` | **Project** | One per project. Every digest key (`crucible raw v1`, `crucible interp v1`, `crucible keymap v1`) is derived from it, so digests and `key_hash` never link two projects |
| `K_idem` | **`idempotency_domain`** (study × target vault), recorded in `project.json` | Derived with `derive_key("crucible idempotency v1", …)` (`docs/04` §5.3). It belongs to the domain, not to the project: the first project of a domain creates it and puts it in escrow; a later project or wave of the **same** domain **imports it from escrow** instead of generating a new one. So a second wave or a re-done project upserts the same Vault records instead of duplicating them |
| age data key | **Project** | One per project, so `purge` can crypto-shred one project; escrowed with the project (`docs/14` §4) |

- **No rotation.** `K` and `K_idem` cannot be rotated: the idempotency keys they produce are already
  stored in Vault.
- **Compromise procedure.** What leaks is only the **linkability of pseudonyms** (digests, `key_hash`,
  idempotency keys); no value can be read back from them. A re-key means a **new `idempotency_domain`**
  and a full reload into the destination.

## A.9 Comparison form (keys, sentinels and references)

A literal written by a human (`4471` in `goto --key`, `"999"` in `sentinels.toml`) or an FK from another
table has to be comparable with a **typed** RAW value. It is compared through the **comparison form**
`cmp_form(value)`, an ASCII/UTF-8 text defined as follows:

| RAW | `cmp_form` |
| --- | --- |
| `RAW_TEXT` | The text as is (no trim: adjustments are explicit operations, `key_ops`) |
| `RAW_INT` | Decimal without a `+` sign or leading zeros (`4471`) |
| `RAW_DECIMAL`, `RAW_BIGDEC` | Canonical decimal **without trailing zeros** (`7.2`, not `7.20`) |
| `RAW_DATE` | `YYYY-MM-DD` |
| `RAW_BOOL` | `true` / `false` |
| `RAW_FLOAT` whose exact binary64 value is integral (H-258) | As `RAW_INT` (`3`, not `3.0`): SAS XPT stores every number as a float, so legacy repeat keys and numeric ids arrive this way. A non-integral, NaN or infinite value is not comparable: as a key component the row is T5 `TYPE_MISMATCH` |
| Others | Not comparable: cannot be a key, a sentinel or an FK |

- `key_hash = BLAKE3_keyed(K_keymap, composite_key)`, with `K_keymap = derive_key("crucible keymap v1", K)`
  and `composite_key` the encoding below (also for a single-component key). So
  `goto --key DM.A=4471` finds the row whether the column is the text `"4471"` or the integer `4471`
  (H-195; example from study XP-301, H-222). It is the **only** definition of `key_hash` (§B.8 uses it as is, H-141).
- An FK `"04471"` does **not** match a parent `4471`: the operation that makes them equal must be declared
  (`key_ops: [cast int]`). They are never matched silently.
- **Composite keys:** `composite_key = u32(n) ‖ (u32(len) ‖ cmp_form)` per component, in the declared
  order. With one component, `n = 1`.

## A.8 Test vectors (mandatory)

`tests/vectors/canonical.jsonl`, consumed by Rust **and** by `verifier-py`. The outputs are the canonical
bytes in hexadecimal (before the digest):

```jsonc
// RAW layer
{"layer":"raw","in":{"kind":"null"},                         "out":"10"}
{"layer":"raw","in":{"kind":"text","v":""},                  "out":"1100000000"}
{"layer":"raw","in":{"kind":"text","v":"   "},               "out":"1100000003202020"}
{"layer":"raw","in":{"kind":"text","v":"999"},               "out":"1100000003393939"}
{"layer":"raw","in":{"kind":"text","v":"14/03/1987"},        "out":"110000000a31342f30332f31393837"}
{"layer":"raw","in":{"kind":"text","v":"José","form":"NFD"}, "out":"11000000064a6f7365cc81"}
{"layer":"raw","in":{"kind":"text","v":"José","form":"NFC"}, "out":"11000000054a6f73c3a9"}   // ≠ NFD
{"layer":"raw","in":{"kind":"int","v":42},                   "out":"12000000000000002a"}
{"layer":"raw","in":{"kind":"float","v":7.2},                "out":"14401ccccccccccccd"}
{"layer":"raw","in":{"kind":"date","v":"1987-03-14"},        "out":"1500001889"}             // 6281 days
{"layer":"raw","in":{"kind":"time","v":"12:00:00"},          "out":"1a0000274a48a78000"}     // 43 200·10⁹ ns
{"layer":"raw","in":{"kind":"bigdec","v":"-1.5"},            "out":"1b000000042d312e35"}

// INTERP layer
{"layer":"interp","in":{"kind":"null"},                      "out":"00"}
{"layer":"interp","in":{"kind":"empty"},                     "out":"01"}
{"layer":"interp","in":{"kind":"space","v":"   "},           "out":"02202020"}
{"layer":"interp","in":{"kind":"sentinel"},                  "out":"03"}
{"layer":"interp","in":{"kind":"text","v":"14/03/1987"},     "out":"0431342f30332f31393837"}
{"layer":"interp","in":{"kind":"text","v":"José","form":"NFD"}, "out":"044a6f73c3a9"}        // = NFC
{"layer":"interp","in":{"kind":"int","v":42},                "out":"05000000000000002a"}
{"layer":"interp","in":{"kind":"decimal","v":"7.2","scale":1}, "out":"060100000000000000000000000000000048"}
{"layer":"interp","in":{"kind":"date","v":"1987-03-14"},     "out":"0700001889"}
{"layer":"interp","in":{"kind":"bool","v":true},             "out":"0901"}
{"layer":"interp","in":{"kind":"error"},                     "out":"0b"}
{"layer":"interp","in":{"kind":"list","v":["b","a"]},        "out":"0c0000000200000001610000000162"}  // sorted: a, b
```

Plus a file `tests/vectors/digest.jsonl` with a fixed test `K` (`000102…1f`) and the expected digest of
each vector, to check the key derivation too, and `tests/vectors/keymap.jsonl` with the `key_hash` of
simple and composite keys typed as text and as integer (§A.9).

> **If Rust and Python disagree on a vector, one of them is wrong.** That is the mechanism that turns
> "independent verifier" into something checkable.

## A.10 Common Rust ↔ Python rules (H-95)

Known divergences between the two implementations, and the rule that closes each one:

| Point | Risk | Rule | Where |
| --- | --- | --- | --- |
| JCS key order | UTF-16 (JCS) versus UTF-8 bytes (`BTreeMap`) | ASCII-only keys | Part C |
| JSON integers | Python reads unbounded integers; JavaScript and JCS use binary64 | Integers ≤ 2^53−1; otherwise a string | Part C |
| NFC | Each runtime ships its own Unicode version | Crate version; vendored tables in Python | §A.5b |
| INTEGER versus DECIMAL of scale 0 | Two encodings of the same value | The destination field's type decides | §A.4.1 rule 6b |
| `WHITESPACE` | Without payload, `"  "` and `"    "` gave the same digest | It carries its content | §A.4 |
| Float → decimal | Python's `Decimal(float)` versus formatting in Rust | Exact integer algorithm | `docs/21` §0.5 |
| age | `verifier-py` had nothing to decrypt with | Python age decryptor with vectors | `docs/14` §4.2, §10 |

Each row has vectors in `tests/vectors/` that both implementations consume.

---

# PART B — Human-readable cell address (G10)

## B.1 Two addresses, one concept

### B.1.1 Machine address (canonical, the one that is hashed)

```
CellAddr { object: u16, row: u64, col: u16 }
  object = index of the source object, in byte order of the name
  row    = row_ordinal within the object in the extract, 0-based (after sorting by total key)
  col    = col_ordinal within the object, 0-based
```

- **12 bytes** (2 + 8 + 2), encoded big-endian in that order. It is never stored: **it is derived**.
- It is what goes into digests and audit events.
- **It does not include the block** (see B.2.3).

### B.1.2 Readable address (the one a human uses)

```
<object>!<Column><Row>

DM!A1
VS!F40112
LB!AA1048577
```

Examples from study XP-301 (`docs/10` §0.3), whose source datasets are `DM`, `SV`, `VS`, `LB`, `LBLOC`,
`AE` and `CM`. The reference case of rounds 1–4 is retired (H-222; history in `docs/19`).

| Part | Rule |
| --- | --- |
| `object` | Name of the source object (table, Excel sheet or file) |
| `Column` | **Bijective base-26** letters, 1-based: `A…Z, AA, AB, …` |
| `Row` | `row_ordinal + 1`, decimal without separators |

## B.2 Why this is the right notation

1. **It is spreadsheet A1 notation.** Any auditor understands it without training.
   **Warning:** the row is that of the **sorted extract**, not that of the original file. `Hoja1!C2` is not
   cell C2 of the source Excel (there is a header and reordering). That is why the extract stores each row's
   **physical position** (`read_seq`, plus sheet/row in Excel or line number in CSV; columns `__read_seq`
   and `__phys` of the layout, `docs/20` §10), and the interface always shows it alongside:
   `VS!F40112 (observation 39 870 of vs.xpt)`, or `(line 40 113 of vs.csv)` for a CSV source. What a report cites is the extract address **and** the
   physical position (H-89).
2. **The column is positional, not by name.** If A is re-extracted with a new column in the middle, the
   names are reordered or repeated, but **the position does not lie**. The name is shown as an annotation:
   `F (WEIGHT)`.
3. **It does not carry the block, on purpose.** If it did, changing `rows_per_block` would break every
   address cited in reports already signed. The block **is derived**:
   `block = (row − 1) div rows_per_block`. That is why blocks are cut **by rows only** (`docs/04` §1.1).

## B.3 Block identifier (for reports)

```
<object>/b + base-36 (0-9, A-Z)
LB/b0, LB/b1, …, LB/bZ, LB/b10, …
```

Blocks are numbered **per object**. On screens where the object is obvious it is abbreviated `b1`.
At 10⁸ rows and 1 M per block → 100 blocks → `b0`..`b2R`.

## B.4 Column conversion — bijective, NOT naive

```
col_to_letters(n):               # n = col_ordinal + 1, n ≥ 1
  s = ""
  while n > 0:
     n -= 1
     s = chr('A' + n % 26) + s
     n = n / 26
  return s

letters_to_col(s):
  n = 0
  for each c in s:
     n = n * 26 + (ord(c) − ord('A') + 1)
  return n − 1
```

> **Trap:** naive base-26 gives `BA` for 27; Excel gives `AA`. The **bijective** version is the one fixed
> here, so that `verifier-py` and the UI agree.

## B.5 Row address in B (different from A's)

A row of B is identified by **where it comes from**, not by a counter:

```
<destination object>#<source object>:<row of A>.<index>

DM#DM:3105.0          ← row 3105 of DM (1-based, as in A1), first output
LB#LBLOC:4471.0       ← row 4471 of the local-lab source LBLOC, unioned into form LB
CM#CM:812.2           ← third row produced by explode from row 812 of CM
```

- `<destination object>` is the target object or, for the EDC sinks, the **form definition** (H-225).
  The row's place in the casebook is its **structural key** (§B.10), a separate notion: the B row address
  says where the row comes from, the structural key says where it goes.
- `index` is `__src_idx`: 0 except in `explode` rows.
- The source object is mandatory because with `object_union` two tables feed the same object. It is the
  table's `union_tag` (by default, its name; `docs/04` §2.2, H-54).
- **It is a pure function of the row of A**: it does not depend on how many rows were rejected or expanded in
  earlier blocks, so blocks are processed in parallel. (The earlier version used a global `b_row` counter,
  which forced serial processing.)

## B.6 Required properties

| Property | Guarantee | Test |
| --- | --- | --- |
| **Bijective** | `letters_to_col(col_to_letters(n)) == n` | 32 |
| **Stable within the extract** | Same cell → same address as long as the extract does not change | 33 |
| **Reversible** | `text ↔ CellAddr` are inverse pure functions | 32 |
| **Collision-free** | Two different cells never give the same string | 32 |
| **Compact** | ≤ 32 characters for 10⁹ rows × 10⁴ columns (not counting the object name) | 32 |
| **Not sortable** | Lexicographic order does **not** match row order: **not used for sorting**; sort by `CellAddr` | — |

## B.7 Stability across extracts (critical)

An address is only valid **within one extract**. If A is re-extracted, `DM!C3105` may point to a
different row.

**Rules:**

- Every artifact with addresses carries `extract_hash`.
- The UI and the CLI **refuse** to resolve an address from another extract, with an explicit message:
  > *"this address belongs to extract `b3:9f2a…`; the current run uses `b3:1c4d…`"*
- Report citations use the qualified form: `b3:9f2a…/DM!C3105`.
- **Corollary:** two runs on the **same** extract share addresses. That is what makes it possible to compare
  two attempts cell by cell.

## B.8 Lookup by natural key (the auditor does not search by ordinal)

An auditor does not want "row 3105": they want **"subject 4471"**.

```
cellindex/keymap/<object>/<col>.parquet
  (key_hash: [u8;32], row: u64)     sorted by key_hash
```

`<col>` is the letters of the key column, or those of each component joined by `+` if the key is composite
(`A`, `A+B`). It is the path of `docs/20` §8, the only one (H-141).

- Only for columns identified as **candidate keys** (uniqueness ≥ threshold) or declared.
- `crucible goto --key DM.A=4471` → computes `key_hash` as in §A.9 (`cmp_form` of the literal,
  `K_keymap`), looks it up by hash and returns `DM!A3105`. In study XP-301 the natural key of `DM` is
  `DM.A` (`SUBJID`) and column C is `BRTHDAT` (H-195; the example used the retired case until H-222).
  The earlier version hashed `raw_encode("4471")`
  with `K`: it did not find an integer key and did not match §A.9 (H-141).
- The same `key_hash` drives the `CORRECT` interventions (`docs/20` §5): it survives a re-extraction, which
  changes the ordinals but not the keys (`docs/22` §4).
- **The keymap does not store the key text** (H-34): only the keyed digest. Whoever searches already knows
  the key; the index, if stolen, reveals none.

## B.9 The navigation chain A → B → V

```
A   DM!D3105                               ← reference address (study XP-301)
    │  plan: DM.D → form DM / item group DM / BRTHDAT,
    │        ops = [trim, parse_date(rules = [date-dmy-un], partial = un)]
    ▼
B   DM#DM:3105.0
    │  identity:  __src_object = "DM"   __src_row = 3104   __src_idx = 0
    │  shadow:    __src_D = "UN/03/1987"      (RAW value of column D)
    │  value:     BRTHDAT = TEXT "1987-03-UN"  (docs/02 §A.4.1 rule 6c)
    │  structural key: (014, XP301-014-4471, SCR, 1, SCR, DM, 1, DM, 1)  (§B.10)
    ▼
V   casebook item  XP-301/014/XP301-014-4471/SCR[1]/SCR/DM[1]/DM[1]/BRTHDAT
    └─ load/keymap/<identity>/<object>/<source>/<block>.parquet      (path of docs/20 §8)
       (target key, __src_row, __src_idx, remote_id)
```

**Five rules:**

1. **A is the reference address.** Everything keeps a pointer to it.
2. **Each row of B carries `__src_object`, `__src_row` and `__src_idx`.** The source is never lost.
3. **The source of each B CELL is given by the plan**, not by a column: for field `f` of row
   `(obj, row, idx)`, the plan mapping `m` that produces `f` names its source columns, so the source is
   `{obj!<col><row+1> : col ∈ m.sources}`; if `m` is `constant`, the source is `CONST:<mapping_id>`; if it is
   one part of a `split` or one row of an `explode`, its index as well. It is a pure function of
   `(plan, __src_object, __src_row, __src_idx, field)`. (The earlier version kept a single `__src_addr`
   column per row, which could not express that one field comes from C and another is a constant.)
4. **The target key is stable across plans**: the idempotency key for object sinks (`docs/04` §5.3), the
   structural key for the EDC sinks (§B.10, with sequences frozen after load, `docs/21` §0.6). The
   `load/keymap/` is mandatory and **per identity** (sandbox ids are not production ids).
5. **No field of B is left without a mapping in the plan.** That is what makes the B→A invariant
   verifiable.

> **Shadow columns by letter, not by name:** `__src_C` (column C of the source object). B files are split by
> **source** object (`docs/20` §8), so within a file `__src_C` is unambiguous even with `object_union`.

## B.10 Structural key: the cell address in the casebook (H-225)

> **Origin (H-225).** The A1 address says where a value **comes from**. Vault EDC casebook data has no
> record ids of its own that CRUCIBLE could choose (no `external_id`): a value is placed by its position in
> the hierarchy **Site > Subject > Event Group > Event > Form > Item Group > Item**, with sequence numbers
> for repeating event groups, forms and item groups (`docs/23` §2). The structural key is that position.

```
StructuralKey = (site, subject, event_group, event_group_seq, event, form, form_seq,
                 item_group, item_group_seq)
CellKey       = StructuralKey ‖ (item, component)        component ∈ {value, unit}
```

| Component | Content | Comes from |
| --- | --- | --- |
| `site` | Site number in the study | Source column or constant, through declared operations |
| `subject` | Subject (casebook) identifier | Source column (`DM.C` `SUBJID` in XP-301) |
| `event_group`, `event`, `form`, `item_group`, `item` | **Names of the design** (`docs/05` §1.6) | Source columns through `map_enum`, or `constant` (`docs/21` §15) |
| `event_group_seq`, `form_seq`, `item_group_seq` | Integers ≥ 1; `1` when the level does not repeat | `assign_sequence` (`docs/21` §0.6) |
| `component` | `value`, or `unit` for the unit code of a `UnitCodelist` item | The item's type (`docs/05` §1.6.3) |

**Readable form** (used in reports, the UI and the loss register):

```
<study>/<site>/<subject>/<event_group>[<seq>]/<event>/<form>[<seq>]/<item_group>[<seq>]/<item>[:unit]

XP-301/014/XP301-014-4471/SCR[1]/SCR/DM[1]/DM[1]/BRTHDAT
XP-301/014/XP301-014-4471/WK04[1]/WK04/VS[1]/VS[1]/VSORRES_WEIGHT:unit
```

- In a component, the characters `/ [ ] : %` and any non-printable code point are percent-encoded
  (`%2F`…, UTF-8 bytes, uppercase hex), so the text form is reversible.
- **Machine form.** `struct_key = composite_key` of the components in the order above (§A.9: `cmp_form`
  per component, length-prefixed; sequences as integers), with the item and component appended for a
  `CellKey`. Its keyed hash is `BLAKE3_keyed(K_keymap, struct_key)`, the same derivation as `key_hash`.
- **A B row of an EDC pair is one item group instance** (for event rows such as XP-301 `SV`, one event
  instance: the key stops at `event`). Its fields are the items of that item group. Two B rows with the
  same structural key are `DUPLICATE_ROW` (`docs/21` §0.6 rule 2). A row that cannot be given a complete
  key is `HIERARCHY_INCOMPLETE` and T5: in XP-301, the 37 `LBLOC` rows whose visit is absent from `SV`.
- **Stability.** Unlike the A1 address, the structural key does **not** depend on the extract: it is a
  function of the data, the design and the plan. Once loaded, its sequences are frozen (`docs/21` §0.6
  rule 6), so a delta at cutover never moves a loaded value.
- **What it is used for:** the target key of the EDC sinks (`TargetKey`, `docs/05` §2), `load/keymap/`,
  readback matching (`docs/21` §2.4), the A/B/V coverage invariants **per (source dataset, form) pair**
  (`docs/04` §7), and the join key of the legacy audit archive (§B.11).
- A report cites both ends: the A1 address with its physical position (§B.2) and the structural key.

## B.11 Source address for ODM and SAS inputs (H-224)

The A1 address of §B.1 applies to every source object once it is in the extract. What changes per source
format is **what a source object is** and its **physical position** (`__phys`, `docs/20` §10), which the
interface shows next to the A1 address (§B.2).

| Source format | Source object | Columns (`col_ordinal`) | Physical position (`__phys`) |
| --- | --- | --- | --- |
| SAS XPT (v5, v8) and `sas7bdat` | One per dataset (member name, e.g. `VS`) | Variable order in the dataset; the variable name is the annotation (`F (WEIGHT)`) | Observation number, 1-based: `observation 39 870 of vs.xpt` |
| CSV | One per file | Header order | Line number (unchanged) |
| CDISC ODM 1.3.2 `ClinicalData` | One per `ItemGroupOID`; one row per `ItemGroupData` element | First the key columns `LocationOID` (from `SiteRef`), `SubjectKey`, `StudyEventOID`, `StudyEventRepeatKey`, `FormOID`, `FormRepeatKey`, `ItemGroupOID`, `ItemGroupRepeatKey`; then one column per `ItemOID`, in the `ItemRef` order of the ODM metadata (by OID bytes if there is no metadata) | The element path with its keys (below) |

ODM physical position, for example:

```
odm.xml#/ODM/ClinicalData[@StudyOID="XP-301"]/SubjectData[@SubjectKey="XP301-014-4471"]
       /StudyEventData[@StudyEventOID="W4"][@StudyEventRepeatKey="1"]/FormData[@FormOID="LB"]
       /ItemGroupData[@ItemGroupOID="IG_LBLOC"][@ItemGroupRepeatKey="7"]
```

- **RAW rules hold.** ODM item values are XML text: they are captured as `RAW_TEXT` as is (§A.3.1); the
  ODM `DataType` is metadata for the plan, not a conversion. `IsNull="Yes"` and an absent `ItemData` are
  both `RAW_NULL`; the distinction survives in the audit archive, which keeps the original XML.
- **Transactional exports.** If the ODM file is transactional (several `TransactionType` versions of the
  same item), A holds the **final state**; every version stays in the audit archive. Which reading applies
  is declared in the source declaration (`docs/04` §1.0.1), never guessed. Vendor export layouts (Rave,
  InForm) are ⚠️ unverified and declared as configuration of the source profile (`docs/13` §10).
- **Audit records, signatures, annotations and vendor query extensions are not cells of A.** They go to
  the legacy audit archive `crucible.audit_archive.v1` (`docs/23` §6). Each is linked by a **join key**:
  its ODM element path (or, for a SAS or CSV source, its A1 address and physical position) ↔ the
  `CellKey` of §B.10 where the value lives in Vault. So the audit trail and the data can be re-joined
  item by item (H-228).
- In XP-301 the clinical values come from the SAS datasets and the ODM file carries the 2,904,118 audit
  records and the signatures; the join key connects both (`docs/10` §0.3).

---

# PART C — Canonical JSON for manifests (JCS)

- **RFC 8785 (JCS)**, implemented in house (~80 lines).
- **Floats are forbidden** in manifests: only integers, strings, booleans, lists, sorted maps. Decimals
  travel as **strings**.
- **Integers only in `[−(2^53−1), 2^53−1]` (H-145).** JCS serializes numbers as ECMAScript binary64: a
  larger integer loses precision when read in Python or JavaScript, and two implementations would produce
  different JSON. A value that can leave that range (bytes of a huge file, summed cell counters, a
  destination `i64`) is written as a **decimal string** in the schema, always, not only when it overflows.
  The serializer rejects an out-of-range integer.
- **`BTreeMap`, never `HashMap`.** Key order is guaranteed.
- **JSON object keys are ASCII only.** JCS sorts by UTF-16 code units and `BTreeMap<String>` by UTF-8 bytes;
  they only always agree within ASCII. A non-ASCII key is rejected on serialization.
- **The clock is never serialized** in a **data artifact** (block manifest, plan, coverage). Time lives only
  in audit **events**, which are metadata and do not enter the hash of any data artifact (H-22). See
  `docs/20` §1.
- **Digests in base64url without padding**, with an algorithm prefix: `b3:…`.
