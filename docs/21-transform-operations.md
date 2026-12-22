# 21 — Semantics of the operations (NORMATIVE SPECIFICATION)

> **Origin (H-53).** `docs/04` §2.11 lists the 17 operations as "input → output", but the transformer,
> Auditor 2 and `verifier-py` are **three implementations kept separate on purpose**. Without written
> semantics for every edge case they diverge: `concat(a, NULL, c)` can give `a--c`, `a-c` or NULL. This
> document fixes each operation. In code, the parameters live in `schemas/ops.v1.json` and the cases in
> `tests/vectors/ops.jsonl`, which all three implementations consume.
>
> **H-250.** §0.7 adds the structural derivation `assign_unscheduled`, which places a record whose event
> is missing in the design's unscheduled event group instead of skipping it.
>
> **Round 5 (H-225, H-226, H-230).** The primary target is Vault EDC casebook data (`docs/23`). This
> document adds, without changing the closed list of 17 operations: the deterministic **sequence
> assignment** of the structural key (§0.6, a structural derivation, not a value operation); the
> `hyphens` parameter of `cast` (§3); the `partial` parameter of `parse_date` for dates with unknown parts
> (§4); codelist **codes** in `map_enum` (§7); the EDC value formats (§2.3); and `readback_normalize` for
> the study data extract (§2.4). The Vault-object rules of §2 and §2.1 now apply to the secondary sink
> `sink_vault_objects` only (H-240).
>
> **H-249.** No operation adds an item, a form or a codelist code. The operations are the **closed set of
> transformations** that the exhaustive search tries before a design change is proposed (`docs/23` §3.4):
> a column that no operation can carry into an existing item is the only candidate for a new item. The
> `REDUNDANT` triage class (`docs/23` §3.5) declares its function with these same operations, so the proof
> is re-checked by the three implementations.

---

## 0. Rules common to every operation

### 0.1 Special values

Every operation receives and returns values of the INTERP layer (`docs/02` §A.4), except the first one of a
column, which receives the RAW value converted according to §0.2.

| Input | Default rule (unless the operation says otherwise) |
| --- | --- |
| `NULL` | Propagated: the output is `NULL` |
| `EMPTY` | Propagated as `EMPTY` |
| `WHITESPACE` | Treated as TEXT (its content is whitespace) |
| `SENTINEL` | Propagated as `SENTINEL` |
| `ERROR` | Propagated as `ERROR`; the operation is not evaluated |

An operation that **cannot** produce a value for a valid input returns `ERROR` and records a defect with a
`reason_code`. It never throws an exception or drops the row.

### 0.2 Input from RAW (the implicit conversion, the only one)

| RAW | Initial value |
| --- | --- |
| `RAW_NULL` | `NULL` |
| `RAW_TEXT` of length 0 | `EMPTY` |
| `RAW_TEXT` with only `White_Space` | `WHITESPACE` |
| `RAW_TEXT` other | TEXT (NFC) |
| `RAW_INT` | INTEGER |
| `RAW_DECIMAL`, `RAW_BIGDEC` | DECIMAL with the source scale (if it does not fit in i128 → `ERROR`, `TYPE_MISMATCH`) |
| `RAW_FLOAT` | **Has no initial value**: the first operation must be `cast` (to `decimal` with scale and rounding, or to `int`), `parse_date(excel_serial_*)`, `parse_date(sas_date_1960)` or `parse_timestamp(sas_datetime_1960)` (§4, §5, H-224). Otherwise the plan does not compile. A `RAW_FLOAT` used **only** as a structural key (`order_by`, partition, join) needs no cast: it is compared by its exact binary64 value (§0.6 rule 3) (H-257) |
| `RAW_DATE` | DATE |
| `RAW_TIMESTAMP` | INSTANT |
| `RAW_TIME` | TEXT `HH:MM:SS[.fffffffff]` |
| `RAW_BOOL` | BOOLEAN |
| `RAW_BYTES` | BINARY |
| `RAW_ERROR` | `ERROR` |

### 0.3 Whitespace

"Whitespace" is **exactly** the Unicode `White_Space` property of the Unicode version pinned in the extract
manifest (25 code points in Unicode 15–16: U+0009–000D, U+0020, U+0085, U+00A0, U+1680, U+2000–200A,
U+2028, U+2029, U+202F, U+205F, U+3000). The list is embedded in each implementation; it is not delegated to
the language's `isspace()`.

### 0.4 Regular-expression dialect (rulepack and `regex_extract`)

A closed subset, identical in the three engines:

- Literals, `.` (any code point except `\n`), classes `[...]` with explicit ranges, alternation `|`, groups
  `(...)` and `(?:...)`, quantifiers `? * + {n} {n,m}` (greedy), anchors `^ $` (only start and end of the
  whole value).
- **`\d` = `[0-9]`, `\w` = `[A-Za-z0-9_]`, `\s` = `[ \t\n\r\f\v]`: ASCII only.** For Unicode, write the
  explicit class.
- **Forbidden:** backreferences, lookahead/lookbehind, lazy or possessive quantifiers, inline flags, Unicode
  classes `\p{…}`.
- Matching is always **against the whole value** (implicitly anchored).
- Always case-sensitive. Classes and ranges compare by **code point**.
- A pattern outside the subset makes the rulepack **fail to load**.

#### 0.4.1 Translator from the dialect to each engine (H-138)

> **Origin (H-138).** "An identical subset in the three engines" was not enough: the same pattern text
> means different things depending on the engine. `\d` is Unicode in Rust's `regex` and in Python's `re`;
> `$` in Python matches before a final `\n`; `.` differs with `\r`. Three engines that receive the pattern
> as is diverge even if the pattern is "in the subset".

No engine receives the rulepack's pattern as is. Each implementation **parses** it with its own parser for
the dialect (which rejects anything not in §0.4) and generates the native form with a translator:

| Dialect element | Rust `regex` | Python `re` | Own automaton (Auditor 2) |
| --- | --- | --- | --- |
| `\d`, `\w`, `\s` | Explicit ASCII class (`[0-9]`, `[A-Za-z0-9_]`, `[\t\n\x0B\x0C\r ]`) | Same | Same (from the tree) |
| `.` | Explicit `[^\n]` | Explicit `[^\n]` | Same |
| Literal | Escaped with the engine's rules | Escaped with `re.escape` per character | Code point |
| Anchoring | `^(?:…)$` without the multiline flag, against the whole value | `re.fullmatch` (never `$`, which matches before `\n`) | Acceptance at the end of the input |
| Flags | None except those set by the translator | None (`re.ASCII` is not needed: the classes are already explicit) | — |

