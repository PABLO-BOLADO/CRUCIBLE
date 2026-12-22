"""Generator self-check: casts of the mapping templates against the RAW type of their source columns
(docs/21 §0.2, §0.5.1, §3; docs/02 §A.3.1 rule 4f; docs/23 §4.1; H-256).

- A source column that is a SAS XPT **numeric** is captured as ``RAW_FLOAT`` and has no initial value: its
  chain must start with ``cast`` to decimal carrying an integer ``scale`` and a ``rounding``, with ``cast`` to
  ``int`` (H-257), or with a serial-date parse (``parse_date``/``parse_timestamp`` with an
  ``excel_serial_*``/``sas_*_1960`` rule, docs/21 §4, §5, H-224). No text operation may come first.
- ``cast.to`` is one of docs/21 §3 (H-257 adds ``date`` and ``time``). ``to: date`` and ``to: time`` take an
  INSTANT (a ``parse_timestamp`` earlier in the chain); ``to: time`` also takes a text column read with its
  ``format``. ``to: time`` needs ``format: "HH:mm"``; ``seconds`` exists only with ``to: time`` and is
  ``error`` or ``truncate``. Without ``seconds: truncate`` every value of the source must have zero seconds
  (non-zero seconds are ``ERROR``), and ``truncate`` is declared only where the data has non-zero seconds.
  ``format`` exists only with ``to: time``; no ``rounding`` other than ``HALF_EVEN``/``HALF_UP``.
- ``scale: "source"`` is not a scale of docs/21 §3 and appears nowhere.
- Every ``cast`` to decimal targets the design item's precision; text -> number casts carry their mandatory
  separators; ``cast.to`` uses the docs/21 spelling ``int``; ``normalize_unit`` receives a number.

The RAW type is read from the XPT files the generators wrote (NAMESTR type of the XPT header), for the main
package and every variant package of the set. The vectors of docs/21 §0.5.1 check the oracles' helper.
"""

import json
import re
import struct
from decimal import Decimal
from pathlib import Path

import pytest

from crucible_testdata import design as D
from crucible_testdata.exactnum import ExactNumError, float_text, float_to_decimal, float_to_int
from crucible_testdata.paths import TESTDATA_ROOT


SETS = {
    "A_control": ["template/mapping_template.json"],
    "B_poor": ["template/b_poor_generic_odm.json", "variants/no_label_lookup/template/b_poor_generic_odm.json"],
    "C_massive": ["template/mapping_template.json"],
}
SERIAL_RULES = ("excel_serial_", "sas_date_1960", "sas_datetime_1960")
ROUNDINGS = {"HALF_EVEN", "HALF_UP"}
CAST_TO = {"text", "int", "decimal", "bool", "instant", "date", "time"}   # docs/21 §3 (H-257)
SECONDS = {"error", "truncate"}
HHMM = re.compile(r"^([01][0-9]|2[0-3]):[0-5][0-9]$")


def _xpt_header_types(path: Path) -> dict[str, str]:
    """Column -> "num" | "char" from the NAMESTR records of an XPT v5 header (observations not read)."""
    with open(path, "rb") as fh:
        data = fh.read(80 * 8)
        namestr_len = int(data[80 * 3 + 74:80 * 3 + 78])
        nvars = int(data[80 * 7 + 54:80 * 7 + 58])
        ns = fh.read(nvars * namestr_len)
    out = {}
    for k in range(nvars):
        rec = ns[k * namestr_len:(k + 1) * namestr_len]
        out[rec[8:16].decode("ascii").strip()] = "num" if struct.unpack(">h", rec[0:2])[0] == 1 else "char"
    return out


def _xpt_types(root: Path) -> dict[tuple[str, str], set[str]]:
    """(dataset, column) -> {"num", "char"} over every XPT of the set (main package and variants)."""
    out: dict[tuple[str, str], set[str]] = {}
    for p in sorted(root.rglob("*.xpt")):
        if "upstream" in p.parts:
            continue
        for c, t in _xpt_header_types(p).items():
            out.setdefault((p.stem.upper(), c), set()).add(t)
    return out


def _xpt_values(root: Path, ds: str, col: str) -> list:
    """Every value of ``ds.col`` over the XPT files of the set (main package and variants) that can be read."""
    import pyreadstat

    out = []
    for p in sorted(root.rglob("*.xpt")):
        if "upstream" in p.parts or p.stem.upper() != ds:
            continue
        try:
            df, _ = pyreadstat.read_xport(str(p), usecols=[col])
        except Exception:  # a deliberately truncated file (variant truncated_xpt) is not data
            continue
        out.extend(v for v in df[col].tolist() if v is not None and v == v and v != "")
    return out


