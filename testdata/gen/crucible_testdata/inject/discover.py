"""Metadata-driven candidate discovery for the injector (docs/25 §11).

Candidates are chosen by **semantics**, not only by the shape of the values:

* ODM metadata is read when the package carries it (``ItemDef/@DataType``, ``CodeListRef``,
  ``MeasurementUnitRef``). The ``generic_odm`` export layout of docs/25 §6.2 has no Define-XML
  section (only ``ClinicalData`` with history), so when those elements are absent the semantic
  layer uses the package metadata instead: ``package.json`` column names/labels/roles/``kind``,
  the XPT type, and the row's **unit column** (paired ``<NAME>`` / ``<NAME>U`` or a column whose
  label/role says unit).
* Numeric coded responses and counts (yes/no codes, household counts, questionnaire items) are
  never treated as measurements and never receive codelist/range defects.
* Physiological ranges are assigned per known measurement category (weight, height, blood
  pressure, pulse, temperature, age, BMI, body measures, lab result by test) and always use the
  unit of the row (kg/lb, cm/in, C/F).
"""

from __future__ import annotations

import math
import re
from decimal import Decimal, InvalidOperation
from typing import Any

from .package import Column, Dataset, GenericPackage

MONTHS = {
    "JAN": 1, "FEB": 2, "MAR": 3, "APR": 4, "MAY": 5, "JUN": 6,
    "JUL": 7, "AUG": 8, "SEP": 9, "OCT": 10, "NOV": 11, "DEC": 12,
}
MONTH_NAMES = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]

DATE_COMPLETE_RE = re.compile(r"^(\d{1,2}) ([A-Z]{3}) (\d{4})$")
DATE_ANY_RE = re.compile(r"^(\d{1,2}|UN|UNK)\s+([A-Z]{3}|UN|UNK)\s+(\d{4}|UN|UNK)$")
TIME_RE = re.compile(r"^\d{1,2}:\d{2}(?::\d{2})?$")
NUMERIC_RE = re.compile(r"^[+-]?(?:\d+(?:\.\d*)?|\.\d+)$")

STRUCTURAL_NAMES = {
    "STUDYID", "SITEID", "SUBJID", "EVENTOID", "EVENTSEQ", "FORMOID", "FORMSEQ", "IGOID", "IGSEQ",
    "RECORDID", "VISIT", "VISITNUM", "ACCSNUM", "USUBJID",
}
TECHNICAL_NAMES = {"LSTCHGDT", "LSTCHGBY", "FRMSTAT", "SIGNFL", "LOCKFL", "RECORDID", "ACCSNUM"}
KEY_LABEL_WORDS = ("identifier", "subject key", "record id", "accession", "visit number")
FREE_TEXT_LABEL_WORDS = (
    "term", "name", "indication", "description", "comment", "verbatim", "drug", "medication",
    "event", "condition", "reason", "text", "note", "diagnosis",
)
REQUIRED_LABEL_WORDS = (
    "consent", "date", "sex", "gender", "age", "term", "result", "name", "dose", "visit",
    "test", "severity", "start", "status", "race", "ethnicity",
)

KNOWN_UNITS = {
    "kg": "kg", "lb": "lb", "lbs": "lb", "cm": "cm", "in": "in", "inch": "in", "inches": "in",
    "c": "c", "f": "f", "mmhg": "mmhg", "mm hg": "mmhg", "mg/dl": "mg/dl", "mmol/l": "mmol/l",
    "g/dl": "g/dl", "g/l": "g/l", "beats/min": "bpm", "bpm": "bpm", "k": "k",
}

#: Plausible ranges in the canonical unit of each category.  A defect is only placed where the
#: mutated value is clearly outside the range of its measurement.
CATEGORY_RANGES = {
    "weight_kg": (Decimal(1), Decimal(500)),
    "weight_lb": (Decimal(2), Decimal(1100)),
    "height_cm": (Decimal(20), Decimal(300)),
    "height_in": (Decimal(8), Decimal(120)),
    "body_cm": (Decimal(5), Decimal(300)),
    "body_in": (Decimal(2), Decimal(120)),
    "temperature_c": (Decimal(25), Decimal(45)),
    "temperature_f": (Decimal(75), Decimal(115)),
    "systolic": (Decimal(30), Decimal(300)),
    "diastolic": (Decimal(20), Decimal(200)),
    "pulse": (Decimal(20), Decimal(250)),
    "age_years": (Decimal(0), Decimal(120)),
    "age_months": (Decimal(0), Decimal(300)),
    "bmi": (Decimal(10), Decimal(100)),
}

