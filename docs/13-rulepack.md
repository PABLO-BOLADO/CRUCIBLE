# 13 — Rulepack: format and automatic draft (D-5)

> **Origin of this document.** The original brief spoke of *"plugging in study databases quickly"*.
> However, each study needs a different rulepack (date formats, units, sentinels). If it has to be written
> from scratch, the friction is days. This document closes deviation D-5 with a **draft generator**.

---

## 1. What a rulepack is

A **versioned, content-addressed** set of rules that state:

- which value shapes exist (dates, numbers, units, codes);
- which sentinels mean "no data";
- which enum synonym tables exist;
- which ranges the human declared.

**The rules are data, not code.**

---

## 2. Format

### 2.1 Where it lives: in the project, under the data root, encrypted (H-59, H-179)

A study rulepack **contains PHI**: sentinels and ranges taken from the data, value sets in `enums.toml`,
real examples from the draft (§6.3) and the per-rule corpus (§8). Therefore:

- Rulepacks and drafts live **in the project, under the data root**, in
  `C:\CRUCIBLE-data\projects\<p>\rulepacks\` (`docs/14` §4, `docs/22` §1), and each file is **encrypted**
  with the data key (`.age`), like the extract and B (H-179).
- **Never** in the source-code folder: that folder is on OneDrive and in git, and the G10 hooks only
  filter by extension and pattern (`docs/14` §3). Neither the rulepack nor the draft is synchronized or
  versioned in git.
- The CLI does not allow choosing the output path: it is always the project's, under the data root.
- The `default` rulepack (§9), which only carries generic shapes with no patient data, is the exception: it
  ships with the program. The **source-profile rulepacks** (§10) and the **mapping templates** (§11) are
  also free of patient data and live in the template library (`docs/24` §4), outside any project (H-224,
  H-227).
- Only the rulepack's **hash** enters the plan and the exported evidence, never its content.

> **Origin (H-59).** The draft used to be written to `--out rulepacks/borrador/`, a path relative to the
> source-code folder, which is on OneDrive and in git: the real examples of `REVIEW.md` left the machine.
>
> **Origin (H-179).** Round 3 still used a global `C:\CRUCIBLE-data\rulepacks\` while `docs/22` §1.3 used
> the project folder. Rulepacks are project-scoped: `projects\<p>\rulepacks\`, drafts in
> `projects\<p>\rulepacks\drafts\`.

### 2.2 Structure

Under `C:\CRUCIBLE-data\projects\<p>\rulepacks\` (each file encrypted):

```
rulepacks/<name>/<version>/
  manifest.json          → { name, version, rules: [{id, b3}], order: [...] }   (BLAKE3 digest, like the whole project)
  rules/
    001-date-iso.toml
    002-date-dmy.toml
    003-date-mdy.toml
    010-number-decimal.toml
    020-unit-measure.toml
    …
  units.toml             → canonical unit map
  sentinels.toml         → list of null sentinels
  enums.toml             → enum synonym tables
  ranges.toml            → ranges declared by the human
  subject_shapes.toml    → subject shapes the study declares (optional, §3.4)
  corpus/<id>.jsonl      → the rule's corpus, if it has one (§8.1)
