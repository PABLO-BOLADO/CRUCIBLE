"""Value checks per item type, in the wire formats of docs/23 §4.1.

``check_value`` returns ``None`` when the value is valid, otherwise a short reason code that the
loader writes in the ``Failed_Skipped`` listing. Only the documented formats are checked; a range
check is a study rule, not a format (docs/23 §4.1).
"""

from __future__ import annotations

import datetime as dt
import re

from .design import Design, Item

UNICODE_HYPHENS = "‐‑‒–—―−﹘﹣－"
_INT = re.compile(r"^-?\d+$")
_DEC = re.compile(r"^-?(\d+)(?:\.(\d+))?$")
_TIME = re.compile(r"^([01]\d|2[0-3]):([0-5]\d)$")
_DATE = re.compile(r"^(\d{4})-(\d{2}|UN)-(\d{2}|UN)$")
_DATETIME = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(:\d{2})?Z$")


def check_date(value: str, allow_unknown: tuple = ()) -> str | None:
    m = _DATE.match(value)
    if not m:
        return "DATE_FORMAT"
    y, mo, d = m.groups()
    if mo == "UN" and d != "UN":
        return "DATE_FORMAT"  # unknown month with known day is not a valid partial date
    if d == "UN" and "day" not in allow_unknown:
        return "PARTIAL_DATE_NOT_ALLOWED"
    if mo == "UN" and "month" not in allow_unknown:
        return "PARTIAL_DATE_NOT_ALLOWED"
    try:
        if mo != "UN" and d != "UN":
            dt.date(int(y), int(mo), int(d))
        elif mo != "UN" and not 1 <= int(mo) <= 12:
            return "DATE_INVALID"
    except ValueError:
        return "DATE_INVALID"
    return None


def is_complete_date(value: str | None) -> bool:
    return bool(value) and "UN" not in value and _DATE.match(value) is not None


def check_decimal(value: str, length: int | None, precision: int | None) -> str | None:
    m = _DEC.match(value)
    if not m:
        return "NOT_A_NUMBER"
    ip, fp = m.group(1), m.group(2) or ""
    if precision is not None and len(fp) > precision:
        return "PRECISION_EXCEEDED"
    digits = len(ip.lstrip("0") or "0") + len(fp)
    if length is not None and digits > length:
        return "LENGTH_EXCEEDED"
    return None


def check_value(design: Design, item: Item, value: str, unit: str | None = None) -> str | None:
    """Validate a non-empty wire value (and unit code) for ``item``."""
    if any(h in value for h in UNICODE_HYPHENS):
        return "UNICODE_HYPHEN"
    t = item.type
    if t == "text":
        if item.length is not None and len(value) > item.length:
            return "LENGTH_EXCEEDED"
        return None
    if t == "integer":
        if not _INT.match(value):
            return "NOT_AN_INTEGER"
        if item.length is not None and len(value.lstrip("-")) > item.length:
            return "LENGTH_EXCEEDED"
        return None
    if t == "float":
        return check_decimal(value, item.length, item.precision)
    if t == "unit":
        r = check_decimal(value, item.length, item.precision)
        if r:
            return r
        ucl = design.unit_codelists[item.unit_codelist]
        u = unit or ucl["default"]
        if not u:
            return "UNIT_MISSING"
        if u not in ucl["codes"]:
            return "UNIT_CODE_UNKNOWN"
        return None
    if t == "date":
        return check_date(value, item.allow_unknown)
    if t == "datetime":
        return None if _DATETIME.match(value) else "DATETIME_FORMAT"
    if t == "time":
        return None if _TIME.match(value) else "TIME_FORMAT"
    if t == "checkbox":
        return None if value in ("true", "false") else "CHECKBOX_VALUE"
    if t == "codelist":
        return None if value in design.codelists[item.codelist] else "CODELIST_CODE_UNKNOWN"
    return "UNKNOWN_TYPE"