- The translator is part of each implementation and has its own vectors: `tests/vectors/regex.jsonl` with
  `(pattern, input, matches?, groups)`, consumed by all three. It includes non-ASCII digits (`٣`), a final
  `\n`, `\r`, letters with diacritics, and groups that do not participate.
- What the transformer and Auditor 2 share is the **dialect and its vectors**, not the engine (`docs/01`
  §2.1).

#### 0.4.2 Time-zone database pin (H-211)

The time-zone database is shared on purpose, like the regex dialect, and this is the single reference for
its pin (`docs/01` §2.1 and `docs/08` §2.1 cite this subsection, H-211):

- The version of the IANA time-zone database (tzdb) is **pinned in the extract manifest**, and the three
  implementations (transformer, Auditor 2, `verifier-py`) embed **the same version**.
- It is used by `parse_timestamp` (§5 of the operations) and by any conversion between offsets.
- It is a **declared shared blind spot** (H-138): no auditor detects an error in that database, and the
  report says so (`docs/20` §6).

### 0.5 Decimals and rounding

Exact decimal arithmetic in i128. Every rounding declares its mode; the only ones allowed are `HALF_EVEN`
(default) and `HALF_UP` (halves go away from zero). A result that does not fit in 38 digits is `ERROR`
(`LENGTH_EXCEEDED`).

#### 0.5.1 Binary float → decimal: exact algorithm (H-131)

> **Origin (H-131).** "Take the exact decimal value of the binary64" is implemented in ways that do not
> agree: formatting with 17 digits and rounding the text, `Decimal(repr(x))` in Python, or multiplying in
> floating point. With `2.675` to 2 decimals some give `2.68` and others `2.67`.

Input: a `RAW_FLOAT` (binary64) and a scale `d` (0–38) with its `rounding`.

```
1. NaN or ±infinity               → ERROR (TYPE_MISMATCH)
2. Split the bits: sign s, exponent e (11 bits), mantissa f (52 bits)
     normal     (e ≠ 0):  m = 2^52 + f,  E = e − 1075
     subnormal  (e = 0):  m = f,         E = −1074
   The value is exactly (−1)^s · m · 2^E. Everything that follows is arbitrary-precision INTEGER
   arithmetic (Python: int; Rust: our own big integer or one from a vendored dependency).
3. Scale:     if E ≥ 0:  num = m · 2^E · 10^d,  den = 1
              if E < 0:  num = m · 10^d,        den = 2^(−E)
4. Divide:    q, r = divmod(num, den)
5. Round (on the magnitude):
     2r < den → q
     2r > den → q + 1
     2r = den → HALF_EVEN: q + (q mod 2)   ·   HALF_UP: q + 1
6. Sign:      result = (−1)^s · q, with scale d.  −0 → 0.
7. If |q| ≥ 10^38 → ERROR (LENGTH_EXCEEDED)
```

It never goes through text or through another floating-point operation. Mandatory vectors
(`tests/vectors/ops.jsonl`):

| Float literal | Exact value of the binary64 | `d` | `HALF_EVEN` | `HALF_UP` |
| --- | --- | --- | --- | --- |
| `2.675` | 2.67499999999999982236431605997495353221893310546875 | 2 | `2.67` | `2.67` |
| `1.005` | 1.00499999999999989341858963598497211933135986328125 | 2 | `1.00` | `1.00` |
| `0.125` | 0.125 (exact: a real tie) | 2 | `0.12` | `0.13` |
| `1e-7` | 9.99999999999999954748111825886258685613938723690807819366455078125·10⁻⁸ | 8 | `0.00000010` | `0.00000010` |
| `1e-7` | (the same) | 7 | `0.0000001` | `0.0000001` |
| `2^53+1` (9007199254740993) | 9007199254740992: the binary64 does not have the `+1`; it was lost **in the source**, not here | 0 | `9007199254740992` | `9007199254740992` |
| `-0.5` | −0.5 (tie) | 0 | `0` | `-1` |
| `5e-324` (smallest subnormal) | 4.9406564584124654…·10⁻³²⁴ | 38 | `0.00000000000000000000000000000000000000` | (same) |

> `2^53+1` is there as a reminder that a large integer stored as a float in the source **already** lost
> precision: the plan should read it as `RAW_INT` if the connector can (`docs/02` §A.3.1).

### 0.6 Structural key and sequence assignment (`assign_sequence`, H-225)

> **Origin (H-225).** Casebook data is addressed by its place in the hierarchy (`docs/02` §B.10), with
> sequence numbers for repeating event groups, forms and item groups. The legacy source rarely carries them
> in the target's numbering, and two implementations that number "in source order" diverge. None of the 17
> operations fits: they produce cell values, while a sequence is a component of the **structural key**.
> `assign_sequence` is therefore a **structural derivation**, declared in the plan per
> (source dataset, form) pair. It is not an 18th value operation and `docs/04` §2.11 stays the single list
> of value operations.

**Components other than sequences** (site, subject, event group, event, form, item group) come from source
columns or constants through ordinary operations (`trim`, `map_enum`, `constant`). Each must resolve to a
site or subject of the study or to a **name of the design** (`docs/05` §1.6). A record that cannot be placed
completely (missing parent, unknown event, visit absent from `SV`) is `ERROR` with
`HIERARCHY_INCOMPLETE` and its row is T5 (`docs/06` §3): the vendor's loader would drop a partial
hierarchy silently, so CRUCIBLE stops it first.

| Parameter | Values |
| --- | --- |
| `level` | `event_group` · `form` · `item_group` |
| `order_by` | Ordered list of INTERP inputs (source columns after their operations), e.g. the ODM repeat key, a collection date, a line number |
| `design_order` | Optional: an item whose **codelist order** breaks ties (e.g. `LBTESTCD`) |

Semantics, identical in the transformer, Auditor 2 and `verifier-py` (vectors in `tests/vectors/ops.jsonl`):

1. **Partition** the rows of B by their **parent instance**: the structural key up to the level above
   (for `item_group`: site, subject, event group and its sequence, event, form and its sequence).
2. **Non-repeating container** (`repeating = false` in the design): the sequence is `1`. A second row in
   the same parent instance is `ERROR` with `DUPLICATE_ROW` (an item group that does not repeat still gets
   `item_group_seq = 1`, `docs/05` §1.6.2).
3. **Repeating container:** sort the partition by `order_by`, in order, with this comparison: INTEGER and
   DECIMAL numerically; a `RAW_FLOAT` key by its exact binary64 value (H-257); DATE chronologically; INSTANT by the instant; TEXT (including partial dates,
   `docs/02` §A.4.1 rule 6c) by UTF-8 bytes, so `2019-06-UN` sorts after `2019-06-30`; `NULL` last. Ties
   are broken by `design_order` (position of the code in its codelist), then by the natural key of A
   (`composite_key` bytes, `docs/02` §A.9), then by `union_tag`. The natural key is unique, so the order is
   total.