rulepacks/drafts/<id>/   → drafts produced by the generator (§6.3)
```

---

## 3. A rule

```toml
id          = "date-dmy"
version     = 1
class       = "date"
priority    = 200                     # lower = tried first
detect      = { kind = "regex", pattern = "^(0[1-9]|[12][0-9]|3[01])[/.-](0[1-9]|1[0-2])[/.-](\\d{4})$" }
parse       = { kind = "date", order = "dmy" }
ambiguity   = { conflicts_with = ["date-mdy"], on_conflict = "REPORT" }
locale      = "es-ES"
shape_total = false                   # true if the result depends only on the shape (docs/04 §1.5.1)
```

### 3.1 Determinism rules

- **The order is ascending `priority`.** Ties are broken by **`id` in byte order**. Without this, the
  rulepack is not deterministic.
- **`ambiguity.conflicts_with` is what feeds the ambiguity census** that forbids auto-approval (see
  `docs/08` §6).
- **`locale` is mandatory** in rules that depend on it (dates, numbers).

### 3.2 Date rules with unknown parts (H-226)

Legacy EDC exports carry partial dates. A rule reads them only if it says which tokens mean "unknown" and
which parts may be unknown; `parse_date(partial = un)` then produces the Vault EDC form `yyyy-MM-UN` or
`yyyy-UN-UN` (`docs/21` §4.1).

```toml
id             = "date-dmy-un"
version        = 1
class          = "date"
priority       = 190
detect         = { kind = "regex", pattern = "^(0[1-9]|[12][0-9]|3[01]|UN|UNK)/(0[1-9]|1[0-2]|UN|UNK)/(\\d{4})$" }
parse          = { kind = "date", order = "dmy", unknown_tokens = ["UN", "UNK"], unknown_parts = ["day", "month"] }
ambiguity      = { conflicts_with = ["date-mdy-un"], on_conflict = "REPORT" }
locale         = "en-GB"
shape_total    = false
```

- `unknown_parts` lists the parts that may be unknown; unknown parts must be trailing in the target form
  (an unknown month with a known day is `ERROR`, `docs/21` §4.1).
- A token such as `00` is "unknown" only if the rule lists it; otherwise `00/06/2019` is a non-existent
  date (`OUT_OF_RANGE`).
- These rules ship in the source-profile rulepacks (§10) and get their own corpus (§8.1), including the
  B_poor partial-date defects (`docs/25` §4.1).

### 3.3 SAS date and datetime values (H-224)

SAS stores dates as numbers (days since 1960-01-01) and datetimes as seconds since 1960-01-01T00:00:00.
They are captured as numbers (`docs/02` §A.3.1 rule 4f), like Excel serials, and converted with
`parse_date(rules = [sas_date_1960])` or `parse_timestamp(rules = [sas_datetime_1960])` (`docs/21` §4,
§5). The variable's SAS format (`DATE9.`, `E8601DA.`) is metadata that the GATE 1 profile shows and the
draft generator (§6) uses to propose the rule; it is never applied silently by the connector.

### 3.4 Declared subject shapes (`subject_shapes.toml`)

Some studies have more than one legitimate shape for a subject identifier (for example a site with
fewer than ten patients, `IST-7-00001`, next to `IST-11-00001`). Without a declaration, GATE 3 and the
event-table check flag every subject that is not the dominant shape as `TYPE_MISMATCH`.

The optional file `subject_shapes.toml` declares the shapes the study accepts, with each digit as `#`:

```toml
shapes = ["IST-###-#####", "IST-##-#####"]
```

- If the file is present and the list is not empty, a subject whose shape is not in the list is a
  defect (`drafts_defect_subject` at GATE 3, `TYPE_MISMATCH` in the event table). Subjects whose
  shape is listed are accepted, whatever the dominant shape of the extract is.
- If the file is absent, the dominant shape rule still applies (a subject whose shape is not the one
  most subjects have is flagged).
- The file is part of the rulepack content hash, like every declared file (§8), so a change to the
  declared shapes changes the rulepack digest and the contract snapshot.
- The Python verifier reads the same file with the same semantics.

---

## 4. `sentinels.toml`

```toml
[global]
values = ["NA", "N/A", "NULL", "null", "desconocido", "unknown"]

[global_pending]                      # proposed, NOT applied until approved one by one
values = ["-", "9999"]                # they may be real values

[per_column]
"LB.H" = ["-1", "999"]                # column qualified as object.letter (XP-301: LB.H = LBORRES)
```

- **The empty string `""` is not a sentinel** (H-20): in the interpreted layer it is `EMPTY` (`0x01`),
  distinct from `NULL` and from `SENTINEL` (D11). If a study uses `""` for "no data", it is declared with
  the `null_map` operation on the column, explicitly and visibly in the plan.
- **Columns are qualified** as `object.letter` (or `object.name` if it is unique): a bare `col_17` was
  ambiguous across tables.
- The comparison with a sentinel is made on the **exact RAW value** (no trim), unless the `trim` step comes
  earlier in the plan.
- Each `global_pending` sentinel is decided **one by one** with `crucible rulepack sentinel decide` (form in
  `docs/14` §1), or on the Rulepack screen (`docs/10`); there is no bulk approval (H-179).

> **The list is explicit, never inferred.** It is the no. 1 source of silent corruption in medical data: a
> `999` may be "unknown" or a real value. The human declares it.