def _seconds_nonzero(values, kind: str) -> int:
    """Values with non-zero seconds (or fraction): SAS datetimes (RAW_FLOAT) or texts."""
    if kind == "num":
        return sum(1 for v in values if float(v) % 60 != 0)
    return sum(1 for v in values if not HHMM.match(str(v).strip()))


def _source_columns(src) -> list[tuple[str, str]]:
    if isinstance(src, list):
        return [tuple(s.split(".", 1)) for s in src]
    if isinstance(src, dict) and "dataset" in src:
        cols = src.get("columns") or ([src["column"]] if "column" in src else [])
        return [(src["dataset"], c) for c in cols]
    return []


def _chains(template: dict):
    """(where, value column, ops, target item) of every operation chain fed by source columns."""
    for key in ("items", "entries", "study_entries"):
        for e in template.get(key) or []:
            cols = _source_columns(e.get("source"))
            tgt = e.get("target") if isinstance(e.get("target"), dict) else {}
            item = (tgt.get("form"), tgt.get("item")) if tgt.get("component") != "unit" else None
            if cols:
                yield f"{key}:{e.get('entry') or cols}", cols[0], e.get("ops") or [], item
            u = e.get("unit")
            if isinstance(u, dict) and _source_columns(u.get("source")):
                yield f"{key}:{e.get('entry')}.unit", _source_columns(u["source"])[0], u.get("ops") or [], None

    def walk(o, path):
        if isinstance(o, dict):
            if "ops" in o and _source_columns(o.get("source")):
                yield f"structure:{path}", _source_columns(o["source"])[0], o["ops"], None
            for k, v in o.items():
                yield from walk(v, f"{path}/{k}")
        elif isinstance(o, list):
            for i, v in enumerate(o):
                yield from walk(v, f"{path}[{i}]")

    yield from walk(template.get("structure"), "")


def _item_def(form, item):
    try:
        return D.item_def(form, item)
    except Exception:
        return None


def _template_paths():
    for name, rels in SETS.items():
        for rel in rels:
            yield pytest.param(name, rel, id=f"{name}:{rel}")


@pytest.mark.parametrize("name,rel", list(_template_paths()))
def test_template_casts_follow_raw_type(name, rel):
    root = TESTDATA_ROOT / name
    path = root / rel
    if not path.exists() or not (root / "source").exists():
        pytest.skip(f"{name} not generated locally")
    template = json.loads(path.read_text(encoding="utf-8"))
    types = _xpt_types(root)
    problems, n_float, n_times = [], 0, 0
    for where, (ds, col), ops, item in _chains(template):
        kinds = types.get((ds, col))
        assert kinds, f"{where}: {ds}.{col} is in no XPT of {name}"
        first = ops[0] if ops else {}
        if "num" in kinds:  # RAW_FLOAT (docs/02 §A.3.1 rule 4f)
            n_float += 1
            serial = first.get("op") in ("parse_date", "parse_timestamp") and any(
                str(r).startswith(SERIAL_RULES) for r in first.get("rules", []))
            cast = first.get("op") == "cast" and (
                first.get("to") == "decimal" and isinstance(first.get("scale"), int)
                and first.get("rounding") in ROUNDINGS or first.get("to") == "int")
            if not (serial or cast):
                problems.append(f"{where}: RAW_FLOAT {ds}.{col} starts with {first or 'nothing'}, not a cast "
                                "to decimal with scale and rounding or to int (docs/21 §0.2)")
        for k, op in enumerate(ops):
            if op.get("op") == "normalize_unit" and not any(
                    o.get("op") == "cast" and o.get("to") in ("decimal", "int") for o in ops[:k]):
                problems.append(f"{where}: normalize_unit receives no number (docs/21 §12)")
            if op.get("op") != "cast":
                continue
            to = op.get("to")
            if to not in CAST_TO:
                problems.append(f"{where}: cast.to {to!r} is not one of docs/21 §3 {sorted(CAST_TO)}")
            if op.get("rounding") is not None and op["rounding"] not in ROUNDINGS:
                problems.append(f"{where}: rounding {op['rounding']!r} (docs/21 §3)")
            if "format" in op and to != "time":
                problems.append(f"{where}: format only with cast to time (docs/21 §3)")
            if "seconds" in op and to != "time":
                problems.append(f"{where}: seconds only with cast to time (docs/21 §3)")
            instant_before = any(o.get("op") == "parse_timestamp" for o in ops[:k])
            if to == "date" and not instant_before:
                problems.append(f"{where}: cast to date of a non-INSTANT (no parse_timestamp before it)")
            if to == "time":
                if op.get("format") != "HH:mm":
                    problems.append(f"{where}: cast to time without format 'HH:mm' (docs/21 §3)")
                sec = op.get("seconds", "error")
                if sec not in SECONDS:
                    problems.append(f"{where}: seconds {sec!r} is not one of {sorted(SECONDS)}")
                if not instant_before and "char" not in kinds:
                    problems.append(f"{where}: cast to time of a non-INSTANT numeric column")
                n_times += 1
                bad = _seconds_nonzero(_xpt_values(root, ds, col), "num" if instant_before else "char")
                if sec == "error" and bad:
                    problems.append(f"{where}: {bad} values of {ds}.{col} have non-zero seconds: ERROR unless "
                                    "seconds 'truncate' is declared (docs/21 §3, H-257)")
                if sec == "truncate" and not bad:
                    problems.append(f"{where}: seconds 'truncate' declared but no value of {ds}.{col} has "
                                    "non-zero seconds (lossy declaration with nothing to lose)")
            if op.get("scale") == "source":
                problems.append(f"{where}: scale 'source' is not a scale of docs/21 §3")
            if op.get("to") == "integer":
                problems.append(f"{where}: cast.to 'integer' (docs/21 §3 spells it 'int')")
            if op.get("to") == "decimal":
                sc = op.get("scale")
                if not (isinstance(sc, int) and 0 <= sc <= 38):
                    problems.append(f"{where}: cast to decimal without an integer scale 0-38: {op}")
                it = _item_def(*item) if item else None
                if it is not None and it.precision is not None and sc != it.precision:
                    problems.append(f"{where}: scale {sc} != design precision {it.precision} of {item}")
            if op.get("to") in ("decimal", "int") and "char" in kinds:
                if "decimal_sep" not in op or "group_sep" not in op:
                    problems.append(f"{where}: text -> number cast without decimal_sep/group_sep (docs/21 §3)")
    assert not problems, "\n".join(problems)
    # the only numeric value column of the generic_odm packages is LB.LBDTM (docs/25 §6.2), which feeds the
    # Date item LBDAT and the Time item LBTIM through two chains (parse_timestamp, then cast to date / time)
    assert n_float == 2, n_float
    assert n_times == {"A_control": 1, "B_poor": 2, "C_massive": 1}[name], n_times  # B_poor: + VS.VSTIM