4. **Number** the sorted rows `1..n` (contiguous). The source's own repeat key, if any, stays in the
   shadow column and in the audit archive join key (`docs/02` §B.11); it is not copied as the sequence.
5. `n` greater than the design's `max_repeats` → `ERROR` (`OUT_OF_RANGE`) on the rows beyond it.
6. **Frozen after load (deltas and cutover, H-231).** A sequence already loaded for an identity (read from
   `load/keymap/`) is never renumbered: on a delta, instances already loaded keep their sequence and new
   instances of the same parent take the next numbers after the highest loaded one, in the order of rule 3.
   A change in the natural key of a loaded instance is `NATURAL_KEY_CHANGED`, as for objects
   (`docs/04` §5.3).
7. Inputs with `ERROR` make the row `ERROR`; it takes no sequence and does not shift the others' numbers,
   because the numbering is computed over the rows that are not `ERROR`. Whether a later correction of
   that row may insert it before a loaded instance is decided by rule 6 (it is appended).

Example (XP-301, form `LB`, item group `LB`): within one subject's `WK04` event, the central-lab rows
(`union_tag = LB`) and the local-lab rows (`union_tag = LBLOC`) are sorted by `LBDAT`, then by the
`LBTESTCD` codelist order, then by natural key and `union_tag`. If only the 18 central tests exist on one
date, they get `item_group_seq` `1..18` in codelist order; a local glucose collected the same day sits
right **before** the central glucose of that date when their `LBDAT` and codelist position tie, because the natural-key bytes decide (`u32(1)` for the one-component `LBLOC` key sorts before `u32(3)` for the three-component `LB` key) (H-258). The numbering depends only on the data and the design, never on
`row_ordinal` or on the block.

### 0.7 Placing a record whose event is missing (`assign_unscheduled`, H-250)

> **Origin (H-250).** A source record whose event does not exist for its subject (a legacy visit code not in
> the schedule, a visit marked not done, an event with no `SV` row) used to be `HIERARCHY_INCOMPLETE` and
> could leave the migration only by `SKIP`, a loss of clinical data. D16 forbids that loss. The design
> already has a place for a record collected outside the schedule: its **unscheduled event group**.
> `assign_unscheduled` is a **structural derivation** like `assign_sequence` (§0.6): it sets the
> `event_group` and `event` components of the structural key. It is not an 18th value operation.

| Parameter | Values |
| --- | --- |
| `event_group` | The design's unscheduled event group (`UNS` in V_vault); it must be **repeating** in the design, otherwise the plan does not compile |
| `event` | The event of that group (`UNS` in V_vault) |
| `applies_to` | `event_missing` (the only value): the record's event, after the ordinary operations of the structural key, does not exist for its subject in B or in V |
| `group_by` | Ordered list of INTERP inputs that make one unscheduled instance (for example subject and the legacy visit code, then the collection date); rows with equal values share one instance |
| `event_date` | The INTERP input that gives the event date of the new instance (for example `LBDAT`); `NULL` is allowed only if the design allows an event without a date |

Semantics, identical in the transformer, Auditor 2 and `verifier-py`:

1. It applies only to rows that would otherwise be `HIERARCHY_INCOMPLETE` because the event is missing.
   Rows with another hierarchy defect (unknown subject, unknown site) are not touched.
2. Rows are grouped by subject and `group_by`; each group becomes **one instance** of the unscheduled event
   group, and its `event_group_seq` follows `assign_sequence` (§0.6) with `order_by` = the event date, then
   `group_by`, after any instance already loaded for that subject (rule 6 of §0.6).
3. The form and item group of the record keep their own sequences inside the new instance (§0.6).
4. The **original** visit code and date stay in the RAW shadow (`__src_*`, `docs/02` §B.11) and in the
   legacy audit archive join key (`docs/23` §6.1); nothing of the source is overwritten.
5. A design with no repeating unscheduled event group gives a compile error; the gap then follows the
   design change path (`docs/23` §3.4), never `SKIP`.
6. A signed `CORRECT` of the structural key `event` (`docs/11` §3.2.1) takes precedence: a row whose right
   scheduled event is confirmed is placed there, not in `UNS`.

In a plan it is declared per (source dataset, form) pair, usually as the action of a **policy** on the
`HIERARCHY_INCOMPLETE` pattern (`CHANGE_OPS`, `docs/07` §9). XP-301: pattern P-026, 35 `LBLOC` rows placed in
`UNS` (`docs/10` §0.3.3).

---

## 1. The 17 operations

### 1. `identity`

No parameters. Returns the input. `WHITESPACE` is kept with its content.

### 2. `trim`

| Parameter | Values | Default |
| --- | --- | --- |
| `side` | `both` · `left` · `right` | `both` |

Removes the code points of §0.3 from the edge. `WHITESPACE` → `EMPTY`. A TEXT that ends up empty → `EMPTY`.
It does not normalize interior whitespace.

### 3. `cast`

| Parameter | Values |
| --- | --- |
| `to` | `text` · `int` · `decimal` · `bool` · `instant` · `date` · `time` (H-257) |
| `scale` | 0–38 (mandatory if `to = decimal`) |
| `time_unit` | `s` · `ms` · `us` · `ns` (mandatory if `to = instant`) |
| `format` | `HH:mm` (mandatory if `to = time`) |
| `seconds` | `error` (default) · `truncate` (only with `to = time`; declared as lossy) |
| `rounding` | `HALF_EVEN` · `HALF_UP` (mandatory if precision can be lost) |
| `decimal_sep`, `group_sep` | One character each (mandatory for text → number); `group_sep` may be `none` |
| `true_values`, `false_values` | Lists of exact texts (mandatory for text → bool) |
| `hyphens` | `keep` (default) · `to_hyphen_minus` — only with `to = text` (H-226) |

- **text → int/decimal:** grammar `[+-]? digits (group_sep digits{3})* (decimal_sep digits+)?`, no spaces,
  no scientific notation. Any other form → `ERROR` (`TYPE_MISMATCH`). `-0` → `0`.
- **No default rounding (H-257).** The engine never supplies a `rounding` the plan did not declare. **text →
  decimal** with more decimal digits than `scale`: with `rounding` declared, it rounds and is declared as
  lossy; **without** `rounding`, the value is `ERROR` (`OUT_OF_RANGE`), never rounded silently (B_poor
  BP-19: `37.25` into a scale-1 item). Trailing zeros beyond `scale` are not extra precision (`72.40` →
  `72.4` at scale 1 is exact).
- **decimal → decimal** with a smaller scale: rounds with `rounding`; without it, a value that would lose
  digits is `ERROR` (`OUT_OF_RANGE`); declared as lossy.