---

## 5. `ranges.toml` (what the human declares)

```toml
[[range]]
column = "DM.L"             # XP-301: BRTHDAT, date of birth (H-254)
min    = "1900-01-01"
max    = "2026-12-31"
on_violation = "PATTERN"    # groups as a pattern, not as an individual error

[[range]]
column = "VS.T"             # XP-301: WEIGHT (item VSORRES_WEIGHT), after conversion to kg
min    = "20"               # exact decimal as a STRING: never float (D13)
max    = "300"
unit   = "kg"
on_violation = "PATTERN"    # XP-301: pattern P-025, 9 cells outside [20, 300] kg
```

> **This is what separates "out of the rulepack's range" from "clinically impossible".** The tool has no
> opinion on medicine: it applies the ranges the human declared. If a study has a weight of 300 kg, it is
> the human who decides whether it is plausible, not the program.

---

### 5.1 `units.toml` — exact conversion

```toml
[[unit]]
canonical = "mmol/L"
from      = "mg/dL"
analyte   = "glucose"         # the factor depends on the analyte
factor    = "0.0555"          # exact decimal as a string
scale     = 2                 # scale of the result
rounding  = "HALF_EVEN"
```

```toml
[[unit]]
canonical = "kg"
from      = "lb"
analyte   = "body_weight"     # XP-301, pattern P-024: weight recorded in pounds at 3 sites
factor    = "0.45359237"      # exact by definition
scale     = 1                 # the precision of the VS.VSORRES_WEIGHT item in the design (docs/25 §2.3)
rounding  = "HALF_EVEN"
```

- Factors are **exact decimals**, never float. The result's scale and rounding are declared: a unit
  conversion is an operation **with declared loss** (P1).