#: Clearly impossible values used by ``out_of_range`` (keyed by category/unit).
IMPOSSIBLE_VALUES = {
    "weight": "700", "weight_lb": "1500", "height": "300", "height_in": "120",
    "systolic": "400", "diastolic": "250", "pulse": "400", "temperature": "60",
    "temperature_f": "140", "age": "-5", "age_months": "-5",
}


def parse_decimal(value: Any) -> Decimal | None:
    if isinstance(value, (int, float)):
        try:
            return Decimal(str(value))
        except InvalidOperation:
            return None
    if not isinstance(value, str):
        return None
    s = value.strip()
    if not s or not NUMERIC_RE.match(s):
        return None
    try:
        return Decimal(s)
    except InvalidOperation:
        return None


def parse_complete_date(value: Any) -> tuple[int, int, int] | None:
    if not isinstance(value, str):
        return None
    m = DATE_COMPLETE_RE.match(value.strip())
    if not m:
        return None
    day, mon, year = int(m.group(1)), MONTHS.get(m.group(2)), int(m.group(3))
    if mon is None:
        return None
    import datetime as dt

    try:
        dt.date(year, mon, day)
    except ValueError:
        return None
    return year, mon, day


def is_date_any(value: Any) -> bool:
    return isinstance(value, str) and bool(DATE_ANY_RE.match(value.strip()))


def is_time_any(value: Any) -> bool:
    return isinstance(value, str) and bool(TIME_RE.match(value.strip()))