- **RAW float → decimal:** exact algorithm of §0.5.1. NaN and infinities → `ERROR`.
- **RAW float → int (H-257):** the exact binary64 value must be integral, else `ERROR` (`TYPE_MISMATCH`);
  never truncated.
- **instant → date (H-257):** the calendar date of the instant **in its own offset** (zoneless: as
  written); never converted to UTC first. **instant → time:** `HH:mm` of the instant in its own offset;
  non-zero seconds or fraction → `ERROR` (`OUT_OF_RANGE`) unless `seconds = truncate` is declared (lossy,
  counted in the manifest). Both are how a legacy date-time feeds a Date item and a Time item
  (`docs/23` §4.1).
- **any type → text:** table of §3.1.
- **int ↔ bool:** `0` false, `1` true; any other value → `ERROR`.
- **text → bool:** exact comparison (case-sensitive) with the lists; outside both → `ERROR`.
- **instant → instant (`to = instant`, H-110):** reduces precision to `time_unit` with `rounding`. It is
  the operation that makes it possible to send an INSTANT with nanoseconds to a destination that stores
  milliseconds (`Field.precision.time_unit`, `docs/05` §1.2). Declared as lossy.
  - The part below `time_unit` of the instant in UTC is rounded; the carry can change the second, the day or
    the year (`…23:59:59.9994Z` to `ms` → `…23:59:59.999Z` with either mode; `…23:59:59.9995Z` →
    `…T00:00:00.000Z` of the next day with `HALF_UP`, and also with `HALF_EVEN` because `999` is odd).
  - The offset does not change; if the field declares `tz_semantics = UTC`, the value is moved to offset 0
    afterwards (`docs/02` §A.4.1 rule 6).
  - Result outside years 1–9999 → `ERROR` (`OUT_OF_RANGE`).
  - Input that is not an INSTANT → the plan does not compile (a date or a text is converted first with
    `parse_timestamp`).

- **`hyphens = to_hyphen_minus` (H-226).** Replaces each of these code points with U+002D HYPHEN-MINUS:
  U+2010–U+2015 (hyphen, non-breaking hyphen, figure dash, en dash, em dash, horizontal bar), U+2212
  (minus sign), U+FE58, U+FE63 and U+FF0D. The public docs say the vendor's data quality service rejects
  Unicode hyphens and accepts only the hyphen-minus (`docs/23` §4); the exact set it rejects is
  ⚠️ unverified, so this list is CRUCIBLE's own and has vectors. Declared as lossy; the original stays
  in the shadow and the RAW layer, and the manifest counts the cells changed. For an EDC `Text` item whose
  GATE 1 profile shows any of those code points, the plan must declare it or the rows that carry them are
  T5 (`ENCODING_INVALID`); the plan never relies on the target to replace them.

#### 3.1 `cast → text` by type (H-110)

A single canonical form per type. Used by `cast`, `concat`, `to_json` and materialization (`docs/12`).

| Input | Form | Examples (input → text) |
| --- | --- | --- |
| INTEGER | Decimal without `+` or leading zeros | `42` → `42` · `-7` → `-7` · `0` → `0` |
| DECIMAL | `.` as decimal point, exactly `scale` decimals, no thousands separator; scale 0 without a point | `7.20` (s=2) → `7.20` · `-0.50` (s=2) → `-0.50` · `5` (s=0) → `5` |
| DATE | `YYYY-MM-DD`, 4-digit year | 1987-03-14 → `1987-03-14` · year 99 → `0099-01-02` |
| INSTANT | `YYYY-MM-DDTHH:MM:SS`, fraction only if non-zero and **without trailing zeros**, and `Z` if the offset is 0, `±HH:MM` otherwise, nothing if zoneless | `1987-03-14T08:30:00Z` · `1987-03-14T08:30:00.5+01:00` · `1987-03-14T08:30:00` (zoneless) |
| BOOLEAN | `true` / `false` | — |
| TEXT, WHITESPACE | The text itself (NFC) | `"  "` → `"  "` (still WHITESPACE) |
| EMPTY | `EMPTY` | — |
| LIST | JSON array in JCS form, in the list's canonical order | `["F","M"]` |
| `NULL`, `SENTINEL`, `ERROR` | Propagated (§0.1) | — |
| BINARY, REFERENCE | **Not converted**: the plan does not compile | — |

Vectors in `tests/vectors/ops.jsonl`, one per row and case.

### 4. `parse_date`

| Parameter | Values |
| --- | --- |
| `rules` | **Ordered list** of rulepack rule ids (`["date-iso", "date-dmy"]`), or `excel_serial_1900` / `excel_serial_1904` / `sas_date_1960` (H-224) |
| `century_pivot` | Integer 0–99; mandatory if any rule accepts two-digit years |
| `partial` | `error` (default) · `un` — dates with unknown parts (H-226) |

- Each rule is tried in order; the **first one whose `detect` matches** the whole value wins. A column with
  mixed formats carries several rules.
- **Ambiguity:** if the value matches two rules of the list declared as conflicting with each other
  (`ambiguity.conflicts_with`), the result is `ERROR` with `AMBIGUOUS_FORMAT`, **unless** an approved policy
  fixes the rule for that pattern. "The first one" never wins between conflicting rules.
- **Ambiguous without effect (H-158):** if the conflicting rules that match give **the same date**
  (`03/03/1990` with `date-dmy` and `date-mdy`; in general, day = month), the result is that date, it is
  **not** `ERROR` and it **does not count** as ambiguous: it neither forms a pattern nor enters
  `manual_review_count`. The preview marks it as "ambiguous without effect" (`docs/10` §7). A real ambiguity
  shows `ERROR (AMBIGUOUS_FORMAT)` with both readings.
- Non-existent date (`31/02/1990`, `29/02/1900`) → `ERROR` (`OUT_OF_RANGE`). Proleptic Gregorian calendar;
  years 1–9999.
- Two-digit year `yy`: `yy ≥ century_pivot` → `19yy`; otherwise `20yy`.
- Month names: only if the rule brings its explicit table (`months = ["ene", "feb", …]`), exact comparison
  after `normalize_case` if it comes earlier in the plan.
- **Excel serial:** input `RAW_FLOAT`/INTEGER. 1900 system: serial 1 = 1900-01-01; serial 60 (the
  non-existent 29-02-1900) → `ERROR`; serials > 60 subtract one day. 1904 system: serial 0 = 1904-01-01.
  Non-zero fractional part → `ERROR` (use `parse_timestamp`). Negative serial → `ERROR`.
