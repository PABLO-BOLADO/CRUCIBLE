"""Deterministic defect injector for ``generic_odm`` packages (docs/25 §11).

The allocation is deterministic for ``(set, seed, rate, kinds, weights)``: each kind draws from
its own named stream of :class:`~crucible_testdata.seeds.Seeds` (``inject/<kind>/...``), so adding
a kind never shifts the draws of another one. No cell receives two defects, and a defect never
touches the structural key in DM except ``subject_id_format`` (which renames one subject
consistently across the whole package).
"""

from __future__ import annotations

import copy
import datetime as dt
import math
import re
from decimal import Decimal, ROUND_HALF_UP
from pathlib import Path
from typing import Any

from ..determinism import json_text, sha256_bytes, write_text
from ..seeds import Seeds, Stream
from .catalogue import DEFAULT_WEIGHTS, KINDS, catalogue_doc
from .discover import (
    MONTH_NAMES,
    MONTHS,
    TIME_RE,
    Discovery,
    is_date_any,
    parse_complete_date,
    parse_decimal,
)
from .package import GenericPackage, PackageError, package_input_hash

ORIENTATION_MDY = "MM/DD/YYYY"
ORIENTATION_DMY = "DD/MM/YYYY"


def _fmt_decimal(d: Decimal, places: int) -> str:
    q = Decimal(1).scaleb(-places)
    out = format(d.quantize(q, rounding=ROUND_HALF_UP), "f")
    if "." in out:
        out = out.rstrip("0").rstrip(".")
    return out or "0"


def _decimal_places(text: str) -> int:
    if "." in text:
        return len(text.split(".", 1)[1])
    return 0


def _mojibake(text: str) -> str | None:
    raw = text.encode("utf-8")
    try:
        return raw.decode("cp1252")
    except UnicodeDecodeError:
        return None


def _transposed_key(subject: str, known: set[str], n: int = 0) -> str:
    """An unknown subject key made from ``subject`` (two adjacent chars swapped)."""
    candidates = []
    for k in range(len(subject) - 1, 0, -1):
        if subject[k] != subject[k - 1]:
            cand = subject[: k - 1] + subject[k] + subject[k - 1] + subject[k + 1:]
            if cand not in known and cand != subject:
                candidates.append(cand)
    if candidates:
        return candidates[n % len(candidates)]
    # no adjacent different characters: bump the last alphanumeric char
    for pos in range(len(subject) - 1, -1, -1):
        ch = subject[pos]
        if ch.isdigit():
            cand = subject[:pos] + str((int(ch) + 1 + n) % 10) + subject[pos + 1:]
        elif ch.isalpha():
            base = ord("A") if ch.isupper() else ord("a")
            cand = subject[:pos] + chr(base + ((ord(ch) - base + 1 + n) % 26)) + subject[pos + 1:]
        else:
            continue
        if cand not in known and cand != subject:
            return cand
    return subject + f"X{n + 1}"