class Discovery:
    SAMPLE_ROWS = 3000

    def __init__(self, pkg: GenericPackage):
        self.pkg = pkg
        self._sample_cache: dict[tuple[str, str], list[Any]] = {}
        self.date_columns: list[tuple[str, str]] = []
        self.time_columns: list[dict] = []
        self.numeric_columns: list[tuple[str, str]] = []
        self.measurement_columns: list[tuple[str, str]] = []
        self.measurement_info: dict[tuple[str, str], dict] = {}
        self.lab_result_columns: list[tuple[str, str]] = []
        self.decimal_comma_columns: list[tuple[str, str]] = []
        self.free_text_columns: list[tuple[str, str]] = []
        self.codelist_columns: list[tuple[str, str]] = []
        self.required_columns: list[tuple[str, str]] = []
        self.visit_columns: list[tuple[str, str]] = []
        self.unit_pairs: list[dict] = []
        self.out_of_range_columns: dict[str, list[tuple[str, str]]] = {}
        self._lab_ranges: dict[tuple[str, str], dict[str, tuple[Decimal, Decimal]]] = {}
        self.odm_items = self._read_odm_metadata()
        self._classify()

    # --- sampling ------------------------------------------------------------------------
    def sample(self, ds: Dataset, col: Column, limit: int | None = None) -> list[Any]:
        key = (ds.name, col.xpt)
        if key not in self._sample_cache:
            vals = []
            for row in ds.rows[: self.SAMPLE_ROWS]:
                v = row[col.index]
                if v is None:
                    continue
                if isinstance(v, str) and v == "":
                    continue
                vals.append(v)
            self._sample_cache[key] = vals
        vals = self._sample_cache[key]
        return vals if limit is None else vals[:limit]

    def nonempty_count(self, ds: Dataset, col: Column) -> int:
        n = 0
        for row in ds.rows[: ds.base_rows]:
            v = row[col.index]
            if v is not None and not (isinstance(v, str) and v == ""):
                n += 1
        return n

    # --- optional ODM Define-XML metadata ------------------------------------------------
    def _read_odm_metadata(self) -> dict[str, dict]:
        """Read ItemDef semantics when the ODM has a MetaDataVersion (not present in generic_odm)."""
        odm_name = self.pkg.meta.get("odm", "odm.xml")
        path = self.pkg.source_dir / odm_name
        if not path.exists():
            return {}
        out: dict[str, dict] = {}
        # Metadata, when present, precedes ClinicalData: scan only a bounded prefix.
        with open(path, "rb") as fh:
            head = fh.read(4 << 20)
        text = head.decode("utf-8", "replace")
        for m in re.finditer(r"<ItemDef\b([^>]*?)(?:/>|>(.*?)</ItemDef>)", text, re.S):
            attrs, body = m.group(1), m.group(2) or ""
            oid_m = re.search(r'\bOID="([^"]*)"', attrs)
            if not oid_m:
                continue
            oid = oid_m.group(1)
            dt_m = re.search(r'\bDataType="([^"]*)"', attrs)
            cl_m = re.search(r'CodeListRef\b[^>]*CodeListOID="([^"]*)"', body)
            mu_m = re.search(r'MeasurementUnitRef\b[^>]*MeasurementUnitOID="([^"]*)"', body)
            out[oid] = {
                "data_type": dt_m.group(1).lower() if dt_m else None,
                "code_list": cl_m.group(1) if cl_m else None,
                "measurement_unit": mu_m.group(1) if mu_m else None,
            }
        return out

    def odm_item(self, col: Column) -> dict:
        if not col.item_oid:
            return {}
        return self.odm_items.get(col.item_oid, {})

    # --- classification ------------------------------------------------------------------
    def _label_lower(self, col: Column) -> str:
        return (col.label or "").lower()

    def _name_lower(self, col: Column) -> str:
        return col.xpt.lower()

    def _is_key_column(self, ds: Dataset, col: Column) -> bool:
        if col.xpt in STRUCTURAL_NAMES or col.xpt in TECHNICAL_NAMES:
            return True
        if col.role == "structural":
            return True
        label = self._label_lower(col)
        if any(w in label for w in KEY_LABEL_WORDS):
            return True
        return False

    def _is_unit_column(self, ds: Dataset, col: Column) -> bool:
        if col.role == "unit":
            return True
        if "unit" in self._label_lower(col):
            return True
        if col.xpt.endswith("U") and len(col.xpt) > 1 and ds.col(col.xpt[:-1]) is not None:
            return True
        if self.odm_item(col).get("measurement_unit"):
            return True
        vals = self.sample(ds, col)
        if not vals:
            return False
        known = sum(1 for v in vals if isinstance(v, str) and v.strip().lower() in KNOWN_UNITS)
        if known / len(vals) >= 0.7:
            return True
        return False

    def _numeric_fraction(self, ds: Dataset, col: Column) -> float:
        vals = self.sample(ds, col)
        if not vals:
            return 0.0
        ok = sum(1 for v in vals if parse_decimal(v) is not None)
        return ok / len(vals)

    def _unit_hint(self, ds: Dataset, col: Column) -> str | None:
        label = self._label_lower(col)
        for token, norm in (("mm hg", "mmhg"), ("mmhg", "mmhg"), ("mmol/l", "mmol/l"), ("mg/dl", "mg/dl"),
                            ("kg/m", "bmi"), ("(kg)", "kg"), ("(lb)", "lb"), ("(cm)", "cm"),
                            ("(in)", "in"), ("(°c)", "c"), ("(c)", "c"), ("(°f)", "f"), ("(f)", "f")):
            if token in label:
                return norm
        # a sibling unit column (WEIGHT -> WEIGHTU) gives the unit from the row later
        if ds.col(col.xpt + "U") is not None:
            return None
        for c in ds.columns:
            if c.xpt_type == "char" and self._is_unit_column(ds, c):
                stem = self._label_lower(c).replace("unit", "").strip()
                if stem and stem == label.strip():
                    return None
        return None

    def _unit_column_of(self, ds: Dataset, col: Column) -> Column | None:
        sib = ds.col(col.xpt + "U")
        if sib is not None and sib.xpt != col.xpt:
            return sib
        for c in ds.columns:
            if c.xpt == col.xpt or c.xpt_type != "char" or not self._is_unit_column(ds, c):
                continue
            stem = self._label_lower(c).replace("unit", "").strip()
            if stem and stem == self._label_lower(col).strip():
                return c
        return None

    def _measurement_spec(self, ds: Dataset, col: Column) -> dict | None:
        """Semantic measurement category from metadata/labels and unit, never value shape alone."""
        label = self._label_lower(col)
        name = col.xpt.upper()
        if any(w in label for w in ("comment", "?")):
            return None
        if self._is_key_column(ds, col) or self._is_unit_column(ds, col):
            return None
        odm = self.odm_item(col)
        odm_numeric = odm.get("data_type") in ("integer", "float", "double", "decimal")
        unit_col = self._unit_column_of(ds, col)
        unit_hint = self._unit_hint(ds, col)
        spec: dict | None = None

        def make(category: str, range_key: str | None = None) -> dict:
            return {
                "category": category,
                "range_key": range_key or category,
                "unit_column": unit_col.xpt if unit_col is not None else None,
                "unit_hint": unit_hint,
                "odm_numeric": odm_numeric,
            }

        # lab transfer results (glucose, cholesterol, ...) are measurements per test
        if (ds.kind == "lab_transfer" or self._test_columns(ds)) and (
            name == "LBORRES" or name.endswith("ORRES") or "result" in label
        ):
            if name in ("QSORRES", "VSORRES"):
                return None
            return make("lab_result", "lab_result")

        if (re.search(r"\bweight\b", label) or name in ("WEIGHT", "BMXWT") or name.startswith("BMXWT")) and not any(
            w in label for w in ("sample", "interview", "survey", "pregnant", "birth", "exam weight", "mec",
                                 "overweight", "lose weight", "losing weight", "control", "told you", "ever said",
                                 "reported", "ideal", "desired", "how much")
        ):
            return make("weight", "weight_lb" if unit_hint == "lb" else "weight_kg")
        if "height" in label:
            return make("height", "height_in" if unit_hint == "in" else "height_cm")
        if "circumference" in label or name in (
            "BMXRECUM", "BMXLEG", "BMXARML", "BMXARMC", "BMXWAIST", "BMXHIP", "BMXHEAD"
        ) or ("length" in label and ("(cm)" in label or "(in)" in label)):
            if any(w in label for w in ("time", "birth", "of stay")):
                return None
            return make("body_measure", "body_in" if unit_hint == "in" else "body_cm")
        if "systolic" in label or name in ("SYSBP",) or name.startswith("BPXSY"):
            return make("systolic")
        if "diastolic" in label or name in ("DIABP",) or name.startswith("BPXDI"):
            return make("diastolic")
        if (("pulse" in label and not any(w in label for w in ("regular", "irregular", "type"))) or name in (
            "PULSE", "BPXPLS", "BPXCHR"
        )):
            return make("pulse")
        if "temperature" in label:
            return make("temperature", "temperature_f" if unit_hint == "f" else "temperature_c")
        if ds.name == "DM" and (
            name in ("AGE", "RIDAGEYR", "RIDAGEMN", "RIDEXAGM") or label == "age"
            or label.startswith("age in years") or label.startswith("age in months")
        ) and not any(w in label for w in ("household", "ref person", "first had", "smoked", "death")):
            return make("age", "age_months" if "month" in label else "age_years")
        if "body mass index" in label or re.search(r"\bbmi\b", label):
            return make("bmi")
        return spec

    def _classify_text_codelist(self, ds: Dataset, col: Column, vals: list[Any]) -> bool:
        """Text-coded categorical (SEX, RACE, LBTESTCD, ...); numeric codes/counts are excluded."""
        label = self._label_lower(col)
        name = col.xpt.upper()
        if self._is_key_column(ds, col) or self._is_unit_column(ds, col):
            return False
        if any(w in label for w in ("term", "name", "description", "comment", "indication", "date", "time")):
            return False
        if name.endswith("ORRES") or any(w in label for w in ("result as", "as reported", "as collected", "results as")):
            return False
        if any(w in label for w in ("icd", "diagnosis", "drug code", "record")):
            return False
        distinct = sorted({str(v) for v in vals})
        if len(distinct) < 2:
            return False
        if not all(len(x) <= 30 for x in distinct):
            return False
        if any(parse_decimal(x) is not None for x in distinct):
            return False
        if not all(any(ch.isalpha() for ch in x) for x in distinct):
            return False
        code_label = "code" in label or name.endswith("CD") or name == "LBTESTCD"
        if len(distinct) <= 12:
            return True
        return code_label and len(distinct) <= 100 and all(len(x) <= 20 for x in distinct)

    def _classify(self) -> None:
        for ds in self.pkg.datasets_in_order:
            for col in ds.columns:
                if col.xpt_type != "char":
                    if col.xpt_type == "num":
                        self._classify_numeric_type(ds, col)
                    continue
                vals = self.sample(ds, col)
                if not vals:
                    continue
                # dates / times
                date_like = sum(1 for v in vals if is_date_any(v))
                if date_like / len(vals) >= 0.5:
                    self.date_columns.append((ds.name, col.xpt))
                    continue
                time_like = sum(1 for v in vals if is_time_any(v))
                if time_like / len(vals) >= 0.5:
                    self.time_columns.append({"dataset": ds.name, "column": col.xpt, "type": "char"})
                    continue
                label = self._label_lower(col)
                is_key = self._is_key_column(ds, col)
                is_unit = self._is_unit_column(ds, col) and not is_key
                if is_unit:
                    continue
                num_frac = self._numeric_fraction(ds, col)
                if num_frac >= 0.8 and not is_key:
                    self.numeric_columns.append((ds.name, col.xpt))
                    spec = self._measurement_spec(ds, col)
                    odm = self.odm_item(col)
                    is_coded_odm = bool(odm.get("code_list")) and odm.get("data_type") in ("text", "string", "integer")
                    if spec is not None and not is_coded_odm:
                        self.measurement_columns.append((ds.name, col.xpt))
                        self.measurement_info[(ds.name, col.xpt)] = spec
                        if spec["category"] == "lab_result":
                            self.lab_result_columns.append((ds.name, col.xpt))
                        if any("." in str(v).strip() for v in vals):
                            self.decimal_comma_columns.append((ds.name, col.xpt))
                    # numeric-coded items are never candidates for codelist_typo
                    continue
                if is_key:
                    continue
                distinct = sorted({str(v) for v in vals})
                avg_len = sum(len(str(v)) for v in vals) / len(vals)
                looks_text = (
                    any(w in label for w in FREE_TEXT_LABEL_WORDS)
                    or any(ch.isalpha() for ch in "".join(str(v) for v in vals[:20]))
                )
                odm = self.odm_item(col)
                odm_text_codelist = bool(odm.get("code_list")) and odm.get("data_type") in ("text", "string")
                is_codelist = self._classify_text_codelist(ds, col, vals)
                if odm_text_codelist and not is_codelist:
                    # ODM says text code list; still require non-numeric short values
                    ds_dist = sorted({str(v) for v in vals})
                    if len(ds_dist) >= 2 and all(len(x) <= 30 and parse_decimal(x) is None for x in ds_dist):
                        is_codelist = True
                if is_codelist:
                    self.codelist_columns.append((ds.name, col.xpt))
                free_label = any(w in label for w in FREE_TEXT_LABEL_WORDS)
                code_like = any(w in label for w in ("code", "identifier", "record id", "accession")) and not any(
                    w in label for w in ("description", "term", "indication", "comment", "verbatim")
                )
                if (
                    ((len(distinct) >= 2 and looks_text and not is_codelist and avg_len >= 4)
                     or (avg_len >= 10 and free_label))
                    and not code_like
                    and col.role != "continuation"
                ):
                    self.free_text_columns.append((ds.name, col.xpt))

        self._discover_required()
        lab_visits, other_visits = [], []
        for ds in self.pkg.datasets_in_order:
            for col in ds.columns:
                if col.xpt == "VISIT" and col.xpt_type == "char":
                    (lab_visits if ds.kind == "lab_transfer" else other_visits).append((ds.name, col.xpt))
        self.visit_columns = lab_visits or other_visits

        self._discover_unit_pairs()
        self._discover_out_of_range()
        self._dedupe()

    def _classify_numeric_type(self, ds: Dataset, col: Column) -> None:
        label = self._label_lower(col)
        name = self._name_lower(col)
        if "time" in label or "datetime" in label or "date-time" in label or name.endswith("dtm"):
            self.time_columns.append({"dataset": ds.name, "column": col.xpt, "type": "num_datetime"})

    def _discover_required(self) -> None:
        for ds in self.pkg.datasets_in_order:
            for col in ds.columns:
                if not col.is_item or self._is_key_column(ds, col):
                    continue
                if col.role == "continuation" or self._is_unit_column(ds, col):
                    continue
                label = self._label_lower(col)
                name = self._name_lower(col)
                if not any(w in label or w == name for w in REQUIRED_LABEL_WORDS):
                    continue
                if self.nonempty_count(ds, col) / max(1, ds.base_rows) < 0.8:
                    continue
                self.required_columns.append((ds.name, col.xpt))

    def _discover_unit_pairs(self) -> None:
        for ds in self.pkg.datasets_in_order:
            value_cols = [c for c in ds.columns if c.xpt_type == "char" and not self._is_key_column(ds, c)]
            for ucol in ds.columns:
                if ucol.xpt_type != "char" or not self._is_unit_column(ds, ucol):
                    continue
                base = None
                if ucol.xpt.endswith("U"):
                    base = ds.col(ucol.xpt[:-1])
                if base is None and ucol.role == "unit":
                    for c in value_cols:
                        if c.index == ucol.index - 1:
                            base = c
                            break
                if base is None:
                    stem = self._label_lower(ucol).replace("unit", "").strip()
                    for c in value_cols:
                        if stem and self._label_lower(c).strip() == stem:
                            base = c
                            break
                if base is None:
                    continue
                if self._numeric_fraction(ds, base) < 0.5:
                    continue
                sample = self.sample(ds, ucol)
                units = sorted({str(v).strip() for v in sample if isinstance(v, str)})
                norm_units = {KNOWN_UNITS.get(u.lower()) for u in units}
                blabel = self._label_lower(base) + " " + self._name_lower(base)
                family = None
                if "weight" in blabel and norm_units & {"kg", "lb"}:
                    family = "weight"
                elif ("height" in blabel or "length" in blabel) and norm_units & {"cm", "in"}:
                    family = "height"
                elif "temp" in blabel and norm_units & {"c", "f"}:
                    family = "temperature"
                elif norm_units & {"mg/dl", "mmol/l"} and (
                    ds.kind == "lab_transfer" or "result" in blabel or base.xpt.endswith("ORRES")
                ):
                    if self._test_columns(ds):
                        family = "lab_glucose_cholesterol"
                if family is None:
                    continue
                self.unit_pairs.append(
                    {
                        "dataset": ds.name,
                        "value_column": base.xpt,
                        "unit_column": ucol.xpt,
                        "family": family,
                    }
                )
                # enrich the semantic measurement with its unit column
                info = self.measurement_info.get((ds.name, base.xpt))
                if info is not None:
                    info["unit_column"] = ucol.xpt
                    if family == "weight":
                        info["range_key"] = "weight_lb" if norm_units == {"lb"} else "weight_kg"
                    elif family == "height":
                        info["range_key"] = "height_in" if norm_units == {"in"} else "height_cm"
                    elif family == "temperature":
                        info["range_key"] = "temperature_f" if norm_units == {"f"} else "temperature_c"

    @staticmethod
    def _test_columns(ds: Dataset) -> list[Column]:
        out = []
        for c in ds.columns:
            l = (c.label or "").lower()
            if c.xpt in ("LBTESTCD", "LBTEST", "TESTCD", "TEST") or "test code" in l or "test name" in l:
                out.append(c)
        return out

    def test_is_glucose_or_cholesterol(self, ds: Dataset, row: list[Any]) -> bool:
        for c in self._test_columns(ds):
            v = row[c.index]
            if not isinstance(v, str):
                continue
            s = v.lower()
            if "gluc" in s or "chol" in s or s.strip() in ("glucose", "cholesterol"):
                return True
        return False

    def lab_test_key(self, ds: Dataset, row: list[Any]) -> str:
        parts = []
        for c in self._test_columns(ds):
            v = row[c.index]
            parts.append(str(v).strip().upper() if isinstance(v, str) else "")
        return "|".join(parts) if parts else "ALL"

    def lab_row_usable(self, ds: Dataset, row: list[Any]) -> bool:
        """False for comment-code / qualitative code pseudo-results in a lab transfer."""
        for c in self._test_columns(ds):
            v = row[c.index]
            if not isinstance(v, str):
                continue
            s = v.lower()
            if "comment" in s or s.strip().endswith(" code") or s.strip() == "code":
                return False
        return True

    def lab_range(self, ds: Dataset, row: list[Any], col: Column) -> tuple[Decimal, Decimal] | None:
        key = (ds.name, col.xpt)
        if key not in self._lab_ranges:
            ranges: dict[str, list[Decimal]] = {}
            for idx, r in enumerate(ds.rows[: min(ds.base_rows, 100000)]):
                if not self.lab_row_usable(ds, r):
                    continue
                d = parse_decimal(r[col.index])
                if d is None:
                    continue
                ranges.setdefault(self.lab_test_key(ds, r), []).append(d)
            self._lab_ranges[key] = {
                k: (min(v), max(v)) for k, v in ranges.items() if v
            }
        table = self._lab_ranges[key]
        tkey = self.lab_test_key(ds, row)
        if tkey in table:
            return table[tkey]
        if not table:
            return None
        vals = [v for lo, hi in table.values() for v in (lo, hi)]
        return (min(vals), max(vals))

    def physiological_range(self, ds: Dataset, row: list[Any], col: Column) -> tuple[Decimal, Decimal] | None:
        info = self.measurement_info.get((ds.name, col.xpt))
        if info is None:
            return None
        if info["category"] == "lab_result":
            return self.lab_range(ds, row, col)
        range_key = info["range_key"]
        unit_col = info.get("unit_column")
        if unit_col:
            idx = ds.index(unit_col)
            if idx is not None:
                u = KNOWN_UNITS.get(str(row[idx]).strip().lower())
                if info["category"] == "weight":
                    range_key = "weight_lb" if u == "lb" else "weight_kg"
                elif info["category"] == "height":
                    range_key = "height_in" if u == "in" else "height_cm"
                elif info["category"] == "body_measure":
                    range_key = "body_in" if u == "in" else "body_cm"
                elif info["category"] == "temperature":
                    range_key = "temperature_f" if u == "f" else "temperature_c"
        return CATEGORY_RANGES.get(range_key)

    def measurement_unit_key(self, ds: Dataset, row: list[Any], col: Column) -> str:
        info = self.measurement_info.get((ds.name, col.xpt)) or {}
        cat = info.get("category", "")
        unit_col = info.get("unit_column")
        u = None
        if unit_col:
            idx = ds.index(unit_col)
            if idx is not None:
                u = KNOWN_UNITS.get(str(row[idx]).strip().lower())
        if u is None:
            u = info.get("unit_hint")
        if cat == "weight":
            return "weight_lb" if u == "lb" else "weight"
        if cat == "height":
            return "height_in" if u == "in" else "height"
        if cat == "temperature":
            return "temperature_f" if u == "f" else "temperature"
        if cat == "age":
            return "age_months" if info.get("range_key") == "age_months" else "age"
        return cat

    def _discover_out_of_range(self) -> None:
        cats: dict[str, list[tuple[str, str]]] = {
            "weight": [], "systolic": [], "diastolic": [], "age": [], "height": [],
            "pulse": [], "temperature": [],
        }
        for ds in self.pkg.datasets_in_order:
            for col in ds.columns:
                info = self.measurement_info.get((ds.name, col.xpt))
                if info is None:
                    continue
                cat = info["category"]
                if cat == "weight":
                    cats["weight"].append((ds.name, col.xpt))
                elif cat == "height":
                    cats["height"].append((ds.name, col.xpt))
                elif cat in ("systolic", "diastolic", "pulse", "temperature"):
                    cats[cat].append((ds.name, col.xpt))
                elif cat == "age":
                    cats["age"].append((ds.name, col.xpt))
        self.out_of_range_columns = {k: v for k, v in cats.items() if v}

    def _dedupe(self) -> None:
        def dedupe(items):
            seen = set()
            out = []
            for x in items:
                if x not in seen:
                    seen.add(x)
                    out.append(x)
            return out

        self.date_columns = dedupe(self.date_columns)
        self.numeric_columns = dedupe(self.numeric_columns)
        self.measurement_columns = dedupe(self.measurement_columns)
        self.lab_result_columns = dedupe(self.lab_result_columns)
        self.decimal_comma_columns = dedupe(self.decimal_comma_columns)
        self.free_text_columns = dedupe(self.free_text_columns)
        self.codelist_columns = dedupe(self.codelist_columns)
        self.required_columns = dedupe(self.required_columns)
        self.visit_columns = dedupe(self.visit_columns)