- **SAS date (`sas_date_1960`, H-224):** input `RAW_FLOAT`/INTEGER = days since 1960-01-01 (day 0 =
  1960-01-01; negative values are valid and go back from it). Non-zero fractional part → `ERROR`
  (`TYPE_MISMATCH`). Result outside years 1–9999 → `ERROR` (`OUT_OF_RANGE`). SAS missing values are
  already `NULL` or a sentinel text before this step (`docs/02` §A.3.1 rule 4e).

#### 4.1 Dates with unknown parts (`partial`, H-226)

Legacy EDC exports carry partial dates (`UN-JUN-2019`, `UNK/06/2019`, `00/06/2019`, `2019-06`). Vault EDC
accepts `yyyy-MM-dd` with `UN` for the unknown parts, on items that allow it (public docs, `docs/23` §4).

- A rulepack date rule may declare **`unknown_tokens`** (e.g. `["UN", "UNK", "00"]`) and which parts may
  be missing (`docs/13` §3). Without that declaration no token is read as "unknown".
- **`partial = un`:** the output is **TEXT** in the partial-date grammar (`docs/02` §A.4.1 rule 6c):
  `YYYY-MM-DD` · `YYYY-MM-UN` · `YYYY-UN-UN`. A complete date also comes out as TEXT `YYYY-MM-DD`, so one
  item has one encoding. Unknown parts must be trailing: an unknown month with a known day, or an unknown
  year, is `ERROR` (`OUT_OF_RANGE`). Known parts are validated as usual (`31-UN-2019` with unknown month →
  `ERROR`; `UN-02-2019` → `2019-02-UN`).
- **`partial = error`:** a value matched with an unknown token is `ERROR` (`TYPE_MISMATCH`); a complete
  date is a DATE.
- The plan compiles `partial = un` **only** for a target `Date` item with `unknown_parts = true`
  (`docs/05` §1.6.2), and such an item **requires** `partial = un`. A partial date is never completed by
  imputation (day 15, 1 July…) unless a separate, declared and approved policy says so; then it is a lossy
  operation shown at sign-off 1.
- Whether the target accepts an unknown year, and the exact token for it, is ⚠️ unverified (spike,
  `docs/23` §12); CRUCIBLE does not produce one.

### 5. `parse_timestamp`

| Parameter | Values |
| --- | --- |
| `rules` | Ordered list, as in `parse_date`; or `sas_datetime_1960` (seconds since 1960-01-01T00:00:00, interpreted in `zone`; a fraction is kept to nanoseconds by the exact algorithm of §0.5.1, H-224) |
| `zone` | IANA zone for values without an offset (default: the one declared in the source), or **`site`** (H-258): the IANA zone of the row's site, from the study's site table (`sites.csv`, `docs/23` §2.1), with the pinned tzdb (§0.4.2); a row whose site has no zone → `ERROR` (`OUT_OF_RANGE`) |
| `on_gap` | `error` (default) · `shift_forward` |
| `on_fold` | `error` (default) · `earlier` · `later` |

- Value with an explicit offset: that offset is kept.
- Value without an offset: interpreted in `zone`. A **non-existent** time because of a clock change →
  `on_gap`. A **duplicated** time → `on_fold`. With `error`, the result is `ERROR` (`AMBIGUOUS_FORMAT`) and
  forms a pattern.
- The version of the IANA zone database is pinned in the manifest; the three implementations embed the same
  one (§0.4.2, H-211). It is a **declared** shared blind spot (H-138, `docs/01` §2.1): no auditor detects
  an error in that database, and the report says so.
- Precision: up to nanoseconds; leap seconds (`:60`) → `ERROR`.

### 6. `normalize_case`

| Parameter | Values |
| --- | --- |
| `to` | `upper` · `lower` |
| `mode` | `ascii` (default) · `unicode_simple` |

- `ascii`: only `A–Z` ↔ `a–z`; everything else is unchanged.
- `unicode_simple`: Unicode **simple** case mapping (one code point → one), locale-independent. No Turkish
  rules and no `ß → SS`. After the conversion the value is re-normalized to NFC.

### 7. `map_enum`

| Parameter | Values |
| --- | --- |
| `table` | Reference to a table in `enums.toml` (`source → destination value name`) |
| `on_missing` | `error` (default) · `null` · `passthrough` |

- **Exact** comparison of NFC bytes, case-sensitive. For case-insensitive matching, `normalize_case` comes
  earlier in the plan.
- The result is the picklist value's **name** (`docs/05` §1.2), never its label.
- **Vault EDC (H-226):** for a `Codelist` item the result is the **code** of the item's codelist, and for
  the unit component of a `UnitCodelist` item it is the **unit code** (`docs/05` §1.6.3); never the label.
  The plan checks at compile time that every destination value of the table is a code of that codelist.
  A label in the source (`Male`) is mapped to its code (`M`) by an explicit table entry, never by
  matching labels at load time. Mapping tables can come from a mapping template (`docs/13` §11).
- Value not found → `on_missing`; with `error`, `PICKLIST_VALUE_ABSENT` for a picklist and
  `CODELIST_CODE_UNKNOWN` for an EDC codelist or unit codelist (`docs/03` §5).
- **No new codes (H-249).** A table entry may only point to an **existing** code with the same meaning.
  A source value with no such code is resolved by a codelist extension through a design change
  (`docs/23` §3.3); after it is applied, the new code is in the CDE and the table may point to it.

### 8. `null_map`

| Parameter | Values |
| --- | --- |
| `sentinels` | Reference to the rulepack's approved list for the column |
| `to` | `null` (default) · `sentinel` |
| `empty_as` | `keep` (default) · `null` |
| `space_as` | `keep` (default) · `empty` · `null` |

- The current value is compared with each sentinel according to `docs/02` §A.9 (comparison form by type).
- `to = null` → `NULL`; `to = sentinel` → `SENTINEL`. The concrete sentinel stays in the shadow.
- **Default `null` (H-112).** `SENTINEL` is an **intermediate** type (`docs/02` §A.4.1 rule 3b): it lets a
  later step treat it separately (`coalesce` with `skip = {sentinel}`, `concat`), but it never reaches B or
  the destination (§2). With `to = sentinel`, some later step has to convert it; if the last step can leave
  `SENTINEL`, the plan does not compile. How many nulls of B came from a sentinel is counted by the manifest
  (`n_from_sentinel`, `docs/20` §3.1) from the shadow.

### 9. `regex_extract`

| Parameter | Values |
| --- | --- |
| `pattern` | From the dialect of §0.4 |
| `group` | Index of the capture group (≥ 1) |
| `on_no_match` | `error` (default) · `null` |

Matching against the whole value. A group that did not participate → `EMPTY`.

### 10. `split`