def test_generators_emit_no_source_scale():
    """The template builders themselves (no generated folder needed)."""
    from crucible_testdata.sets.a_control import template as at
    from crucible_testdata.sets.b_poor import plan as bp
    from crucible_testdata.sets.c_massive import target as ct

    docs = [at.mapping_template(), bp.template(), bp.template(label_lookups=False), ct.template()]
    text = json.dumps(docs)
    assert '"scale": "source"' not in text
    assert '"to": "integer"' not in text
    # a date-time feeds a Date and a Time item by cast to date / to time (docs/21 §3, H-257), never by an
    # operation or parameter outside docs/21
    assert '"split_instant"' not in text and '"part":' not in text

    def casts(o):
        if isinstance(o, dict):
            if o.get("op") == "cast":
                yield o
            for v in o.values():
                yield from casts(v)
        elif isinstance(o, list):
            for v in o:
                yield from casts(v)

    found = [c for d in docs for c in casts(d)]
    assert {c["to"] for c in found} <= CAST_TO
    assert {"date", "time"} <= {c["to"] for c in found}
    for c in found:
        assert (c["to"] == "time") == ("format" in c), c
        assert c.get("format", "HH:mm") == "HH:mm" and c.get("seconds", "error") in SECONDS, c
        assert "seconds" not in c or c["to"] == "time", c


# --- docs/21 §0.5.1 mandatory vectors (the oracles' exact binary64 -> decimal helper) ---------------------
VECTORS = [
    (2.675, 2, "2.67", "2.67"),
    (1.005, 2, "1.00", "1.00"),
    (0.125, 2, "0.12", "0.13"),
    (1e-7, 8, "0.00000010", "0.00000010"),
    (1e-7, 7, "0.0000001", "0.0000001"),
    (float(2 ** 53 + 1), 0, "9007199254740992", "9007199254740992"),
    (-0.5, 0, "0", "-1"),
    (5e-324, 38, "0." + "0" * 38, "0." + "0" * 38),
]


@pytest.mark.parametrize("x,d,even,up", VECTORS)
def test_exact_float_vectors(x, d, even, up):
    assert format(float_to_decimal(x, d, "HALF_EVEN"), "f") == even
    assert format(float_to_decimal(x, d, "HALF_UP"), "f") == up


def test_exact_float_errors_and_text():
    for bad in (float("nan"), float("inf")):
        with pytest.raises(ExactNumError):
            float_to_decimal(bad, 2)
    with pytest.raises(ExactNumError):
        float_to_decimal(1e38, 1)
    with pytest.raises(ExactNumError):
        float_to_int(1.5)  # a fractional part is an error, never a truncation
    assert float_to_int(1_767_228_420.0) == 1_767_228_420
    assert float_text(54.0) == "54"
    assert float_text(0.1) == format(Decimal(0.1), "f") != repr(0.1)