class Injector:
    def __init__(
        self,
        pkg: GenericPackage,
        seed: int,
        rate: float,
        kinds: list[str] | None = None,
        weights: dict[str, float] | None = None,
        out_dir: Path | None = None,
    ):
        self.pkg = pkg
        self.discovery = Discovery(pkg)
        self.seed = int(seed)
        self.rate = float(rate)
        if not (0.0 <= self.rate <= 1.0):
            raise ValueError("rate must be in [0, 1]")
        selected = list(KINDS) if not kinds else list(kinds)
        for k in selected:
            if k not in KINDS:
                raise ValueError(f"unknown kind {k!r}; known kinds: {', '.join(KINDS)}")
        selected = [k for k in KINDS if k in selected]
        self.kinds = selected
        w = {k: float((weights or {}).get(k, DEFAULT_WEIGHTS[k])) for k in selected}
        for k, val in w.items():
            if val <= 0:
                raise ValueError(f"weight of {k} must be > 0")
        self.weights = w
        self.seeds = Seeds("inject", master=self.seed)
        self.out_dir = Path(out_dir) if out_dir is not None else None
        self.used_cells: set[tuple[str, int, str]] = set()
        self.touched_rows: set[tuple[str, int]] = set()
        self.entries: list[dict] = []
        self.odm_updates: dict[str, dict[str, str | None]] = {}
        self.odm_renames: dict[str, str] = {}
        self.csv_renames: dict[str, str] = {}
        self.skipped: list[dict] = []
        self.ds_order = {d.name: i for i, d in enumerate(pkg.datasets_in_order)}
        self._distinct_cache: dict[tuple[str, str], set[str]] = {}
        self.rows_added = 0
        self._extraction_cutoff = self._compute_extraction_cutoff()

    # --- streams / targets ---------------------------------------------------------------
    def stream(self, name: str) -> Stream:
        return self.seeds.stream(f"inject/{name}")

    def _targets(self) -> dict[str, int]:
        total_rows = max(1, self.pkg.total_rows())
        target_total = int(round(self.rate * total_rows))
        if target_total <= 0:
            return {k: 0 for k in self.kinds}
        total_w = sum(self.weights.values())
        out = {}
        for k in self.kinds:
            t = int(round(target_total * self.weights[k] / total_w))
            out[k] = max(1, t)
        return out

    # --- bookkeeping ---------------------------------------------------------------------
    def _ds(self, name: str) -> Any:
        return self.pkg.datasets[name]

    def _distinct(self, ds: Any, col: Any) -> set[str]:
        key = (ds.name, col.xpt)
        if key not in self._distinct_cache:
            self._distinct_cache[key] = {
                str(r[col.index]) for r in ds.rows[: ds.base_rows] if r[col.index] not in (None, "")
            }
        return self._distinct_cache[key]

    def _clean_cell(self, ds_name: str, row_idx: int, col_name: str) -> bool:
        return (ds_name, row_idx, col_name) not in self.used_cells

    def _set_cell(self, ds: Any, row_idx: int, col: Any, new_value: Any, odm: bool = True) -> Any:
        old = ds.rows[row_idx][col.index]
        ds.rows[row_idx][col.index] = new_value
        ds.dirty = True
        self.used_cells.add((ds.name, row_idx, col.xpt))
        self.touched_rows.add((ds.name, row_idx))
        if odm and ds.in_odm and ds.kind == "crf" and col.item_oid and col.role != "continuation" and row_idx < ds.base_rows:
            rid_col = ds.index("RECORDID")
            if rid_col is not None:
                rid = ds.rows[row_idx][rid_col]
                if isinstance(rid, str) and rid:
                    val = None if new_value in (None, "") else (new_value if isinstance(new_value, str) else str(new_value))
                    self.odm_updates.setdefault(rid, {})[col.item_oid] = val
        return old

    def _add_entry(
        self,
        kind: str,
        ds: Any,
        row_idx: int,
        column: str,
        raw_original: Any,
        raw_injected: Any,
        extra: dict | None = None,
        site: str | None = None,
        subject: str | None = None,
        expected_override: dict | None = None,
    ) -> dict:
        cat = KINDS[kind]
        if site is None or subject is None:
            s, u = self.pkg.row_site_subject(ds, ds.rows[row_idx])
            site = site if site is not None else s
            subject = subject if subject is not None else u
        exp = {
            "expected_reason_codes": list(cat["expected_reason_codes"]),
            "expected_detection": cat["expected_detection"],
            "expected_profile": cat["expected_profile"],
            "expected_outcome": cat["expected_outcome"],
        }
        if expected_override:
            exp.update(expected_override)
        entry = {
            "id": f"INJ-{len(self.entries) + 1:06d}",
            "kind": kind,
            "dataset": ds.name,
            "xpt_row": row_idx + 1,
            "column": column,
            "site": site,
            "subject": subject,
            "raw_original": raw_original,
            "raw_injected": raw_injected,
            **exp,
        }
        if extra:
            entry.update(extra)
        self.entries.append(entry)
        return entry

    def _sample_cells(self, kind: str, candidates: list, k: int, stream_name: str) -> list:
        if k <= 0 or not candidates:
            return []
        picked = self.stream(f"{kind}/{stream_name}").sample(candidates, min(k, len(candidates)))
        return sorted(picked, key=lambda x: (self.ds_order[x[0]], x[1], x[2]))

    def _columns_cell_candidates(
        self,
        columns: list[tuple[str, str]],
        pred,
        skip_used: bool = True,
    ) -> list[tuple[str, int, str]]:
        out = []
        for ds_name, col_name in columns:
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            if col is None:
                continue
            for row_idx in range(ds.base_rows):
                if skip_used and not self._clean_cell(ds_name, row_idx, col_name):
                    continue
                v = ds.rows[row_idx][col.index]
                if pred(ds, row_idx, col, v):
                    out.append((ds_name, row_idx, col_name))
        return out

    # --- run -----------------------------------------------------------------------------
    def run(self) -> dict:
        targets = self._targets()
        if self.rate > 0:
            for kind in self.kinds:
                before = len(self.entries)
                fn = getattr(self, f"_kind_{kind}")
                try:
                    fn(targets[kind])
                except _NoCandidate as exc:
                    self.skipped.append({"kind": kind, "reason": str(exc)})
                    continue
                if len(self.entries) == before and targets[kind] > 0:
                    self.skipped.append({"kind": kind, "reason": "no eligible candidate cell"})
        return self._build_document()

    # --- kind: subject_id_format ---------------------------------------------------------
    def _reformat_subjects(self, key: str, variant: int) -> str:
        if variant == 0:
            parts = re.split(r"(-)", key)
            new_parts = []
            for p in parts:
                if p.isdigit() and len(p) > 1 and p.startswith("0"):
                    new_parts.append(p.lstrip("0") or "0")
                else:
                    new_parts.append(p)
            out = "".join(new_parts)
            if out != key:
                return out
        if "-" in key:
            out = key.replace("-", "_") if variant == 1 else key.replace("-", "")
            if out != key:
                return out
        return key

    def _kind_subject_id_format(self, k: int) -> None:
        dm = self.pkg.datasets.get("DM")
        if dm is None or dm.index("SUBJID") is None:
            raise _NoCandidate("no DM.SUBJID")
        uid = dm.index("SUBJID")
        all_subjects: set[str] = set()
        row_count: dict[str, int] = {}
        for ds in self.pkg.datasets_in_order:
            ci = ds.index("SUBJID")
            if ci is None:
                continue
            for row in ds.rows[: ds.base_rows]:
                v = row[ci]
                if isinstance(v, str) and v:
                    all_subjects.add(v)
                    row_count[v] = row_count.get(v, 0) + 1
        existing = set(all_subjects)
        made = 0
        my_entries = 0
        while my_entries < k:
            cands = []
            for subj in sorted(all_subjects):
                for variant in (0, 1):
                    new = self._reformat_subjects(subj, variant)
                    if new != subj and new not in existing:
                        cands.append((row_count.get(subj, 0), subj, new, variant))
                        break
            if not cands:
                break
            cands.sort(key=lambda x: (x[0], x[1]))
            _, old, new, variant = cands[0]
            # every row of the subject, in every dataset (DM included: same key everywhere)
            renamed_cells = 0
            for ds in self.pkg.datasets_in_order:
                ci = ds.index("SUBJID")
                if ci is None:
                    continue
                col = ds.columns[ci]
                for row_idx in range(ds.base_rows):
                    if ds.rows[row_idx][ci] == old and self._clean_cell(ds.name, row_idx, "SUBJID"):
                        self._set_cell(ds, row_idx, col, new, odm=False)
                        self._add_entry(
                            "subject_id_format",
                            ds,
                            row_idx,
                            "SUBJID",
                            old,
                            new,
                            extra={"old_subject": old, "new_subject": new, "variant": variant,
                                   "scope": "every dataset of the subject"},
                            site=ds.rows[row_idx][ds.index("SITEID")] if ds.index("SITEID") is not None else None,
                            subject=old,
                        )
                        renamed_cells += 1
                        my_entries += 1
            if renamed_cells == 0:
                existing.add(new)
                continue
            self.odm_renames[old] = new
            self.csv_renames[old] = new
            existing.add(new)
            made += 1

    # --- kind: date_format_site ----------------------------------------------------------
    def _kind_date_format_site(self, k: int) -> None:
        if not self.discovery.date_columns:
            raise _NoCandidate("no date columns")
        by_site: dict[str, list] = {}
        for ds_name, col_name in self.discovery.date_columns:
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            si = ds.index("SITEID")
            if col is None or si is None:
                continue
            for row_idx in range(ds.base_rows):
                if not self._clean_cell(ds_name, row_idx, col_name):
                    continue
                val = ds.rows[row_idx][col.index]
                parsed = parse_complete_date(val)
                if parsed is None:
                    continue
                site = ds.rows[row_idx][si]
                if not isinstance(site, str) or not site:
                    continue
                by_site.setdefault(site, []).append((ds_name, row_idx, col_name, val, parsed))
        if not by_site:
            raise _NoCandidate("no complete DD MON YYYY date cells with a site")
        site = sorted(by_site, key=lambda s: (len(by_site[s]), s))[0]
        cells = sorted(by_site[site], key=lambda x: (self.ds_order[x[0]], x[1], x[2]))
        orientation = self.stream("date_format_site/orientation").choice(["mdy", "dmy"])
        fmt = ORIENTATION_MDY if orientation == "mdy" else ORIENTATION_DMY
        for ds_name, row_idx, col_name, old, (year, mon, day) in cells:
            if not self._clean_cell(ds_name, row_idx, col_name):
                continue
            if orientation == "mdy":
                new = f"{mon:02d}/{day:02d}/{year:04d}"
            else:
                new = f"{day:02d}/{mon:02d}/{year:04d}"
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            self._set_cell(ds, row_idx, col, new)
            ambiguous = day <= 12 and day != mon
            self._add_entry(
                "date_format_site",
                ds,
                row_idx,
                col_name,
                old,
                new,
                extra={"format": fmt, "site_scope": site, "ambiguous": ambiguous},
                site=site,
                expected_override={
                    "expected_outcome": (
                        "T3 AMBIGUOUS_FORMAT where day <= 12 and differs from the month (signed "
                        "per-site date policy); unambiguous cells parse under the site policy"
                    )
                },
            )

    # --- date cell kinds -----------------------------------------------------------------
    def _pick_date_cells(self, kind: str, k: int, pred=None) -> list[tuple[str, int, str, str, tuple]]:
        def ok(ds, row_idx, col, v):
            parsed = parse_complete_date(v)
            return parsed is not None and (pred is None or pred(ds, row_idx, col, v, parsed))

        base = self._columns_cell_candidates(self.discovery.date_columns, ok)
        picked = self._sample_cells(kind, base, k, "cells")
        out = []
        for ds_name, row_idx, col_name in picked:
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            old = ds.rows[row_idx][col.index]
            out.append((ds_name, row_idx, col_name, old, parse_complete_date(old)))
        return out

    def _kind_partial_date(self, k: int) -> None:
        cells = self._pick_date_cells("partial_date", k)
        if not cells:
            raise _NoCandidate("no complete date cell")
        for i, (ds_name, row_idx, col_name, old, (year, mon, day)) in enumerate(cells):
            variant = i % 3
            if variant == 0:
                new = f"UN-UNK-{year}"
            elif variant == 1:
                new = f"{year}-{mon:02d}"
            else:
                new = "UNK"
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            self._set_cell(ds, row_idx, col, new)
            self._add_entry("partial_date", ds, row_idx, col_name, old, new,
                            extra={"partial_format": ["UN-UNK-YYYY", "YYYY-MM", "UNK"][variant]})

    def _kind_impossible_date(self, k: int) -> None:
        cells = self._pick_date_cells("impossible_date", k)
        if not cells:
            raise _NoCandidate("no complete date cell")
        variants = ("30 FEB {y}", "31 APR {y}", "15 JUN 1900", "31 DEC 2099")
        for i, (ds_name, row_idx, col_name, old, (year, mon, day)) in enumerate(cells):
            v = variants[i % len(variants)]
            new = v.format(y=year if 2000 <= year <= 2030 else 2025)
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            self._set_cell(ds, row_idx, col, new)
            self._add_entry("impossible_date", ds, row_idx, col_name, old, new,
                            extra={"kind_of_error": "no such calendar date / out of plausible range"})

    def _compute_extraction_cutoff(self) -> dt.date:
        cutoff = None
        for ds_name, col_name in self.discovery.date_columns:
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            if col is None:
                continue
            for row in ds.rows[: ds.base_rows]:
                parsed = parse_complete_date(row[col.index])
                if parsed is None:
                    continue
                d = dt.date(*parsed)
                if cutoff is None or d > cutoff:
                    cutoff = d
        return cutoff or dt.date(2026, 1, 1)

    def _kind_future_date(self, k: int) -> None:
        cutoff = self._extraction_cutoff
        future_year = max(cutoff.year + 2, 2027)
        cells = self._pick_date_cells("future_date", k)
        if not cells:
            raise _NoCandidate("no complete date cell")
        for i, (ds_name, row_idx, col_name, old, (year, mon, day)) in enumerate(cells):
            new = f"15 JAN {future_year + (i % 2)}"
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            self._set_cell(ds, row_idx, col, new)
            self._add_entry("future_date", ds, row_idx, col_name, old, new,
                            extra={"extraction_reference": cutoff.isoformat(), "future_year": future_year})

    # --- kind: unit_swap -----------------------------------------------------------------
    def _convert_unit(self, family: str, dec: Decimal, norm_unit: str) -> tuple[Decimal, str, str]:
        """Returns (converted, target unit display key, factor text)."""
        if family == "weight":
            if norm_unit == "kg":
                return (dec * Decimal("2.2046226218")), "lb", "x 2.2046226218 (exact: 1 kg = 2.2046226218 lb)"
            return (dec / Decimal("2.2046226218")), "kg", "/ 2.2046226218 (exact: 1 lb = 0.45359237 kg)"
        if family == "height":
            if norm_unit == "cm":
                return (dec / Decimal("2.54")), "in", "/ 2.54 (exact: 1 in = 2.54 cm)"
            return (dec * Decimal("2.54")), "cm", "x 2.54 (exact: 1 in = 2.54 cm)"
        if family == "temperature":
            if norm_unit == "c":
                return (dec * Decimal(9) / Decimal(5) + Decimal(32)), "f", "(C x 9/5) + 32"
            return ((dec - Decimal(32)) * Decimal(5) / Decimal(9)), "c", "(F - 32) x 5/9"
        raise ValueError(family)

    def _target_unit_display(self, norm_unit: str, original: str) -> str:
        table = {
            "kg": "lb", "lb": "kg", "cm": "in", "in": "cm", "c": "f", "f": "c",
            "mg/dl": "mmol/L", "mmol/l": "mg/dL",
        }
        tgt = table[norm_unit]
        if tgt in ("mmol/L", "mg/dL"):
            return tgt
        return tgt.upper() if original.isupper() else tgt.lower()

    def _lab_factor_is_cholesterol(self, ds: Any, row: list[Any]) -> bool:
        for c in Discovery._test_columns(ds):
            v = row[c.index]
            if isinstance(v, str) and "chol" in v.lower():
                return True
        return False

    def _kind_unit_swap(self, k: int) -> None:
        pairs = self.discovery.unit_pairs
        if not pairs:
            raise _NoCandidate("no convertible value/unit column pair")
        candidates = []
        for pair in pairs:
            ds = self._ds(pair["dataset"])
            vcol = ds.col(pair["value_column"])
            ucol = ds.col(pair["unit_column"])
            if vcol is None or ucol is None:
                continue
            for row_idx in range(ds.base_rows):
                if not self._clean_cell(ds.name, row_idx, vcol.xpt):
                    continue
                if not self._clean_cell(ds.name, row_idx, ucol.xpt):
                    continue
                row = ds.rows[row_idx]
                val = row[vcol.index]
                unit = row[ucol.index]
                if not isinstance(unit, str):
                    continue
                norm_unit = KNOWN_UNITS_LOOKUP(unit)
                if norm_unit not in ("kg", "lb", "cm", "in", "c", "f", "mg/dl", "mmol/l"):
                    continue
                if pair["family"] == "lab_glucose_cholesterol":
                    if not self.discovery.test_is_glucose_or_cholesterol(ds, row):
                        continue
                if parse_decimal(val) is None:
                    continue
                candidates.append((ds.name, row_idx, pair["value_column"], pair["unit_column"], pair["family"], norm_unit))
        if not candidates:
            raise _NoCandidate("no eligible unit pair row")
        picked = self._sample_cells(
            "unit_swap", [(c[0], c[1], c[2]) for c in candidates], k, "cells"
        )
        index = {(c[0], c[1], c[2]): c for c in candidates}
        for ds_name, row_idx, vcol_name in picked:
            _, _, _, ucol_name, family, norm_unit = index[(ds_name, row_idx, vcol_name)]
            ds = self._ds(ds_name)
            vcol = ds.col(vcol_name)
            ucol = ds.col(ucol_name)
            row = ds.rows[row_idx]
            old_val = row[vcol.index]
            old_unit = row[ucol.index]
            dec = parse_decimal(old_val)
            if dec is None:
                continue
            chol = family == "lab_glucose_cholesterol" and self._lab_factor_is_cholesterol(ds, row)
            if family == "lab_glucose_cholesterol":
                # exact molar-mass factors: glucose 180.1559 g/mol (mg/dL -> mmol/L: / 18.01559),
                # cholesterol 386.65 g/mol (mg/dL -> mmol/L: / 38.67)
                divisor = Decimal("38.67") if chol else Decimal("18.01559")
                if norm_unit == "mg/dl":
                    new_dec = dec / divisor
                    factor_txt = f"/ {divisor} ({'cholesterol' if chol else 'glucose'} mg/dL -> mmol/L)"
                else:
                    new_dec = dec * divisor
                    factor_txt = f"x {divisor} ({'cholesterol' if chol else 'glucose'} mmol/L -> mg/dL)"
                places = 2
            else:
                new_dec, _, factor_txt = self._convert_unit(family, dec, norm_unit)
                places = 1
            new_val = _fmt_decimal(new_dec, places)
            new_unit = self._target_unit_display(norm_unit, old_unit.strip())
            if new_val == str(old_val) and new_unit == str(old_unit):
                continue
            self._set_cell(ds, row_idx, vcol, new_val)
            self._set_cell(ds, row_idx, ucol, new_unit)
            self._add_entry(
                "unit_swap",
                ds,
                row_idx,
                vcol_name,
                old_val,
                new_val,
                extra={
                    "unit_column": ucol_name,
                    "unit_original": old_unit,
                    "unit_injected": new_unit,
                    "family": family,
                    "conversion": factor_txt,
                    "related_columns": [ucol_name],
                },
            )

    # --- numeric kinds -------------------------------------------------------------------
    def _decimal_shift_options(self, ds: Any, row: list[Any], col: Any) -> tuple[list[tuple[Decimal, Decimal]], tuple[Decimal, Decimal] | None]:
        old = row[col.index]
        dec = parse_decimal(old)
        if dec is None or dec == 0:
            return [], None
        prange = self.discovery.physiological_range(ds, row, col)
        if prange is None:
            return [], None
        lo, hi = prange
        options = []
        for factor in (Decimal(10), Decimal("0.1")):
            candidate = dec * factor
            if (lo > 0 and candidate < lo / 2) or (hi > 0 and candidate > hi * 2):
                options.append((factor, candidate))
        return options, prange

    def _kind_decimal_shift(self, k: int) -> None:
        cols = self.discovery.measurement_columns
        if not cols:
            raise _NoCandidate("no semantic numeric measurement column")

        def ok(ds, row_idx, col, v):
            if ds.kind == "lab_transfer" and not self.discovery.lab_row_usable(ds, ds.rows[row_idx]):
                return False
            options, _ = self._decimal_shift_options(ds, ds.rows[row_idx], col)
            return bool(options)

        base = self._columns_cell_candidates(cols, ok)
        picked = self._sample_cells("decimal_shift", base, k, "cells")
        if not picked:
            raise _NoCandidate("no semantic numeric cell with a clearly out-of-range decimal shift")
        side = self.stream("decimal_shift/direction")
        for ds_name, row_idx, col_name in picked:
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            row = ds.rows[row_idx]
            old = row[col.index]
            options, prange = self._decimal_shift_options(ds, row, col)
            if not options or prange is None:
                continue
            lo, hi = prange
            factor, new_dec = options[side.below(len(options))]
            new = format(new_dec, "f")
            if new == str(old):
                continue
            self._set_cell(ds, row_idx, col, new)
            self._add_entry("decimal_shift", ds, row_idx, col_name, old, new,
                            extra={"factor": str(factor), "direction": "x10" if factor == 10 else "/10",
                                   "plausible_range": [str(lo), str(hi)]})

    def _kind_decimal_comma(self, k: int) -> None:
        cols = self.discovery.decimal_comma_columns
        if not cols:
            raise _NoCandidate("no semantic numeric measurement column with a decimal point")

        def ok(ds, row_idx, col, v):
            if not (isinstance(v, str) and "." in v and parse_decimal(v) is not None):
                return False
            if ds.kind == "lab_transfer" and not self.discovery.lab_row_usable(ds, ds.rows[row_idx]):
                return False
            return True

        base = self._columns_cell_candidates(cols, ok)
        picked = self._sample_cells("decimal_comma", base, k, "cells")
        if not picked:
            raise _NoCandidate("no decimal-point value")
        for ds_name, row_idx, col_name in picked:
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            old = ds.rows[row_idx][col.index]
            if not isinstance(old, str) or "." not in old:
                continue
            new = old.replace(".", ",")
            self._set_cell(ds, row_idx, col, new)
            self._add_entry("decimal_comma", ds, row_idx, col_name, old, new)

    def _kind_out_of_range(self, k: int) -> None:
        cats = self.discovery.out_of_range_columns
        if not cats:
            raise _NoCandidate("no semantic weight/systolic/age/height/pulse/temperature column")
        order = [c for c in ("weight", "systolic", "age", "height", "pulse", "diastolic", "temperature") if c in cats]
        pools: dict[str, list] = {}
        for cat in order:
            cols = cats[cat]

            def ok(ds, row_idx, col, v, cat=cat):
                return parse_decimal(v) is not None

            pools[cat] = self._columns_cell_candidates(cols, ok)
        if not any(pools.values()):
            raise _NoCandidate("no numeric cell in out-of-range categories")
        cycles = {}
        for cat in order:
            cands = pools[cat]
            cycles[cat] = self.stream(f"out_of_range/{cat}").sample(cands, len(cands)) if cands else []
        picked: list[tuple[str, str, int, str]] = []
        seen = set()
        while len(picked) < k:
            progressed = False
            for cat in order:
                arr = cycles[cat]
                while arr:
                    cell = arr.pop(0)
                    if cell in seen:
                        continue
                    seen.add(cell)
                    picked.append((cat, cell[0], cell[1], cell[2]))
                    progressed = True
                    break
                if len(picked) >= k:
                    break
            if not progressed:
                break
        if not picked:
            raise _NoCandidate("no eligible numeric cell")
        for cat, ds_name, row_idx, col_name in picked:
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            row = ds.rows[row_idx]
            old = row[col.index]
            unit_key = self.discovery.measurement_unit_key(ds, row, col)
            if cat == "weight":
                new = "1500" if unit_key == "weight_lb" else "700"
            elif cat == "height":
                new = "120" if unit_key == "height_in" else "300"
            elif cat == "temperature":
                new = "140" if unit_key == "temperature_f" else "60"
            elif cat == "systolic":
                new = "400"
            elif cat == "diastolic":
                new = "250"
            elif cat == "pulse":
                new = "400"
            elif cat == "age":
                new = "-5"
            else:
                continue
            self._set_cell(ds, row_idx, col, new)
            self._add_entry("out_of_range", ds, row_idx, col_name, old, new,
                            extra={"category": cat, "unit": unit_key,
                                   "physiologically_impossible": True})

    # --- codelist_typo -------------------------------------------------------------------
    def _typo_variants(self, value: str) -> list[str]:
        v = value
        out = []
        if v.upper() == "M":
            out += ["Male", "m", " M", "MALE"]
        elif v.upper() == "F":
            out += ["Femle", "Female", "f", " F"]
        elif v.upper() == "Y":
            out += ["y", "Yes", " Y", "YE"]
        elif v.upper() == "N":
            out += ["n", "No", " N", "NO"]
        else:
            if len(v) >= 3 and any(ch.isalpha() for ch in v):
                m = len(v) // 2
                out.append(v[:m] + v[m + 1:])
                if len(v) >= 2 and v[0] != v[1]:
                    out.append(v[0] + v[1] + v[0] + v[3:] if len(v) >= 4 else v[1] + v[0])
            out += [v.lower(), v.upper(), v.capitalize(), " " + v]
        seen = set()
        result = []
        for x in out:
            if x != value and x and x not in seen:
                seen.add(x)
                result.append(x)
        return result

    def _kind_codelist_typo(self, k: int) -> None:
        cols = self.discovery.codelist_columns
        if not cols:
            raise _NoCandidate("no text-coded low-cardinality column")
        base = self._columns_cell_candidates(
            cols, lambda ds, r, c, v: (
                isinstance(v, str) and v.strip() != "" and 1 <= len(v) <= 30
                and parse_decimal(v) is None and any(ch.isalpha() for ch in v)
            )
        )
        picked = self._sample_cells("codelist_typo", base, k, "cells")
        if not picked:
            raise _NoCandidate("no text-coded cell")
        typo_stream = self.stream("codelist_typo/choice")
        for ds_name, row_idx, col_name in picked:
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            old = ds.rows[row_idx][col.index]
            if not isinstance(old, str) or parse_decimal(old) is not None:
                continue
            distinct = self._distinct(ds, col)
            options = [x for x in self._typo_variants(old) if x not in distinct]
            if not options:
                continue
            new = options[typo_stream.below(len(options))]
            if len(new.encode("utf-8")) > 200:
                continue
            self._set_cell(ds, row_idx, col, new)
            self._add_entry("codelist_typo", ds, row_idx, col_name, old, new,
                            extra={"original_code": old, "text_code": True,
                                   "looks_like": "typo/case/space/synonym"})

    # --- free text kinds -----------------------------------------------------------------
    def _kind_whitespace(self, k: int) -> None:
        cols = self.discovery.free_text_columns
        if not cols:
            raise _NoCandidate("no free-text column")
        base = self._columns_cell_candidates(
            cols, lambda ds, r, c, v: isinstance(v, str) and v.strip() != "" and len(v.encode("utf-8")) < 190
        )
        picked = self._sample_cells("whitespace", base, k, "cells")
        if not picked:
            raise _NoCandidate("no free-text cell")
        for i, (ds_name, row_idx, col_name) in enumerate(picked):
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            old = ds.rows[row_idx][col.index]
            if not isinstance(old, str):
                continue
            variant = i % 5
            if variant == 0:
                new = "  " + old
                desc = "two leading spaces"
            elif variant == 1:
                new = old + "\t"
                desc = "trailing tab (XPT v5 pads trailing spaces)"
            elif variant == 2:
                new = old + " "
                desc = "trailing NO-BREAK SPACE (U+00A0)"
            elif variant == 3:
                new = "\t" + old
                desc = "leading tab"
            else:
                new = old.replace(" ", " ", 1) if " " in old else " " + old
                desc = "NO-BREAK SPACE (U+00A0)"
            if new == old or len(new.encode("utf-8")) > 200:
                continue
            self._set_cell(ds, row_idx, col, new)
            self._add_entry("whitespace", ds, row_idx, col_name, old, new,
                            extra={"whitespace": desc})

    # Only code points whose UTF-8 continuation byte is defined in cp1252, so the mojibake
    # text is real cp1252 text (never a replacement character).
    ACCENT_MAP = {
        "a": "á", "e": "é", "i": "í", "o": "ó", "u": "ú", "n": "ñ",
        "E": "É", "O": "Ó", "U": "Ú", "N": "Ñ",
    }

    def _accent_base(self, text: str, stream: Stream) -> tuple[str, str | None]:
        """A plausible UTF-8 text with an accented character / micro sign."""
        positions = [i for i, ch in enumerate(text) if ch in self.ACCENT_MAP]
        if positions:
            i = positions[stream.below(len(positions))]
            base = text[:i] + self.ACCENT_MAP[text[i]] + text[i + 1:]
            return base, f"accented {text[i]!r} -> {self.ACCENT_MAP[text[i]]!r}"
        low = text.lower()
        if "ug" in low:
            i = low.index("ug")
            return text[:i] + "µg" + text[i + 2:], "inserted 'µg'"
        if "mg" in low:
            i = low.index("mg")
            return text[:i] + "mg (µg)" + text[i:], "inserted 'µg'"
        return text + " (José)", "appended 'José'"

    def _kind_mojibake(self, k: int) -> None:
        cols = self.discovery.free_text_columns
        if not cols:
            raise _NoCandidate("no free-text column")
        base_cells = self._columns_cell_candidates(
            cols, lambda ds, r, c, v: isinstance(v, str) and v.strip() != "" and len(v.encode("utf-8")) < 150
        )
        nonascii = []
        for cell in base_cells:
            ds = self._ds(cell[0])
            col = ds.col(cell[2])
            if any(ord(ch) > 127 for ch in str(ds.rows[cell[1]][col.index])):
                nonascii.append(cell)
        nonascii_set = set(nonascii)
        ascii_cells = [cell for cell in base_cells if cell not in nonascii_set]
        picked = []
        if nonascii:
            picked.extend(self._sample_cells("mojibake", nonascii, min(k, len(nonascii)), "nonascii"))
        if len(picked) < k and ascii_cells:
            rest = k - len(picked)
            picked.extend(self._sample_cells("mojibake", ascii_cells, min(rest, len(ascii_cells)), "ascii"))
        picked = sorted(set(picked), key=lambda x: (self.ds_order[x[0]], x[1], x[2]))
        if not picked:
            raise _NoCandidate("no free-text cell")
        insert_stream = self.stream("mojibake/insert")
        for ds_name, row_idx, col_name in picked:
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            old = ds.rows[row_idx][col.index]
            if not isinstance(old, str):
                continue
            had_non_ascii = any(ord(ch) > 127 for ch in old)
            if had_non_ascii:
                base_text = old
                inserted = None
            else:
                base_text, inserted = self._accent_base(old, insert_stream)
            new = _mojibake(base_text)
            if new is None or new == old or "�" in new or len(new.encode("utf-8")) > 200:
                continue
            self._set_cell(ds, row_idx, col, new)
            self._add_entry(
                "mojibake", ds, row_idx, col_name, old, new,
                extra={"mojibake_of": base_text, "original_had_non_ascii": had_non_ascii,
                       "inserted": inserted, "step": "UTF-8 bytes decoded as cp1252"},
            )

    def _kind_truncated_text(self, k: int) -> None:
        cols = self.discovery.free_text_columns
        if not cols:
            raise _NoCandidate("no free-text column")
        base = self._columns_cell_candidates(
            cols, lambda ds, r, c, v: isinstance(v, str) and len(v) > 8
        )
        picked = self._sample_cells("truncated_text", base, k, "cells")
        if not picked:
            raise _NoCandidate("no free-text cell longer than 8 chars")
        for i, (ds_name, row_idx, col_name) in enumerate(picked):
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            old = ds.rows[row_idx][col.index]
            if not isinstance(old, str) or len(old) <= 8:
                continue
            limit = 8 if i % 2 == 0 else 20
            if len(old) <= limit:
                limit = 8
            new = old[:limit]
            if new == old:
                continue
            self._set_cell(ds, row_idx, col, new)
            self._add_entry("truncated_text", ds, row_idx, col_name, old, new,
                            extra={"truncated_to": limit, "original_length": len(old)})

    def _kind_missing_required(self, k: int) -> None:
        cols = self.discovery.required_columns
        if not cols:
            raise _NoCandidate("no required-like item column")
        base = self._columns_cell_candidates(
            cols, lambda ds, r, c, v: isinstance(v, str) and v.strip() != ""
        )
        picked = self._sample_cells("missing_required", base, k, "cells")
        if not picked:
            raise _NoCandidate("no non-empty required cell")
        for ds_name, row_idx, col_name in picked:
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            old = ds.rows[row_idx][col.index]
            if not isinstance(old, str) or old == "":
                continue
            self._set_cell(ds, row_idx, col, "", odm=True)
            self._add_entry("missing_required", ds, row_idx, col_name, old, "")

    def _kind_visit_mislabel(self, k: int) -> None:
        cols = self.discovery.visit_columns
        if not cols:
            raise _NoCandidate("no VISIT column")
        base = self._columns_cell_candidates(
            cols, lambda ds, r, c, v: isinstance(v, str) and v.strip() != ""
        )
        picked = self._sample_cells("visit_mislabel", base, k, "cells")
        if not picked:
            raise _NoCandidate("no non-empty VISIT cell")
        labels = ("Visit 2b", "UNSCHED")
        for i, (ds_name, row_idx, col_name) in enumerate(picked):
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            old = ds.rows[row_idx][col.index]
            if not isinstance(old, str):
                continue
            new = labels[i % 2]
            if new == old:
                new = labels[(i + 1) % 2]
            self._set_cell(ds, row_idx, col, new)
            self._add_entry("visit_mislabel", ds, row_idx, col_name, old, new,
                            extra={"planned_visit": old})

    def _kind_censored_lab(self, k: int) -> None:
        cols = self.discovery.lab_result_columns
        if not cols:
            raise _NoCandidate("no lab result column")
        candidates: list[tuple[str, int, str, str, str]] = []
        for ds_name, col_name in cols:
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            if col is None:
                continue
            for row_idx in range(ds.base_rows):
                if not self._clean_cell(ds_name, row_idx, col_name):
                    continue
                row = ds.rows[row_idx]
                if ds.kind == "lab_transfer" and not self.discovery.lab_row_usable(ds, row):
                    continue
                dec = parse_decimal(row[col.index])
                if dec is None or dec < 0:
                    continue
                if dec < 1:
                    limit = "0.5" if dec < Decimal("0.5") else "1.0"
                    # the injected limit is just above the original value (below quantification)
                    candidates.append((ds_name, row_idx, col_name, "lower", f"<{limit}"))
                elif dec >= 100:
                    exp = int(math.floor(math.log10(float(dec))))
                    limit = Decimal(10) ** exp
                    if dec <= limit:
                        limit = Decimal(10) ** (exp - 1)
                    if limit <= 0 or dec <= limit:
                        continue
                    txt = format(limit, "f")
                    if "." in txt:
                        txt = txt.rstrip("0").rstrip(".")
                    candidates.append((ds_name, row_idx, col_name, "upper", f">{txt}"))
        if not candidates:
            raise _NoCandidate("no low/high lab result near a plausible quantification limit")
        lower = [c for c in candidates if c[3] == "lower"]
        upper = [c for c in candidates if c[3] == "upper"]
        picked = []
        if lower and upper:
            n_low = (k + 1) // 2
            picked.extend(self._sample_cells("censored_lab", [(c[0], c[1], c[2]) for c in lower],
                                             min(n_low, len(lower)), "lower"))
            picked.extend(self._sample_cells("censored_lab", [(c[0], c[1], c[2]) for c in upper],
                                             min(k - len(picked), len(upper)), "upper"))
            if len(picked) < k:
                picked.extend(self._sample_cells(
                    "censored_lab", [(c[0], c[1], c[2]) for c in candidates], k - len(picked), "fill"))
            picked = sorted(set(picked), key=lambda x: (self.ds_order[x[0]], x[1], x[2]))
        elif candidates:
            picked = self._sample_cells(
                "censored_lab", [(c[0], c[1], c[2]) for c in candidates], k, "cells"
            )
        meta = {(c[0], c[1], c[2]): c for c in candidates}
        if not picked:
            raise _NoCandidate("no low/high lab result")
        for ds_name, row_idx, col_name in picked:
            _, _, _, mode, new = meta[(ds_name, row_idx, col_name)]
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            old = ds.rows[row_idx][col.index]
            self._set_cell(ds, row_idx, col, new)
            self._add_entry(
                "censored_lab", ds, row_idx, col_name, old, new,
                extra={"censor": "lower" if mode == "lower" else "upper",
                       "quantification_limit": new,
                       "consistent_with_original": True},
            )

    # --- timezone_shift ------------------------------------------------------------------
    def _site_offset(self, site: str | None) -> int:
        s = self.stream(f"timezone_shift/offset/{site or 'unknown'}")
        return s.choice([-1, 1])

    def _kind_timezone_shift(self, k: int) -> None:
        cols = self.discovery.time_columns
        if not cols:
            raise _NoCandidate("no SAS datetime or HH:MM time column")
        candidates = []
        for spec in cols:
            ds = self._ds(spec["dataset"])
            col = ds.col(spec["column"])
            if col is None:
                continue
            si = ds.index("SITEID")
            for row_idx in range(ds.base_rows):
                if not self._clean_cell(ds.name, row_idx, col.xpt):
                    continue
                v = ds.rows[row_idx][col.index]
                if spec["type"] == "num_datetime":
                    if v is None or not isinstance(v, (int, float)):
                        continue
                else:
                    if not isinstance(v, str) or not TIME_RE.match(v.strip()):
                        continue
                site = ds.rows[row_idx][si] if si is not None else None
                candidates.append((ds.name, row_idx, col.xpt, spec["type"], site))
        if not candidates:
            raise _NoCandidate("no non-empty time cell")
        picked = self._sample_cells(
            "timezone_shift", [(c[0], c[1], c[2]) for c in candidates], k, "cells"
        )
        meta = {(c[0], c[1], c[2]): c for c in candidates}
        for ds_name, row_idx, col_name in picked:
            _, _, _, typ, site = meta[(ds_name, row_idx, col_name)]
            ds = self._ds(ds_name)
            col = ds.col(col_name)
            old = ds.rows[row_idx][col.index]
            offset = self._site_offset(site if isinstance(site, str) else None)
            if typ == "num_datetime":
                new = float(old) + offset * 3600.0
                desc = "SAS datetime + offset hours"
            else:
                text = old.strip()
                parts = text.split(":")
                hour = (int(parts[0]) + offset) % 24
                parts[0] = f"{hour:02d}" if len(parts[0]) == 2 else str(hour)
                new = ":".join(parts)
                desc = "HH:MM time shifted by offset hours"
            self._set_cell(ds, row_idx, col, new)
            self._add_entry(
                "timezone_shift",
                ds,
                row_idx,
                col_name,
                old,
                new,
                extra={"offset_hours": offset, "mode": "DST shift" if abs(offset) == 1 else "UTC",
                       "detail": desc},
                site=site if isinstance(site, str) else None,
            )

    # --- row-adding kinds ----------------------------------------------------------------
    def _kind_exact_duplicate(self, k: int) -> None:
        cands = []
        for ds in self.pkg.datasets_in_order:
            if not ds.base_rows:
                continue
            for row_idx in range(ds.base_rows):
                if (ds.name, row_idx) in self.touched_rows:
                    continue
                cands.append((ds.name, row_idx, ds.columns[0].xpt))
        if not cands:
            raise _NoCandidate("no clean row to duplicate")
        picked = self._sample_cells("exact_duplicate", cands, k, "rows")
        if not picked:
            raise _NoCandidate("no clean row to duplicate")
        for ds_name, row_idx, _ in picked:
            ds = self._ds(ds_name)
            if (ds.name, row_idx) in self.touched_rows:
                continue
            if row_idx >= ds.base_rows:
                continue
            new_row = copy.copy(ds.rows[row_idx])
            ds.rows.append(new_row)
            ds.dirty = True
            new_idx = len(ds.rows) - 1
            self.rows_added += 1
            self.touched_rows.add((ds.name, row_idx))
            rid_col = ds.index("RECORDID")
            rid = new_row[rid_col] if rid_col is not None else None
            site, subject = self.pkg.row_site_subject(ds, new_row)
            self._add_entry(
                "exact_duplicate",
                ds,
                new_idx,
                "*",
                None,
                None,
                extra={
                    "original_xpt_row": row_idx + 1,
                    "record_id": rid,
                    "site": site,
                    "subject": subject,
                    "odm": "the ODM holds the record once (as BP-05 / NN-01)",
                    "duplicate_of_row": row_idx + 1,
                },
                site=site,
                subject=subject,
            )

    def _kind_key_conflict(self, k: int) -> None:
        lab = [d for d in self.pkg.datasets_in_order if d.kind == "lab_transfer"]
        if not lab:
            raise _NoCandidate("no lab_transfer dataset for a structural-key conflict")
        cands = []
        for ds in lab:
            ui = ds.index("SUBJID")
            vi = ds.index("VISIT")
            if ui is None or vi is None:
                continue
            test_cols = Discovery._test_columns(ds)
            if not test_cols:
                test_cols = [ds.col("LBTESTCD")] if ds.col("LBTESTCD") else []
            if not test_cols:
                continue
            res_cols = [ds.col(c) for d, c in self.discovery.lab_result_columns if d == ds.name]
            if not res_cols:
                continue
            res = res_cols[0]
            for row_idx in range(ds.base_rows):
                if (ds.name, row_idx) in self.touched_rows:
                    continue
                if not self._clean_cell(ds.name, row_idx, res.xpt):
                    continue
                if not self.discovery.lab_row_usable(ds, ds.rows[row_idx]):
                    continue
                if parse_decimal(ds.rows[row_idx][res.index]) is None:
                    continue
                cands.append((ds.name, row_idx, res.xpt))
        if not cands:
            raise _NoCandidate("no eligible lab result row")
        picked = self._sample_cells("key_conflict", cands, k, "rows")
        if not picked:
            raise _NoCandidate("no eligible lab result row")
        for ds_name, row_idx, res_name in picked:
            ds = self._ds(ds_name)
            if row_idx >= ds.base_rows or (ds.name, row_idx) in self.touched_rows:
                continue
            res = ds.col(res_name)
            old = ds.rows[row_idx][res.index]
            dec = parse_decimal(old)
            if dec is None:
                continue
            text_old = str(old)
            places = _decimal_places(text_old)
            step = Decimal(1).scaleb(-places) if places else Decimal(1)
            new_dec = dec + 2 * step
            new_val = format(new_dec, "f") if places else format(new_dec, "f")
            if new_val == text_old:
                continue
            new_row = copy.copy(ds.rows[row_idx])
            new_row[res.index] = new_val
            ds.rows.append(new_row)
            ds.dirty = True
            new_idx = len(ds.rows) - 1
            self.rows_added += 1
            self.touched_rows.add((ds.name, row_idx))
            ui = ds.index("SUBJID")
            vi = ds.index("VISIT")
            test_cols = Discovery._test_columns(ds)
            tc = test_cols[0] if test_cols else (ds.col("LBTESTCD") or ds.columns[0])
            site, subject = self.pkg.row_site_subject(ds, new_row)
            self._add_entry(
                "key_conflict",
                ds,
                new_idx,
                res_name,
                old,
                new_val,
                extra={
                    "original_xpt_row": row_idx + 1,
                    "site": site,
                    "subject": subject,
                    "visit": new_row[vi] if vi is not None else None,
                    "test": new_row[tc.index] if tc is not None else None,
                    "structural_key": ["SUBJID", "VISIT", tc.xpt if tc else "TEST"],
                },
                site=site,
                subject=subject,
            )

    def _new_record_id(self, ds: Any, row: list[Any]) -> str | None:
        rid_col = ds.index("RECORDID")
        if rid_col is None:
            return None
        old = row[rid_col]
        used = {str(r[rid_col]) for r in ds.rows[: ds.base_rows] if r[rid_col] not in (None, "")}
        if isinstance(old, str) and old:
            m = re.match(r"^(.*?)(\d+)$", old)
            if m:
                prefix, digits = m.group(1), m.group(2)
                start = int(digits) + 1
                for n in range(start, start + 100000):
                    cand = f"{prefix}{n:0{len(digits)}d}"
                    if cand not in used:
                        return cand
            for n in range(1, 100000):
                cand = f"{old}-ORPH{n}"
                if len(cand) <= 200 and cand not in used:
                    return cand
        return None

    def _kind_orphan_record(self, k: int) -> None:
        known: set[str] = set(self.pkg.subject_keys())
        for ds in self.pkg.datasets_in_order:
            ci = ds.index("SUBJID")
            if ci is None:
                continue
            for row in ds.rows:
                if isinstance(row[ci], str) and row[ci]:
                    known.add(row[ci])
        eligible_ds = [d for d in self.pkg.datasets_in_order if d.index("SUBJID") is not None]
        lab_eligible = [d for d in eligible_ds if d.kind == "lab_transfer"]
        use = lab_eligible or eligible_ds
        if not use:
            raise _NoCandidate("no dataset with SUBJID")
        cands = []
        for ds in use:
            ci = ds.index("SUBJID")
            for row_idx in range(ds.base_rows):
                if (ds.name, row_idx) in self.touched_rows:
                    continue
                if not isinstance(ds.rows[row_idx][ci], str) or not ds.rows[row_idx][ci]:
                    continue
                cands.append((ds.name, row_idx, ds.columns[ci].xpt))
        if not cands:
            raise _NoCandidate("no clean row with SUBJID")
        picked = self._sample_cells("orphan_record", cands, k, "rows")
        if not picked:
            raise _NoCandidate("no clean row with SUBJID")
        made = 0
        for ds_name, row_idx, col_name in picked:
            ds = self._ds(ds_name)
            if row_idx >= ds.base_rows or (ds.name, row_idx) in self.touched_rows:
                continue
            ci = ds.index("SUBJID")
            old_subject = ds.rows[row_idx][ci]
            if not isinstance(old_subject, str) or not old_subject:
                continue
            new_subject = _transposed_key(old_subject, known, made)
            known.add(new_subject)
            new_row = copy.copy(ds.rows[row_idx])
            new_row[ci] = new_subject
            new_rid = None
            if ds.kind == "crf":
                new_rid = self._new_record_id(ds, new_row)
                rid_col = ds.index("RECORDID")
                if rid_col is not None and new_rid is not None:
                    new_row[rid_col] = new_rid
            ds.rows.append(new_row)
            ds.dirty = True
            new_idx = len(ds.rows) - 1
            self.rows_added += 1
            self.touched_rows.add((ds.name, row_idx))
            made += 1
            site, _ = self.pkg.row_site_subject(ds, new_row)
            self._add_entry(
                "orphan_record",
                ds,
                new_idx,
                col_name,
                old_subject,
                new_subject,
                extra={
                    "original_xpt_row": row_idx + 1,
                    "true_subject": old_subject,
                    "record_id": new_rid,
                    "dataset_kind": ds.kind,
                    "odm": "new XPT row without ODM record is counted as xpt_without_odm (allowed)",
                },
                site=site,
                subject=new_subject,
            )

    # --- document ------------------------------------------------------------------------
    def _candidate_report(self) -> dict:
        d = self.discovery

        def group(pairs):
            out: dict[str, list[str]] = {}
            for ds_name, col in pairs:
                out.setdefault(ds_name, []).append(col)
            return out

        report = {
            "subject_id_format": group(
                [(ds.name, "SUBJID") for ds in self.pkg.datasets_in_order if ds.index("SUBJID") is not None]
            ),
            "date_format_site": group(d.date_columns),
            "partial_date": group(d.date_columns),
            "impossible_date": group(d.date_columns),
            "future_date": group(d.date_columns),
            "unit_swap": {},
            "decimal_shift": group(d.measurement_columns or d.numeric_columns),
            "decimal_comma": group(d.decimal_comma_columns),
            "out_of_range": {
                cat: sorted({f"{ds}.{col}" for ds, col in cols}) for cat, cols in d.out_of_range_columns.items()
            },
            "codelist_typo": group(d.codelist_columns),
            "whitespace": group(d.free_text_columns),
            "mojibake": group(d.free_text_columns),
            "truncated_text": group(d.free_text_columns),
            "missing_required": group(d.required_columns),
            "visit_mislabel": group(d.visit_columns),
            "censored_lab": group(d.lab_result_columns),
            "timezone_shift": {},
            "exact_duplicate": {"*": ["any dataset row (clean)"]},
            "key_conflict": {
                ds.name: [
                    c.xpt for c in ds.columns
                    if c.xpt in ("SUBJID", "VISIT", "LBTESTCD", "LBORRES") or c.item_oid == "LBORRES"
                ]
                for ds in self.pkg.datasets_in_order if ds.kind == "lab_transfer"
            },
            "orphan_record": group(
                [(ds.name, "SUBJID") for ds in self.pkg.datasets_in_order if ds.index("SUBJID") is not None]
            ),
        }
        for pair in self.discovery.unit_pairs:
            report["unit_swap"].setdefault(pair["dataset"], [])
            for c in (pair["value_column"], pair["unit_column"]):
                if c not in report["unit_swap"][pair["dataset"]]:
                    report["unit_swap"][pair["dataset"]].append(c)
        for spec in self.discovery.time_columns:
            report["timezone_shift"].setdefault(spec["dataset"], [])
            if spec["column"] not in report["timezone_shift"][spec["dataset"]]:
                report["timezone_shift"][spec["dataset"]].append(spec["column"])
        return report

    def _build_document(self) -> dict:
        by_kind: dict[str, int] = {k: 0 for k in self.kinds}
        for e in self.entries:
            by_kind[e["kind"]] = by_kind.get(e["kind"], 0) + 1
        doc = {
            "schema": "crucible.injected_defects.v1",
            "injector_version": "1.0.0",
            "set": self.pkg.study,
            "input_hash": getattr(self, "input_hash", None),
            "seed": self.seed,
            "rate": self.rate,
            "kinds": list(self.kinds),
            "weights": {k: self.weights[k] for k in self.kinds},
            "coordinates": "dataset, 1-based xpt_row, column; as in inspect.db and docs/25 §4.1/§5A.4",
            "catalogue": catalogue_doc(),
            "candidate_columns": self._candidate_report(),
            "skipped_kinds": self.skipped,
            "instances": self.entries,
            "summary": {
                "total": len(self.entries),
                "by_kind": {k: by_kind.get(k, 0) for k in self.kinds},
                "rows_added": self.rows_added,
                "datasets_changed": sorted({e["dataset"] for e in self.entries}),
                "odm_cells_updated": sum(len(v) for v in self.odm_updates.values()),
            },
        }
        return doc