| Parameter | Values |
| --- | --- |
| `separator` | Non-empty literal string (not a regex) |
| `parts` | Exact number of destination fields, N |
| `on_fewer` | `error` (default) · `pad_null` |
| `on_more` | `error` (default) · `join_last` |

- Splits at **every** occurrence of the separator, from left to right. Parts are not trimmed.
- A part of length 0 is `EMPTY`.
- Fewer than N parts → `on_fewer`; more than N → `on_more` (`join_last` leaves the rest, with its
  separators, in the last part).
- Input `NULL` → the N outputs are `NULL`. `EMPTY` → one `EMPTY` part (and `on_fewer` applies).
- For `explode` (into rows) there is operation 17; `split` is always into fields.

### 11. `concat`

| Parameter | Values |
| --- | --- |
| `separator` | Literal string (may be empty) |
| `null_policy` | `skip` · `empty` · `propagate` — **mandatory**, no default |

- Inputs are converted to text with the canonical form of `cast → text`.
- `propagate`: if any input is `NULL` or `SENTINEL`, the output is `NULL`.
- `skip`: `NULL`/`SENTINEL` inputs are omitted **together with their separator** (`a`, NULL, `c` → `a-c`).
  If all are omitted → `NULL`.
- `empty`: `NULL`/`SENTINEL` count as an empty string (`a--c`).
- `EMPTY` always counts as an empty string and **keeps** its separator.
- Result of length 0 → `EMPTY`.

### 12. `normalize_unit`

Two inputs: value (INTEGER/DECIMAL) and unit (TEXT).

| Parameter | Values |
| --- | --- |
| `units` | Reference to `units.toml` |
| `analyte` | Fixed, or the column that provides it (third input) |
| `scale`, `rounding` | Of the result |

- The unit is compared **exactly** with the table's `from` (any earlier `trim`/`normalize_case` is explicit).
  A unit equal to the canonical one → factor 1.
- `result = round(value × factor, scale, rounding)`, with `factor` an exact decimal.
- Missing unit (`NULL`/`EMPTY`) or not found → `ERROR` (`AMBIGUOUS_FORMAT`), forms a pattern.
- **Vault EDC `UnitCodelist` items (H-226):** `normalize_unit` produces the **value** component only. The
  **unit** component is a separate mapping: a `constant` with the canonical unit's code when the value was
  converted (XP-301, pattern `P-024`: weight in pounds at 3 sites converted to kg, unit `KG`), or `map_enum`
  from the source unit to the unit code when the value is kept in its own unit and the unit codelist allows
  it.

### 13. `to_json`

| Parameter | Values |
| --- | --- |
| `keys` | Key name for each input (ASCII) |
| `null_policy` | `omit` · `null` |

Produces a JSON object in **JCS** form (`docs/02` Part C): sorted keys, numbers as canonical **strings**,
ISO-8601 dates, native booleans. `EMPTY` → `""`. The result is TEXT.

### 14. `coalesce`

| Parameter | Values |
| --- | --- |
| `skip` | Subset of `{null, sentinel, empty, space}`; default `{null, sentinel}` |

Returns the **first** input, in the declared order, whose type is not in `skip`. If none → `NULL`. `ERROR` in
an input before the chosen one → the output is `ERROR` (an error is never skipped to find a value).

### 15. `constant`

| Parameter | Values |
| --- | --- |
| `value` | INTERP value with an explicit type (`{"kind":"text","v":"ST-01"}`) |

No inputs. Emitted on every row of B of the object.

- **Vault EDC (H-225).** A `constant` often supplies a structural key component (§0.6) or a unit code. In
  XP-301 every `DM` row goes to event `SCR` of event group `SCR`: `constant {"kind":"text","v":"SCR"}`.
  The unit of a converted weight is `constant {"kind":"text","v":"KG"}` (§12).
- **A `constant` may be the input of `resolve_ref` (H-195)** (object contracts, `sink_vault_objects`).
  That is how a reference that is the same for every row is expressed, e.g. `subject.study__v`: `constant {"kind":"text","v":"ST-01"}` →
  `resolve_ref(parent_object = study__v, match = in_v, match_field = name__v)`. The cell's source is still
  `CONST:<mapping_id>` (`docs/02` §B.9 rule 3).

### 16. `resolve_ref`

> **Scope (H-225, H-240).** `resolve_ref` resolves references between **objects** (object contracts).
> Casebook data has no references between records: a child is placed under its parent by the structural
> key (§0.6), and a missing parent is `HIERARCHY_INCOMPLETE`, not `ORPHAN_REFERENCE`.

| Parameter | Values |
| --- | --- |
| `parent_object` | Destination object of the parent |
| `match` | `in_b` (natural key of the parent in B) · `in_v` (unique field of the parent in V, e.g. `name__v`) · `b_then_v` |
| `match_field` | V field used for the lookup (mandatory if V is involved) |
| `key_ops` | Prior operations on the FK to make the forms equal (`trim`, `cast`) — explicit |

- **Input (H-195):** one FK column of the source, or the output of a `constant` (§15). A `constant` input is
  only valid with `match = in_v` (a constant key cannot name a parent row of B); the lookup in `v_lookup/`
  and the error rules below are the same as for a column.
- The comparison with the parent's key is by **comparison form** (`docs/02` §A.9).
- Output: INTERP type `REFERENCE` (`docs/02` §A.4) with `(parent_object, match_field, key value)`. **It
  contains no V id**: the id is resolved per identity (rehearsal or production) at load time
  (`docs/04` §2.7).
- Parent not found → `ERROR` (`ORPHAN_REFERENCE`). FK `NULL` → `NULL` (if the field is required,
  `REQUIRED_MISSING`).
- If the lookup in V returns **more than one** record → `ERROR` (`KEY_CONFLICT`).
- **V is not queried in GATE 3** (H-103): `in_v` and `b_then_v` read `v_lookup/<object>/<field>`, frozen in
  GATE 2 with its hash in the plan (`docs/20` §2, §8). GATE 4.5 and GATE 5 re-verify it per identity; a
  parent that no longer exists is held (`load_hold = REF_UNRESOLVED_IN_V`); B does not change.

### 17. `explode`

| Parameter | Values |
| --- | --- |
| `separator` | Non-empty literal string |
| `on_empty` | `one_null_row` (default) · `no_rows` |
| `dedupe` | `false` (default) · `true` |

- One row of A produces one row of B per element, with index `0..n−1` in order of appearance
  (`__src_idx`). The other fields are repeated.
- `NULL`/`EMPTY`: `one_null_row` emits one row with the field `NULL`; `no_rows` emits none and the row of A
  gets the disposition `exploded_empty` (`docs/03` §2.1).
- `dedupe = true` removes duplicates, keeping the first occurrence.
- At most **one** `explode` per destination object. It is applied at the end of the batch.

