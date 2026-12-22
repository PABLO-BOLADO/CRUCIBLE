"""The seeded-defect variant of N_nhanes (docs/25 §5A.4): realistic migration errors on top of the real data.

B_poor's injectors (``sets/b_poor/defects.py``) are methods of its own study model (``Study``/``Row``) and
cannot act on a package converted from other data, so they are not reused as code. What is reused is
their **catalogue**: the same defect classes with the same ``reason_code``, profile and decision
vocabulary as ``docs/25`` §4.1 (``DUPLICATE_ROW`` = BP-05, ``KEY_CONFLICT`` = BP-06, ``ORPHAN_REFERENCE``
= BP-07, ``AMBIGUOUS_FORMAT`` = BP-17, a site-wide unit = BP-21). The ids here are ``NN-01``..``NN-06``.

Rules (as in B_poor): every defect sits on a **different source row** (checked); a defect never touches a
measured value except the one it is about; rows the defect *adds* go to the end of their XPT (the row order
of an XPT is not part of its meaning); the ODM holds a duplicated record once (as BP-05) and the orphan
record under its own subject key.

======  =====================================================  =====================================
 id      defect                                                 expected (reason_code / profile)
======  =====================================================  =====================================
NN-01    exact duplicate rows (2 ``VS``, 2 ``CM``)              ``DUPLICATE_ROW`` T5 -> SKIP
NN-02    one site writes its dates ``MM/DD/YYYY``               ``AMBIGUOUS_FORMAT`` where day and month
         (``DM.RFICDAT``, ``SV.SVSTDAT`` of that site)          are both <= 12 and differ; T3 by a site policy
NN-03    one site reports hemoglobin and MCHC in g/L            T2 ``normalize_unit`` (exact, x 0.1)
         instead of g/dL (``LB.LBORRES`` x 10, ``LBORRESU``)
NN-04    2 ``CM`` rows of a subject key that is not in ``DM``    ``ORPHAN_REFERENCE`` T5 -> CORRECT
NN-05    surrounding whitespace in free text (``CM``)           none: carried as written; T2 by a ``trim`` rule
NN-06    same (subject, visit, test) with a different result    ``KEY_CONFLICT`` T5 (2 pairs)
         (``LB``, 2 pairs)
======  =====================================================  =====================================

Trailing whitespace is a **tab**: XPT v5 pads every character value with spaces to its width, so a trailing
space cannot exist in the file. A tab survives (and is written as ``&#9;`` in the ODM).
"""

from __future__ import annotations

import copy
import dataclasses
from decimal import Decimal

from ...seeds import Seeds
from ..a_control.common import MONTH_NUM

SECOND_FORMAT = "MM/DD/YYYY"
CATALOGUE = [
    {"id": "NN-01", "defect": "Exact duplicate rows", "where": "VS x2, CM x2", "reason_code": "DUPLICATE_ROW",
     "profile": "T5", "decision": "SKIP (NO_INFORMATION: identical on every cell to a loaded row)"},
    {"id": "NN-02", "defect": "A site writes its dates MM/DD/YYYY instead of DD MON YYYY",
     "where": "DM.RFICDAT, SV.SVSTDAT of one site", "reason_code": "AMBIGUOUS_FORMAT", "profile": "T3",
     "decision": "signed per-site date policy (ambiguous cells: day and month both <= 12 and different)"},
    {"id": "NN-03", "defect": "A site reports hemoglobin and MCHC in g/L instead of g/dL",
     "where": "LB.LBORRES, LB.LBORRESU of one site (LBXHGB, LBXMC)", "reason_code": None, "profile": "T2",
     "decision": "AMENDMENT normalize_unit g/L -> g/dL, exact factor 1/10"},
    {"id": "NN-04", "defect": "Records of a subject that is not in DM", "where": "CM x2",
     "reason_code": "ORPHAN_REFERENCE", "profile": "T5", "decision": "CORRECT the subject key"},
    {"id": "NN-05", "defect": "Surrounding whitespace in free text",
     "where": "CM.RXDDRUG x6, CM.RXDRSD1 x2", "reason_code": None, "profile": "T2",
     "decision": "RULEPACK trim; without it the text is carried as written"},
    {"id": "NN-06", "defect": "Same structural key, different result", "where": "LB (subject, visit, test) x2 pairs",
     "reason_code": "KEY_CONFLICT", "profile": "T5", "decision": "CORRECT one row of each pair"},
]


def _cell(dataset: str, row_index: int, column: str, **extra) -> dict:
    """Cells use the generator's coordinates: dataset, 1-based XPT row, column."""
    return {"dataset": dataset, "xpt_row": row_index + 1, "column": column, **extra}