- If a conversion depends on the analyte and the column does not identify it, there is no automatic
  conversion: the operation gives `ERROR` (`AMBIGUOUS_FORMAT`, `docs/21` §12) and, without a policy that
  resolves it, the row is **T5** (`docs/06` §3). With an approved policy (e.g. "in this column the analyte
  is glucose") it would be T3. This document used to say just T3 and `docs/21` said T5 (H-122).

## 6. The draft generator (D-5 in action)

```
crucible rulepack draft --project <p> --from-profile <extract_hash>
```

- `--from-profile` takes the **extract** (`extract_hash`), not a run: the profile is GATE 1's and lives in
  `extracts\<extract_hash>\profiles\` (`docs/20` §8), before any run exists. The signature is the one of
  `docs/14` §1, which is authoritative (H-179); an earlier version of this document said `<run>`.
- **There is no `--out`:** the output is fixed, the project's `rulepacks\drafts\<id>\`, under the data
  root and encrypted (§2.1).
- Capability `PLAN_PROPOSE`.

### 6.1 What it produces

From the GATE 1 profiling, it **proposes**:

| Detects | Proposes |
| --- | --- |
| Observed date shapes (with their frequency) | `date-*` rules with their `priority` and conflicts |
| Number shapes (`1.234,56`, `1,234.56`) | Number rule with locale |
| `value unit` patterns (`7.2 mmol/L`) | `unit-*` rules |
| Values that appear often and look like "no data" | Sentinel candidates (**marked as draft**) |
| Low-cardinality columns | Enum candidates, with their value set |
| Highly unique columns | Natural key candidates |

### 6.2 Draft rules

- **Every generated rule has `draft = true`.**
- **A draft is never applied without human approval.** A wrongly promoted rule is exactly blind spot R61
  (a `dmy` date read as `mdy`).
- For each rule, the draft includes **real examples** of values it covers and does not cover.
- It is promoted with `crucible rulepack promote --project <p> --draft <id>` (signature, including how the
  rules to promote are selected — some or all — in `docs/14` §1; H-179), capability `RULEPACK_PROMOTE`,
  Supervisor role. Each promoted rule gets `draft = false` and a `RULEPACK_PROMOTED` event with its
  author; the promoted rulepack receives a new version and hash.
- **`promote` requires a corpus per rule (H-119)**, or declares its absence: see §8.1.
- The `global_pending` sentinels are approved **one by one** (`crucible rulepack sentinel decide`, §4);
  never in bulk.

### 6.3 Output

```
C:\CRUCIBLE-data\projects\<p>\rulepacks\drafts\<id>\       (each file encrypted, .age)
  manifest.json          → draft: true
  rules/*.toml           → each with draft = true
  REVIEW.md              → readable report: what it proposes and why (contains real examples: PHI)
```

The `REVIEW.md` is read on the Rulepack screen of `docs/10`, which decrypts it in memory; it is not opened
with an external editor.

---

## 7. Lifecycle of a rulepack

```
draft  →  reviewed  →  approved (hash in the plan)  →  used
                     ↘  modified  →  new hash  →  invalidates approvals
```

- The rulepack's hash **enters the plan**. The plan names the rulepack with
  `crucible plan propose --rulepack <name@version>`; without `--rulepack`, the **latest promoted version**
  is used (H-179; form in `docs/14` §1). A draft is never used by a plan.
- **Changing a rule invalidates the approvals** of the affected blocks. This is intended, not a risk.
  Which artifacts become `STALE`, which gates are repeated and which sign-offs are signed again is stated
  by the impact matrix of `docs/22` §5 (H-107).
- **A rulepack is never edited in place** once it is in an approved plan: a new version is created.

---

## 8. Rulepack validation (CI)

`tests/rulepack/` contains a **golden corpus per rule** with the expected result per locale.

- If a new rule does not pass the corpus, **the rulepack does not load**.
- The corpus includes the ambiguous cases: `01/02/2024` must produce a **declared ambiguity**, not an
  arbitrary result.
- This is the first of the three barriers against the NP5 blind spot (`docs/08` §6).

### 8.1 Corpus of study rulepacks (H-119)

The corpus of `tests/rulepack/` serves the `default` rulepack, which is validated in CI. But the
`clinical-<study>` rulepacks are generated and promoted **in production** (§6), where there is no CI and no
corpus. Therefore:

- Each rule of a study rulepack may carry its **own corpus**, inside the rulepack
  (`corpus/<rule id>.jsonl`): input values and expected result, including the ambiguous ones. Since they
  are real values, it is **encrypted** with the rest of the rulepack (§2.1).
- `crucible rulepack promote` **runs** the corpus of each rule it promotes. If a rule fails its corpus, it
  is not promoted.
- A rule **without a corpus** can be promoted, but it stays marked "no corpus" and the run report lists it
  as such (`docs/20` §6). That way nobody mistakes a tested rule for an untested one.

---

## 9. Rulepacks per domain

| Rulepack | Content |
| --- | --- |
| `default` | Multi-format dates, numbers, common units, comparators, blood pressure, ICD/LOINC codes (shape), identifiers, booleans, text |
| `rave`, `inform`, `generic_odm`, `generic_csv` | **Source-profile rulepacks** (H-224): the shapes typical of one legacy system's exports (§10). No patient data |
| `clinical-<study>` | Study-specific: own formats, own units, own sentinels. Drafted **from the study's source-profile rulepack** (§10.2) |

> The rulepack **format** is closed. The **content** per study is written (or generated as a draft) for
> each migration.

---

## 10. Rulepacks per source profile (H-224)

> **Origin (H-224, H-227).** With a backlog of about 170 studies from a few legacy systems, writing each
> study's rulepack from the `default` one repeats the same work. A **source-system profile** bundles a
> source adapter, a **default rulepack** and a **mapping template** (§11) for one legacy system. Its
> rulepack is described here; the profile as a whole and its place in the portfolio are in `docs/24` §4.

### 10.1 The four profiles

| Profile | Source adapter (`docs/04` GATE 1) | What its rulepack carries | Status |
| --- | --- | --- | --- |
| `rave` | ODM 1.3.2 `ClinicalData` and/or SAS datasets exported from Medidata Rave | Date shapes and partial-date tokens of Rave exports, Rave-specific null markers, vendor query extensions | Layout ⚠️ **unverified** (no access): every shape is configuration with a corpus, never hard-coded |
| `inform` | ODM 1.3.2 and/or SAS or CSV exported from Oracle InForm | The same, for InForm exports | Layout ⚠️ **unverified** (no access), as above |
| `generic_odm` | CDISC ODM 1.3.2 `ClinicalData` with `AuditRecord`, `Signature`, `Annotation` | The ODM data types as defined by the public standard (ISO 8601 `date`, `time`, `datetime`; `partialDate` and the other partial and incomplete types); `IsNull` handling (`docs/02` §B.11) | Public standard (CDISC ODM 1.3.2) |
| `generic_csv` | CSV, and SAS XPT v5/v8 or `sas7bdat` datasets | `default` shapes plus SAS dates and datetimes (`sas_date_1960`, `sas_datetime_1960`, §3.3) and SAS special missing values as sentinel candidates (`docs/02` §A.3.1 rule 4e) | Public formats |

Study XP-301 uses `generic_odm` for its ODM audit trail and signatures, with SAS datasets for the values
(`docs/10` §0.3).

### 10.2 How a profile rulepack is used

- **One rulepack per plan stays the rule.** There is no layering at run time: the study rulepack
  `clinical-<study>` is a new rulepack that **copies** the profile rules it needs, each with its id, version
  and digest. The plan names one rulepack and one hash (§7).
- **The draft generator starts from the profile (§6).** For a study with a declared source profile, the
  draft contains the profile's rules first, with their corpus, marked as coming from the profile; the
  rules proposed from the GATE 1 profile are added after them with `draft = true`. A profile rule that no
  column uses is left out of the draft and listed in `REVIEW.md`.
- **Promotion of the study rulepack is unchanged** (§6.2, §8.1): profile rules arrive already promoted, but
  they are re-run against the study's own corpus when one exists.
- **The profile rulepack contains no patient data.** Like `default`, it carries shapes only; its corpus is
  built from the open and synthetic test sets (A_control, B_poor, C_massive; `docs/25` §10), never from a
  study. That is why it may live outside a project, in the template library (`docs/24` §4); a value from a
  real study is never copied into it.
- **Versioned and promoted like any rulepack:** `crucible rulepack promote`, capability
  `RULEPACK_PROMOTE`, Supervisor, event `RULEPACK_PROMOTED`. A new version of a profile rulepack does not
  change any study rulepack already promoted: a study picks it up only when its rulepack is re-drafted, and
  then the impact matrix of `docs/22` §5 applies (§7).

---

## 11. Mapping template library (H-227)

> **Origin (H-227).** Mapping was rebuilt from scratch for each study. A **mapping template** is a
> reusable, versioned mapping from one source profile's datasets and columns to a standard form set
> (CDASH-aligned) of Vault EDC item definitions. GATE 2 proposes the mapping **from the template first**,
> then scores what the template does not cover; sign-off 1 reviews the **diff against the approved
> template**, not the whole mapping.

### 11.1 Format: `crucible.mapping_template.v1`

A template is a JCS manifest (`docs/02` Part C), content-addressed like a rulepack. The full schema is in
`docs/20`; the essential shape, with entries for study XP-301's forms `DM`, `VS` and `LB`:

```jsonc
{
  "schema": "crucible.mapping_template.v1",
  "template": "generic_odm/cdash-core",      // id generic_odm/cdash-core@3 = <profile>/<name>@<version> (docs/24 §4.3)
  "version": 3,
  "source_profile": "generic_odm",           // rave · inform · generic_odm · generic_csv
  "form_set": "cdash-core",                  // standard form set, CDASH-aligned
  "rulepack": "generic_odm@4",               // the profile rulepack its operations rely on (§10)
  "structure": [                             // where each source dataset goes in the casebook
    { "dataset": "DM", "form": "DM", "item_group": "DM",
      "event": { "constant": "SCR" }, "event_group": { "constant": "SCR" } },
    { "dataset": "VS", "form": "VS", "item_group": "VS",
      "event": { "column": "VISIT", "map_enum": "visit_to_event" } },
    { "dataset": "LB", "form": "LB", "item_group": "LB", "union_tag": "LB",
      "event": { "column": "VISIT", "map_enum": "visit_to_event" },
      "sequence": { "level": "item_group", "order_by": ["LBDAT"], "design_order": "LBTESTCD" } }
  ],
  "entries": [                               // columns by NAME: a template is study-independent
    { "source": { "dataset": "DM", "column": "BRTHDAT" }, "target": { "form": "DM", "item": "BRTHDAT" },
      "ops": [ { "op": "trim" }, { "op": "parse_date", "rules": ["date-dmy-un"], "partial": "un" } ] },
    { "source": { "dataset": "DM", "column": "SEX" }, "target": { "form": "DM", "item": "SEX" },
      "ops": [ { "op": "map_enum", "table": "sex_to_code" } ] },
    { "source": { "dataset": "VS", "columns": ["WEIGHT", "WEIGHTU"] },   // value and unit inputs
      "target": { "form": "VS", "item": "VSORRES_WEIGHT" },
      "ops": [ { "op": "normalize_unit", "units": "units.toml", "analyte": "body_weight",
                 "scale": 1, "rounding": "HALF_EVEN" } ] },             // lb → kg (XP-301, P-024)
    { "source": { "constant": true }, "target": { "form": "VS", "item": "VSORRES_WEIGHT", "component": "unit" },
      "ops": [ { "op": "constant", "value": { "kind": "text", "v": "KG" } } ] }
  ],
  "enums": { "sex_to_code": { "Male": "M", "Female": "F", "Unknown": "U", "M": "M", "F": "F", "U": "U" } },
  "not_mapped": [                            // known gaps of the form set, declared once; hints for the triage, re-proved per study (H-249)
    { "dataset": "DM", "column": "AGE", "reason_code": "INTENTIONAL_DROP", "triage": "REDUNDANT" }
  ],
  "design_additions_seen": [                 // H-249: items added by approved design changes in earlier studies; never applied by the template
    { "dataset": "DM", "column": "ETHNIC_OTHER_TEXT", "added": { "form": "DM", "item": "ETHOTH", "type": "Text" } }
  ]
}
```

- **Columns by name, targets by design name.** A plan addresses columns by letter (`docs/02` §B.1); a
  template cannot, because it serves many studies. GATE 2 **binds** each entry to the study: the source
  column by name in the study's extract, the target by name in the study's design (`docs/05` §1.6).
- **No PHI.** A template carries structure, operations and code tables only (`Male → M`); it never carries a
  value taken from a study's data. The promotion review checks it.
- **A template never adds items (H-226, H-249).** An entry whose target is not in the study's design, or
  whose source column is not in the extract, is **not applicable** for that study: it is listed, and its
  source columns go to scoring and, if still unmatched, to the triage (`docs/23` §3.5); nothing is created
  in the design by the template (`docs/05` §1.7). A `not_mapped` entry is a hint: the triage re-proves its
  class on the study's rows, and a column that turns out `CLINICAL` follows the design change path. A
  **design addition seen** lets the team ask the study designer for the item before the study is built
  (`docs/24` §4).

### 11.2 Use at GATE 2 and sign-off 1

1. **Bind:** the template's applicable entries become mapping proposals with their declared operations.
2. **Score the rest:** the columns and items the template does not cover go through the normal scoring and
   assignment (`docs/04` §2.5–§2.6).
3. **Diff:** the proposal is shown at sign-off 1 as a diff against the template, in four groups: applied
   unchanged · changed for this study (each change needs a reason) · added by scoring · not applicable.
   The signer reviews the diff; entries applied unchanged were reviewed when the template was promoted.
4. The plan records the template's name, version and hash, so a later template change can be traced to
   every study that used it.

### 11.3 Lifecycle and promotion

```
draft  →  reviewed  →  promoted (PROMOTE_TEMPLATE)  →  used by studies
                    ↘  new version  →  new hash  →  impact on every study that uses it
```

- A template, or a change to it, is promoted by a **Supervisor** with capability **`PROMOTE_TEMPLATE`**,
  which records the event **`TEMPLATE_PROMOTED`** with the author, version and hash. The command form is
  in `docs/24` §10.
- **Promotion runs the golden tests:** the template is applied to the test sets that match its profile
  (A_control and B_poor, `docs/25` §8 and §10), and the expected outcomes must be reproduced. A template
  that fails them is not promoted.
- **A template is never edited in place** once a study uses it: a new version is created.
- **A new version re-evaluates every study that uses it** (H-227): the impact matrix of `docs/22` §5 says
  which artifacts become `STALE` and which sign-offs are signed again for each study; the portfolio view
  lists the affected studies (`docs/24` §4).
- Templates live in the template library with the profile rulepacks (`docs/24` §4), outside any project,
  because they contain no patient data.