---

## 2. Sending to the destination and reading back (`wire_encode` / `readback_normalize`)

> **Origin (H-62).** The destination transforms what it receives (precision, zone, list order). Without a
> written rule, GATE 5.5 would produce thousands of false `READBACK_MISMATCH`, or worse, accept real
> differences.

Each contract field type declares two functions, with vectors:

| Function | What it does |
| --- | --- |
| `wire_encode(INTERP value, field) → text/JSON` | How it is serialized for the destination |
| `readback_normalize(value read, field) → INTERP value` | How what is read is converted to compare it with B |

GATE 5.5 compares `interp_encode(B)` with `interp_encode(readback_normalize(read))`. If the destination's
precision is lower than B's, **the plan does not compile** (checked by `docs/04` §2.9 against
`Field.precision`): the loss is resolved earlier, with a declared `cast` (`to = decimal` with `scale`, or
`to = instant` with `time_unit`, §3), not at load time. Previously there was no operation to reduce the
precision of an instant, so no DateTime towards Veeva compiled (H-110, H-139).

Veeva behaviour confirmed by the round-4 research is marked "confirmed" (sources in `docs/09`); the rest stays
⚠️ unverified (spike). **The "In Vault objects" column and §2.1 apply to `sink_vault_objects` only
(H-240).** The Vault EDC formats are in §2.3 and the EDC readback in §2.4.

| INTERP value | Generic sending | In Vault objects (`sink_vault_objects`) |
| --- | --- | --- |
| `NULL` | empty field / `null` | empty field (⚠️ unverified) |
| `EMPTY` | If `Field.distinguishes_empty`: `""`; otherwise **the plan requires** a declared `null_map(empty_as = null)` | Vault does not distinguish empty from null (⚠️ unverified) |
| `WHITESPACE` | Same as TEXT; if the destination trims, the plan requires a declared `trim` | Vault Loader trims leading and trailing whitespace (confirmed); whether the REST API trims is a spike item (H-221) |
| `SENTINEL` | **Never sent**: the plan must convert it (`null_map(to = null)` or `map_enum`) before the end; if it remains, it does not compile | — |
| DECIMAL / INTEGER | Canonical form of `cast → text` | Read back padded to the field's scale (confirmed, H-216); maximum digits not documented (⚠️ unverified, spike) |
| DATE | `YYYY-MM-DD` | `YYYY-MM-DD` (confirmed) |
| INSTANT | ISO-8601 with offset; if `tz_semantics = UTC`, in `Z` | Stored in UTC, `YYYY-MM-DDTHH:MM:SS.sssZ`, milliseconds (confirmed, H-216); stored precision ⚠️ unverified |
| BOOLEAN | `true` / `false` | Lowercase `true` / `false` (confirmed, H-216) |
| LIST | Elements in canonical order, separated as the destination requires | Value names separated by commas (⚠️ unverified: the multi-value picklist format for object records is a spike item) |
| REFERENCE | Id resolved per identity, or reference notation by unique field | `<field>.<match_field>`, i.e. the reference field followed by the parent's unique field, e.g. `visit__v.external_id__v` (confirmed, H-214; `docs/09`); on raw objects the parent reference is by `id` (`docs/09`) |

### 2.1 `readback_normalize` for Vault objects (H-216; `sink_vault_objects` only, H-240)

> **Origin (H-216).** Veeva changes what it returns: it trims text (at least through Loader), pads numbers to
> the field's scale, stores DateTime in UTC and returns lowercase booleans. Without these rules GATE 4.5 and
> GATE 5.5 would report false mismatches.

| Field type | `readback_normalize` rule |
| --- | --- |
| Text | **Whitespace trimming:** for a field whose destination trims, the plan already sent a trimmed value (declared `trim`, table above); `readback_normalize` applies the same `trim` (code points of §0.3) to the value read before comparing |
| Number | **Scale padding:** the text read (`7.20` for `7.2` with scale 2) is parsed with the field's `decimal_scale` into DECIMAL, or into INTEGER if the field has no decimals (`docs/02` §A.4.1 rule 6b), so the padding disappears in the canonical encoding |
| DateTime | **UTC:** the value read is parsed as an INSTANT with offset 0. For a field with `tz_semantics = Local`, B's value is compared after moving it to offset 0 (the same instant); its original offset stays in B and in the RAW shadow |
| Yes/No | **Lowercase booleans:** only `true` / `false` are accepted; an empty value is `NULL`; anything else is `READBACK_MISMATCH` |

- **Readback queries** use VQL **`CONTAINS`** for value lists (never `IN`), in batches sized to the
  50,000-character POST limit, with at most 5 concurrent queries, resuming from the last key and never from a
  cursor (details in `docs/09`, H-216).
- **Read-after-write consistency is unverified.** A mismatch is retried with backoff before it becomes
  `READBACK_MISMATCH` (H-216).

### 2.2 Over-long values (H-221)

- The contract field lengths (for example, Long Text up to 32,000 characters, Rich Text up to 32,000
  plain / 64,000 with HTML) come from the **contract snapshot** (`docs/05` §1), never from constants in the code.
- A value whose canonical text is longer than its contract field is **never truncated**: its row is
  **T5 (`LENGTH_EXCEEDED`) before the load** (`docs/06` §3) and is not sent.
- Whether the REST API (not Loader) trims or truncates text is a spike item (`docs/09`).
- **Vault EDC (H-226):** the length of a `Text` item comes from the design (`ItemDef.length`,
  `docs/05` §1.6.4), with the same rule: never truncated, T5 `LENGTH_EXCEEDED`.

### 2.3 Value formats for Vault EDC items (H-226)

> **Origin (H-226).** The EDC sinks send item values, not object fields. The public Clinical Data API
> documents how each item type is set ("Setting Data by Item Type", `docs/23` §4), and the public Migrator
> help documents the package files. This table is `wire_encode` for `sink_edc_api` and
> `sink_edc_migrator_package`. Facts marked "public docs" come from `docs/23` §4; the rest is ⚠️ unverified.