class _Injector:
    def __init__(self, pkg, hist, seeds: Seeds):
        self.pkg, self.hist, self.seeds = pkg, hist, seeds
        self.used: set[tuple] = set()
        self.instances: list[dict] = []

    def take(self, name: str, i: int) -> None:
        if (name, i) in self.used:
            raise RuntimeError(f"two defects on {name} row {i + 1}")
        self.used.add((name, i))

    def pick(self, name: str, k: int, stream: str, pred=lambda i, row: True) -> list[int]:
        d = self.pkg.datasets[name]
        cands = [i for i, r in enumerate(d.rows) if (name, i) not in self.used and i < self.base[name]
                 and pred(i, r)]
        out = self.seeds.stream(f"defects/{stream}").sample(cands, k)
        for i in out:
            self.take(name, i)
        return out

    def add(self, did: str, cells: list[dict], **kw) -> None:
        cat = next(c for c in CATALOGUE if c["id"] == did)
        self.instances.append({"id": did, "cells": cells, "reason_code": cat["reason_code"],
                               "profile": cat["profile"], "decision": cat["decision"], **kw})

    # ------------------------------------------------------------------------------------------
    def run(self) -> list[dict]:
        self.base = {n: len(d.rows) for n, d in self.pkg.datasets.items()}   # added rows are never picked
        sites = self._sites()
        self.nn01_duplicates()
        self.nn02_date_format(sites[0])
        self.nn03_unit_drift(sites[1])
        self.nn04_orphans()
        self.nn05_whitespace()
        self.nn06_key_conflict(sites[1])
        return self.instances

    def _sites(self) -> list[str]:
        """Two distinct sites with at least 8 subjects: the date-format site and the unit site."""
        count: dict[str, int] = {}
        for site, _ in self.pkg.subjects:
            count[site] = count.get(site, 0) + 1
        big = sorted(s for s, n in count.items() if n >= 8)
        return self.seeds.stream("defects/sites").sample(big, 2)

    def _append_copy(self, name: str, i: int, mutate=None) -> int:
        """Append a copy of row ``i`` to the end of dataset ``name`` and return its index."""
        d = self.pkg.datasets[name]
        row = list(d.rows[i])
        d.rows.append(row)
        if d.kind == "crf":
            d.info.append(copy.deepcopy(d.info[i]))
            self.hist.inserts[name].append(self.hist.inserts[name][i])
        if mutate:
            mutate(row, d.info[-1] if d.kind == "crf" else None)
        return len(d.rows) - 1

    # NN-01 ------------------------------------------------------------------------------------
    def nn01_duplicates(self) -> None:
        for name in ("VS", "CM"):
            for i in self.pick(name, 2, f"NN-01/{name}"):
                j = self._append_copy(name, i)
                self.pkg.no_odm.add((name, j))
                self.add("NN-01", [_cell(name, j, "*")], original_xpt_row=i + 1,
                         original_record_id=self.pkg.datasets[name].info[i].record_id,
                         expected_final="NOT_SENT", source_outcome="NO_INFORMATION")

    # NN-02 ------------------------------------------------------------------------------------
    def nn02_date_format(self, site: str) -> None:
        cells, ambiguous = [], 0
        for name, col in (("DM", "RFICDAT"), ("SV", "SVSTDAT")):
            d = self.pkg.datasets[name]
            ci = d.col(col)
            for i, info in enumerate(d.info):
                if info.site != site:
                    continue
                self.take(name, i)
                day, mon, year = d.rows[i][ci].split(" ")
                m = MONTH_NUM[mon]
                amb = int(day) <= 12 and int(day) != m
                ambiguous += amb

                def fmt(v: str, m=m) -> str:
                    dd, _, yy = v.split(" ")
                    return f"{m:02d}/{int(dd):02d}/{yy}"

                d.rows[i][ci] = fmt(d.rows[i][ci])
                up = self.hist.updates.get((name, i, col))
                if up is not None:
                    prev_d, prev_m, prev_y = up.previous.split(" ")
                    pm = MONTH_NUM[prev_m]
                    self.hist.updates[(name, i, col)] = dataclasses.replace(
                        up, previous=f"{pm:02d}/{int(prev_d):02d}/{prev_y}")
                cells.append(_cell(name, i, col, ambiguous=amb))
        self.add("NN-02", cells, site=site, format=SECOND_FORMAT, base_format="DD MON YYYY",
                 ambiguous_cells=ambiguous, unambiguous_cells=len(cells) - ambiguous)

    # NN-03 ------------------------------------------------------------------------------------
    def nn03_unit_drift(self, site: str) -> None:
        lb = self.pkg.datasets["LB"]
        cols = {c: lb.col(c) for c in ("SITEID", "LBTESTCD", "LBORRES", "LBORRESU")}
        cells, tests = [], {}
        for i, r in enumerate(lb.rows):
            if r[cols["SITEID"]] != site or r[cols["LBTESTCD"]] not in ("LBXHGB", "LBXMC"):
                continue
            if r[cols["LBORRESU"]] != "g/dL":
                raise RuntimeError(f"{r[cols['LBTESTCD']]} is not in g/dL in the source")
            self.take("LB", i)
            r[cols["LBORRES"]] = _times_ten(r[cols["LBORRES"]])
            r[cols["LBORRESU"]] = "g/L"
            tests[r[cols["LBTESTCD"]]] = tests.get(r[cols["LBTESTCD"]], 0) + 1
            cells += [_cell("LB", i, "LBORRES"), _cell("LB", i, "LBORRESU")]
        self.add("NN-03", cells, site=site, tests=tests, from_unit="g/dL", to_unit="g/L", factor="10",
                 conversion_back="exact (divide by 10)")

    # NN-04 ------------------------------------------------------------------------------------
    def nn04_orphans(self) -> None:
        d = self.pkg.datasets["CM"]
        ci = d.col("RXDDRUG")
        for i in self.pick("CM", 2, "NN-04", lambda i, r: bool(r[ci]) and d.info[i].form_seq == "1"):
            real = d.info[i].subject
            bad = _transposed(real, self.pkg.known_seqn)

            def mutate(row, info, bad=bad):
                row[2] = bad                                   # SUBJID
                info.subject = bad

            j = self._append_copy("CM", i, mutate)
            d.rows[j][9] = f"CM-{j + 1:06d}"                   # RECORDID: next number of the dataset
            d.info[j].record_id = d.rows[j][9]
            self.pkg.orphans.append((d.info[i].site, bad))
            self.add("NN-04", [_cell("CM", j, "SUBJID")], subject=bad, true_subject=real,
                     source_xpt_row=i + 1, expected_final="LOADED_CREATED")

    # NN-05 ------------------------------------------------------------------------------------
    def nn05_whitespace(self) -> None:
        d = self.pkg.datasets["CM"]
        drug, desc = d.col("RXDDRUG"), d.col("RXDRSD1")
        cells = []
        plan = (("trailing", drug, 4, "\t"), ("leading", drug, 2, None), ("trailing", desc, 2, "\t"))
        for kind, ci, k, suffix in plan:
            col = d.columns[ci].name
            for i in self.pick("CM", k, f"NN-05/{kind}/{col}", lambda i, r, ci=ci: bool(r[ci])):
                v = d.rows[i][ci]
                d.rows[i][ci] = v + suffix if kind == "trailing" else "  " + v
                cells.append(_cell("CM", i, col, kind=kind, whitespace="TAB" if kind == "trailing" else "2 SPACES"))
        self.add("NN-05", cells, trailing="a tab (XPT v5 cannot keep a trailing space)",
                 trailing_cells=sum(1 for c in cells if c["kind"] == "trailing"),
                 leading_cells=sum(1 for c in cells if c["kind"] == "leading"))

    # NN-06 ------------------------------------------------------------------------------------
    def nn06_key_conflict(self, drift_site: str) -> None:
        lb = self.pkg.datasets["LB"]
        c_site, c_res, c_test = lb.col("SITEID"), lb.col("LBORRES"), lb.col("LBTESTCD")
        pairs = self.pick("LB", 2, "NN-06", lambda i, r: r[c_site] != drift_site and _decimal(r[c_res]) is not None
                          and r[c_test] not in ("LBXHGB", "LBXMC"))
        for i in pairs:
            def mutate(row, info, i=i):
                row[c_res] = _nudge(lb.rows[i][c_res])

            j = self._append_copy("LB", i, mutate)
            r = lb.rows[i]
            self.add("NN-06", [_cell("LB", i, "LBORRES"), _cell("LB", j, "LBORRES")], subject=r[2], visit=r[3],
                     test=r[c_test], values=[r[c_res], lb.rows[j][c_res]])


def _decimal(text: str):
    try:
        return Decimal(text)
    except Exception:
        return None


def _times_ten(text: str) -> str:
    d = Decimal(text) * 10
    return format(d.normalize(), "f") if d == d.to_integral() else format(d, "f")


def _nudge(text: str) -> str:
    """The same number with its last decimal place raised by 2 (a value another sample could give)."""
    d = Decimal(text)
    step = Decimal(1).scaleb(d.as_tuple().exponent)
    return format(d + 2 * step, "f")


def _transposed(subject: str, known: set[str]) -> str:
    """The subject key with two adjacent digits swapped, the first swap that gives a key NHANES never issued."""
    for k in range(len(subject) - 1, 0, -1):
        if subject[k] != subject[k - 1]:
            cand = subject[:k - 1] + subject[k] + subject[k - 1] + subject[k + 1:]
            if cand not in known:
                return cand
    raise RuntimeError(f"no unknown key can be made from {subject}")


def inject(pkg, hist, seeds: Seeds) -> list[dict]:
    """Inject the catalogue into ``pkg`` and ``hist`` (both modified in place; pass deep copies)."""
    return _Injector(pkg, hist, seeds).run()