def KNOWN_UNITS_LOOKUP(unit: str) -> str | None:
    from .discover import KNOWN_UNITS

    return KNOWN_UNITS.get(unit.strip().lower())


class _NoCandidate(RuntimeError):
    pass


def inject_package(
    set_dir: Path,
    seed: int,
    rate: float,
    out_dir: Path,
    kinds: list[str] | None = None,
    weights: dict[str, float] | None = None,
) -> dict:
    """Inject defects into ``set_dir/source`` and write the package and ``INJECTED.json`` to ``out_dir``."""
    set_dir = Path(set_dir)
    out_dir = Path(out_dir)
    source = set_dir / "source" if (set_dir / "source").is_dir() else set_dir
    if not source.is_dir():
        raise PackageError(f"{set_dir}: no source/ package directory")
    if out_dir.resolve() == source.resolve():
        raise PackageError("the output directory must differ from the input source package")
    input_hash = package_input_hash(source)
    pkg = GenericPackage(source)
    inj = Injector(pkg, seed, rate, kinds, weights, out_dir)
    inj.input_hash = input_hash
    doc = inj.run()
    out_dir.mkdir(parents=True, exist_ok=True)
    out_source = out_dir / "source"
    pkg.copy_source(out_source)
    pkg.write_data(out_source, inj.odm_updates, inj.odm_renames, inj.csv_renames)
    doc["input_hash"] = input_hash
    doc["summary"]["changed_xpts"] = [
        d.name for d in pkg.datasets_in_order if d.dirty
    ]
    write_text(out_dir / "INJECTED.json", json_text(doc, allow_float=True))
    return doc