| Item type (`docs/05` §1.6.2) | INTERP in B | `wire_encode` | Source of the rule |
| --- | --- | --- | --- |
| `Text` | TEXT | UTF-8, NFC, **hyphen-minus only** (`cast(hyphens = to_hyphen_minus)`, §3), length ≤ `ItemDef.length` | Public docs (UTF-8; hyphen-minus) |
| `Number` | INTEGER or DECIMAL at the item's scale | Canonical form of `cast → text` (§3.1), `.` as decimal point, exactly the item's scale | Public docs (precision from the design); the exact text the API accepts for trailing zeros ⚠️ unverified |
| `UnitCodelist` | value: INTEGER/DECIMAL · unit: TEXT | The value as `Number`, and the **unit code** as a separate value (§12) | Public docs (value + unit code) |
| `Date` | DATE | `yyyy-MM-dd` | Public docs |
| `Date` with `unknown_parts` | TEXT, partial-date grammar | `yyyy-MM-dd` with `UN` for the unknown day, or day and month (`2019-06-UN`, `2019-UN-UN`) | Public docs (`UN`); which combinations are accepted ⚠️ unverified (§4.1) |
| `DateTime` | INSTANT at offset 0 | `yyyy-MM-ddTHH:mm:ssZ` (UTC, `Z`); a fraction only if the item's precision needs it | Public docs (`Z`); stored precision ⚠️ unverified: the plan reduces it with `cast(to = instant)` (§3) |
| `Time` | TEXT `HH:mm` | `HH:mm`, 24-hour | Public docs |
| `Codelist` | TEXT | The **code**, never the label (§7) | Public docs |
| `Checkbox` | BOOLEAN | `true` / `false`, lowercase | Public docs |
| any | `NULL` | Blank value (empty CSV cell; API: item value empty) | ⚠️ unverified (spike) |
| any | `EMPTY` | Not sent: EDC items are treated as `distinguishes_empty = false`, so the plan requires `null_map(empty_as = null)` | CRUCIBLE rule |
| any | `SENTINEL`, `ERROR` | Never sent (§0.1, `docs/02` §A.4.1 rule 3b) | CRUCIBLE rule |
| — | `LIST`, `REFERENCE`, `BINARY` | Not valid for an EDC item: the plan does not compile | CRUCIBLE rule |

- **Encoding.** Package files and API payloads are UTF-8 (public docs). CRUCIBLE writes no byte-order mark;
  whether one is tolerated is ⚠️ unverified. A source text that did not decode is already `RAW_BYTES` with
  `ENCODING_INVALID` (`docs/02` §A.3.1 rule 5) and never reaches the sink.
- **Line breaks and CSV quoting** in the Migrator package follow RFC 4180 with `\n` kept inside quoted
  values; the exact column layout of the Migrator templates is ⚠️ unverified (`docs/19` §12.5) and is
  declared as configuration of `sink_edc_migrator_package` (`docs/23` §5.1), never hard-coded.
- **Nothing is changed at load time.** Every format rule above is reached by declared operations in GATE 3;
  `wire_encode` only serialises. A value that does not fit is T5 before the load, never repaired by the
  sink.

### 2.4 `readback_normalize` for the study data extract (H-230)

> **Origin (H-230).** The vendor's migration reports give counts only. Value-level reconciliation is
> CRUCIBLE's core value: after the load, the casebook data is read back with the **study data extract**
> (CSV or SAS) and the **audit trail export** (public docs, `docs/23` §8) and compared item by item with B.
> `readback_normalize` turns each value read into the INTERP value of the item's type, so the comparison
> of §2 (`interp_encode(B)` against `interp_encode(readback_normalize(read))`) works unchanged.

**Keys.** Each row of the extract is placed by its **structural key** (`docs/02` §B.10): site, subject,
event group and sequence, event, form and sequence, item group and sequence. The extract's column layout
(which columns hold the hierarchy and the sequences, whether codes or labels are exported) is ⚠️ unverified
for each release; it is declared as configuration of the readback adapter, with vectors, and a change in it
is a contract change. A value read whose structural key does not exist in B is `READBACK_MISMATCH`
(unexpected data, e.g. from a pre-existing casebook or a derivation); a B value missing from the extract
is also `READBACK_MISMATCH`.

| Item type | `readback_normalize` rule |
| --- | --- |
| `Text` | CSV: decode UTF-8; SAS: decode with the encoding declared in the dataset header. Normalise to NFC. No trim unless the target is shown to trim (⚠️ unverified); if it does, the same rule as §2.1 applies |
| `Number`, unit value | CSV: parse the text with the item's scale into DECIMAL, or INTEGER for scale 0 (`docs/02` §A.4.1 rule 6b), so trailing zeros disappear. SAS: the numeric is binary64; it is converted with the **exact algorithm of §0.5.1** at the item's scale with `HALF_EVEN`. SAS missing values (`.`, `._`, `.A`–`.Z`) → `NULL` |
| `Date` | CSV: `yyyy-MM-dd` → DATE. SAS: a date numeric counts days from 1960-01-01 → DATE; a character date → as CSV |
| `Date` with `unknown_parts` | Read as text and validated against the partial-date grammar (§4.1) → TEXT. If the extract gives an imputed or numeric value for a partial date, it is **not** normalised away: it is `READBACK_MISMATCH` for review (⚠️ unverified behaviour, spike) |
| `DateTime` | Parsed as an INSTANT and compared at offset 0. SAS: a datetime numeric counts seconds from 1960-01-01T00:00:00; the zone of the extract is ⚠️ unverified and declared in the readback adapter |
| `Time` | Text `HH:mm` → TEXT. SAS: seconds since midnight → `HH:mm` if the seconds are zero; otherwise `READBACK_MISMATCH`. ⚠️ Open: how the extract encodes Time is unverified (I20, `docs/23` §12); and a SAS time numeric in a **source** dataset has no parse rule of its own (unlike `sas_date_1960` and `sas_datetime_1960`), so until one is added such a column feeding a Time item is T5 `TYPE_MISMATCH` (H-243) |
| `Codelist`, unit code | Compared as the **code**. If the extract exports only the label, the label is mapped back to the code through the design's codelist, and only when labels are unique in that codelist; otherwise the value is reported as not verifiable (`READBACK_MISMATCH`, flagged), never assumed equal |
| `Checkbox` | `true` / `false` → BOOLEAN; a SAS numeric `1` / `0` only if the readback adapter declares it; empty → `NULL`; anything else → `READBACK_MISMATCH` |

- **No hyphen normalisation on readback.** B already holds hyphen-minus (§3); a Unicode hyphen read back is
  a real difference.
- **Classification (H-229).** A difference on an item that a rule of the design writes (`RuleDef.writes`,
  `docs/05` §1.6.5) is classified as a **rule effect** (`RULE_EFFECT`), not a migration difference; system
  queries created by rules are counted apart. Without an SDS, unexplained differences are flagged for
  review, never accepted silently (`docs/23` §9).
- Besides values, GATE 5.5 compares **counts per hierarchy level** and **attribute counts** (locked,
  frozen, signed) from the extract and the audit trail export (`docs/23` §8).
- **Read-after-write.** For `sink_edc_api`, a mismatch is retried with backoff before it becomes
  `READBACK_MISMATCH`, as in §2.1. For `sink_edc_migrator_package` the extract is taken after the vendor's
  load has finished, so no retry applies.
