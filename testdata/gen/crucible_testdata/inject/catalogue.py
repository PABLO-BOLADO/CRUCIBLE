"""The defect catalogue of the random realistic injector (docs/25 §11).

Every kind declares:

* the columns it discovers from the package metadata (``package.json`` columns, labels and roles)
  and the XPT values themselves — never a per-set hard-coded column list;
* its default weight in the rate allocation (configurable with ``--weights``);
* the reason codes of docs/03 it should raise (empty with ``expected_detection =
  "none_in_taxonomy"`` when the closed taxonomy has no code for the case) and the expected outcome.
"""

from __future__ import annotations

from collections import OrderedDict

#: Order matters: systemic kinds run first; row-adding kinds run last and only pick clean rows.
KINDS: "OrderedDict[str, dict]" = OrderedDict(
    [
        (
            "subject_id_format",
            {
                "description": "Subject key leading zeros lost or separator changed (001-0007 -> 1-7)",
                "candidates": (
                    "DM.SUBJID values with '-' separators or digit segments with leading zeros; the "
                    "subject with the fewest rows is renamed consistently in every dataset, odm.xml "
                    "SubjectData and the legacy CSVs"
                ),
                "weight": 0.5,
                "expected_reason_codes": [],
                "expected_detection": "none_in_taxonomy",
                "expected_profile": None,
                "expected_outcome": (
                    "consistent subject key reformat in every dataset; loaded silently (no reason "
                    "code for subject-id format in docs/03); ORPHAN_REFERENCE only if one dataset "
                    "were changed"
                ),
            },
        ),
        (
            "date_format_site",
            {
                "description": "One whole site writes dates MM/DD/YYYY or DD/MM/YYYY instead of DD MON YYYY",
                "candidates": (
                    "char columns whose XPT values match DD MON YYYY (dates) in every dataset carrying "
                    "SITEID; the site with the fewest eligible date cells is converted as a whole"
                ),
                "weight": 1.0,
                "expected_reason_codes": ["AMBIGUOUS_FORMAT"],
                "expected_detection": "taxonomy",
                "expected_profile": "T3",
                "expected_outcome": (
                    "T3 AMBIGUOUS_FORMAT where day <= 12 and differs from the month (signed per-site "
                    "date policy); unambiguous cells are T1 after the site order"
                ),
            },
        ),
        (
            "partial_date",
            {
                "description": "Partial/unknown date: UN-UNK-2019, 2019-03 or UNK",
                "candidates": "char date columns (values matching DD MON YYYY, complete dates preferred)",
                "weight": 1.0,
                "expected_reason_codes": ["TYPE_MISMATCH"],
                "expected_detection": "taxonomy",
                "expected_profile": "T5",
                "expected_outcome": (
                    "T5 pending_decision TYPE_MISMATCH (partial date where the item does not allow "
                    "partial dates); T1 with a UN wire value where the column allows them"
                ),
            },
        ),
        (
            "impossible_date",
            {
                "description": "Impossible calendar date: 30 FEB 2019, 31 APR 2025, year 1900 or 2099",
                "candidates": "char date columns (complete DD MON YYYY values)",
                "weight": 1.0,
                "expected_reason_codes": ["OUT_OF_RANGE"],
                "expected_detection": "taxonomy",
                "expected_profile": "T5",
                "expected_outcome": "T5 pending_decision OUT_OF_RANGE, ERROR date; CORRECT from the source document",
            },
        ),
        (
            "future_date",
            {
                "description": "Date after the extraction (beyond the latest date of the package)",
                "candidates": (
                    "char date columns; the extraction reference is the latest complete date found in "
                    "the source package before injection"
                ),
                "weight": 1.0,
                "expected_reason_codes": ["OUT_OF_RANGE"],
                "expected_detection": "taxonomy",
                "expected_profile": "T5",
                "expected_outcome": (
                    "T5 pending_decision OUT_OF_RANGE when the date-range rule rejects dates after "
                    "extraction; otherwise loaded as written"
                ),
            },
        ),
        (
            "unit_swap",
            {
                "description": "Alternative unit with the value correctly converted (mg/dL<->mmol/L, lb<->kg, F<->C, in<->cm)",
                "candidates": (
                    "value/unit column pairs discovered from metadata, labels and units; the same row's "
                    "unit column must exist (weight kg/lb, height cm/in, temperature C/F, lab "
                    "LBORRES/LBORRESU for glucose or cholesterol tests). Exact factors: kg=2.2046226218 lb, "
                    "in=2.54 cm, C=(F-32)*5/9, glucose 18.01559 mg/dL per mmol/L, cholesterol 38.67"
                ),
                "weight": 1.0,
                "expected_reason_codes": [],
                "expected_detection": "none_in_taxonomy",
                "expected_profile": "T2",
                "expected_outcome": (
                    "T2 normalize_unit with an exact conversion back; without a unit rule the pair "
                    "loads as written (no reason code in docs/03)"
                ),
            },
        ),
        (
            "decimal_shift",
            {
                "description": "Decimal shift x10 or /10 (comma error), physiologically out of range",
                "candidates": (
                    "semantic numeric measurements only (weight, height, blood pressure, pulse, "
                    "temperature, age, BMI, body measures, lab LBORRES by test — never response codes "
                    "or counts); the chosen factor puts the value clearly outside its plausible range"
                ),
                "weight": 1.0,
                "expected_reason_codes": ["OUT_OF_RANGE"],
                "expected_detection": "taxonomy",
                "expected_profile": "T2",
                "expected_outcome": "OUT_OF_RANGE; T2 policy/amendment or T5 pending_decision",
            },
        ),
        (
            "decimal_comma",
            {
                "description": "Decimal comma ('7,5') instead of a decimal point ('7.5')",
                "candidates": "numeric-like char columns with values containing '.'",
                "weight": 1.0,
                "expected_reason_codes": ["TYPE_MISMATCH"],
                "expected_detection": "taxonomy",
                "expected_profile": "T5",
                "expected_outcome": "T5 pending_decision TYPE_MISMATCH; CORRECT to the decimal point",
            },
        ),
        (
            "out_of_range",
            {
                "description": "Physiologically impossible value (weight 700 kg, systolic 400, negative age)",
                "candidates": (
                    "semantic measurement columns only, by label/name and unit: weight, height, "
                    "systolic, diastolic, pulse, temperature (unit-aware: kg/lb, cm/in, C/F) and DM "
                    "age; never numeric response codes or counts"
                ),
                "weight": 1.0,
                "expected_reason_codes": ["OUT_OF_RANGE"],
                "expected_detection": "taxonomy",
                "expected_profile": "T5",
                "expected_outcome": "T5 pending_decision OUT_OF_RANGE (or T2 policy/amendment); CORRECT",
            },
        ),
        (
            "codelist_typo",
            {
                "description": "Typo, case, leading space or synonym in a text-coded value (Male, m, Femle, ' MALE')",
                "candidates": (
                    "text-coded char columns only (2-12 distinct text codes, or code-labelled test "
                    "codes such as LBTESTCD), excluding numeric codes/counts, keys, dates, units and "
                    "free text"
                ),
                "weight": 1.0,
                "expected_reason_codes": ["CODELIST_CODE_UNKNOWN"],
                "expected_detection": "taxonomy",
                "expected_profile": "T5",
                "expected_outcome": "T5 pending_decision CODELIST_CODE_UNKNOWN; signed map_enum or codelist extension",
            },
        ),
        (
            "whitespace",
            {
                "description": "Leading/trailing spaces or non-printable characters (space, tab, U+00A0)",
                "candidates": "non-empty free-text char columns (label terms/names/descriptions; not codes or dates)",
                "weight": 0.8,
                "expected_reason_codes": [],
                "expected_detection": "none_in_taxonomy",
                "expected_profile": None,
                "expected_outcome": (
                    "carried as written (T1) or trimmed by a policy/rulepack rule (T2); no reason "
                    "code in docs/03; a trailing tab is used because XPT v5 pads trailing spaces"
                ),
            },
        ),
        (
            "mojibake",
            {
                "description": "UTF-8 text read as cp1252 (Jose with accent -> JosÃ©, ug -> Âµg)",
                "candidates": (
                    "non-empty free-text char columns: cells with non-ASCII characters first; for ASCII "
                    "cells a plausible accented character (or 'µg'/'José') is inserted before the "
                    "mojibake, and the result must differ from the original without replacement chars"
                ),
                "weight": 0.8,
                "expected_reason_codes": [],
                "expected_detection": "none_in_taxonomy",
                "expected_profile": None,
                "expected_outcome": (
                    "valid UTF-8 carrying mojibake characters; carried as written (or ENCODING_INVALID "
                    "only if the bytes were cp1252, which is BP-03); no reason code for mojibake"
                ),
            },
        ),
        (
            "truncated_text",
            {
                "description": "Free text cut to 8 or 20 characters",
                "candidates": "non-empty free-text char columns with more than 8 characters",
                "weight": 0.8,
                "expected_reason_codes": [],
                "expected_detection": "none_in_taxonomy",
                "expected_profile": None,
                "expected_outcome": (
                    "loaded silently with the shorter value (the closed taxonomy has LENGTH_EXCEEDED "
                    "for too-long values, not for truncation)"
                ),
            },
        ),
        (
            "missing_required",
            {
                "description": "Empty value in a field required by the design",
                "candidates": (
                    "non-structural item columns whose label/name is required-like (consent/date/sex/"
                    "gender/age/term/result/name/dose) and that are non-empty in >=80% of rows"
                ),
                "weight": 1.0,
                "expected_reason_codes": ["REQUIRED_MISSING"],
                "expected_detection": "taxonomy",
                "expected_profile": "T5",
                "expected_outcome": "T5 pending_decision REQUIRED_MISSING; CORRECT (or QUARANTINE)",
            },
        ),
        (
            "visit_mislabel",
            {
                "description": "Visit with an unplanned name (Visit 2b, UNSCHED)",
                "candidates": (
                    "VISIT columns of lab-transfer datasets (and VISIT columns labelled 'visit name' "
                    "outside the structural key); values are replaced by Visit 2b or UNSCHED"
                ),
                "weight": 0.8,
                "expected_reason_codes": ["HIERARCHY_INCOMPLETE"],
                "expected_detection": "taxonomy",
                "expected_profile": "T5",
                "expected_outcome": (
                    "T5 HIERARCHY_INCOMPLETE pending_decision; POLICY assign_unscheduled places the "
                    "row in UNS when signed"
                ),
            },
        ),
        (
            "censored_lab",
            {
                "description": "Censored lab result near a quantification limit ('<0.5' where the value is below 1, '>1000' where it is high)",
                "candidates": (
                    "result columns of lab-transfer datasets (LBORRES/Result); comment-code pseudo-results "
                    "are excluded; lower censor only when original < 1, upper only when original >= 100 "
                    "with a limit below the original value"
                ),
                "weight": 0.8,
                "expected_reason_codes": [],
                "expected_detection": "none_in_taxonomy",
                "expected_profile": "T2",
                "expected_outcome": (
                    "T2 rulepack sentinel/censor handling (MAP_NULL below limit) or T5 pending_decision "
                    "TYPE_MISMATCH if the contract field is numeric; no censor reason code in docs/03"
                ),
            },
        ),
        (
            "timezone_shift",
            {
                "description": "Hour of a site shifted +/-1 h (DST) or expressed in UTC",
                "candidates": (
                    "numeric SAS datetime columns labelled date-time (LBDTM) and char time columns "
                    "(HH:MM, e.g. VSTIM); each site keeps one deterministic +/-1 h offset"
                ),
                "weight": 0.8,
                "expected_reason_codes": [],
                "expected_detection": "none_in_taxonomy",
                "expected_profile": None,
                "expected_outcome": (
                    "silent timestamp shift; T1 loaded with the shifted time (or the equal value if a "
                    "site-timezone conversion normalises it); no reason code in docs/03"
                ),
            },
        ),
        (
            "exact_duplicate",
            {
                "description": "Exact duplicate row appended to the end of its XPT",
                "candidates": (
                    "any dataset; a clean row is copied byte for byte (same RECORDID for CRF); the ODM "
                    "holds the record once and package.json rows is incremented"
                ),
                "weight": 1.0,
                "expected_reason_codes": ["DUPLICATE_ROW"],
                "expected_detection": "taxonomy",
                "expected_profile": "T5",
                "expected_outcome": "DUPLICATE_ROW; T5 -> signed SKIP (NO_INFORMATION) -> NOT_SENT",
            },
        ),
        (
            "key_conflict",
            {
                "description": "Same structural key (subject, visit, test) with another result",
                "candidates": (
                    "lab-transfer datasets with SUBJID, VISIT, LBTESTCD and a numeric-like result "
                    "column; a copy row is appended with the result nudged"
                ),
                "weight": 0.8,
                "expected_reason_codes": ["KEY_CONFLICT"],
                "expected_detection": "taxonomy",
                "expected_profile": "T5",
                "expected_outcome": "KEY_CONFLICT; T5 pending_decision -> CORRECT one row of the pair",
            },
        ),
        (
            "orphan_record",
            {
                "description": "Record of a subject key that is not in DM",
                "candidates": (
                    "rows of datasets with SUBJID (lab-transfer preferred); a copy is appended under a "
                    "subject key not present in DM (with a new RECORDID when the dataset has one)"
                ),
                "weight": 1.0,
                "expected_reason_codes": ["ORPHAN_REFERENCE"],
                "expected_detection": "taxonomy",
                "expected_profile": "T5",
                "expected_outcome": "ORPHAN_REFERENCE; T5 pending_decision -> CORRECT the subject key",
            },
        ),
    ]
)

DEFAULT_WEIGHTS: dict[str, float] = {k: float(v["weight"]) for k, v in KINDS.items()}


def catalogue_doc() -> list[dict]:
    """The catalogue as written to INJECTED.json (deterministic order)."""
    out = []
    for kind, entry in KINDS.items():
        out.append(
            {
                "kind": kind,
                "description": entry["description"],
                "candidate_columns": entry["candidates"],
                "weight": entry["weight"],
                "expected_reason_codes": list(entry["expected_reason_codes"]),
                "expected_detection": entry["expected_detection"],
                "expected_profile": entry["expected_profile"],
                "expected_outcome": entry["expected_outcome"],
            }
        )
    return out
