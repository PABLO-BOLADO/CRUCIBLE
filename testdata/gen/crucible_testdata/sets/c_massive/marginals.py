"""C_massive generation model: ``marginals.json`` (docs/25 §5.2).

``marginals.json`` holds **aggregates only** (no row-level data). docs/25 says it is learned once from
A_control's input by ``learn_marginals`` and committed. A_control is built in parallel with C_massive,
so the committed file starts as a **hand-set** model (``DEFAULT_MARGINALS``, plausible values for an
adult phase III study, documented field by field in ``provenance``). ``learn_marginals()`` rebuilds it
from ``testdata/A_control/inspect.db`` when that file exists; every aggregate it cannot learn keeps its
hand-set value and stays marked ``hand-set``. Re-learning is a **reviewed change**: it changes every
C_massive output file (but none of the binding figures of docs/25 §5.1, which are constructed exactly).

No floats: proportions are integer weights, continuous parameters are decimal strings (determinism §7.3).
"""

from __future__ import annotations

import math
import sqlite3
from collections import Counter
from pathlib import Path

from ... import design as D
from ...determinism import json_text, write_text
from ...paths import TESTDATA_ROOT

FORMAT = "crucible-c-massive-marginals"
MARGINALS_PATH = TESTDATA_ROOT / "C_massive" / "marginals.json"
A_CONTROL_INSPECT = TESTDATA_ROOT / "A_control" / "inspect.db"

POST_BL = ["WK02", "WK04", "WK08", "WK12", "WK16", "WK20", "WK24", "EOT", "FU"]

# Local-lab tests (LBLOC): (code, LBCAT, unit code, low, high, mean, sd, decimals)
LOCAL_LAB_TESTS = [
    ("GLUC", "CHEM", "MG_DL", "70", "99", "98", "18", 0),
    ("HBA1C", "CHEM", "PCT", "4.0", "5.6", "5.6", "0.6", 1),
    ("CK", "CHEM", "U_L", "30", "200", "110", "45", 0),
    ("TSH", "CHEM", "UIU_ML", "0.40", "4.00", "1.90", "0.80", 2),
    ("VITB12", "CHEM", "PG_ML", "200", "900", "480", "150", 0),
    ("PHOS", "CHEM", "MG_DL", "2.5", "4.5", "3.5", "0.5", 1),
    ("MCV", "HEMA", "FL", "80", "100", "90", "5", 0),
    ("MCH", "HEMA", "PG", "27", "33", "30", "1.8", 1),
]


def _lognormal(mean: float, sd: float) -> tuple[str, str]:
    s2 = math.log(1.0 + (sd / mean) ** 2)
    return f"{math.log(mean) - s2 / 2:.5f}", f"{math.sqrt(s2):.5f}"


def _age_weights() -> dict:
    # (from, to, weight per year): adult phase III population, mode in the 50s-60s
    bins = [(18, 29, 2), (30, 39, 4), (40, 49, 7), (50, 59, 10), (60, 69, 9), (70, 79, 5), (80, 85, 1)]
    return {str(a): w for lo, hi, w in bins for a in range(lo, hi + 1)}


def _labs(tests) -> dict:
    out = {}
    for t in tests:
        if isinstance(t, D.LabTest):
            code, cat, unit, low, high, mean, sd, dec = (t.code, t.category, t.unit, t.low, t.high, t.mean, t.sd,
                                                         t.decimals)
        else:
            code, cat, unit, low, high, mean, sd, dec = t
            mean, sd = float(mean), float(sd)
        mu, sigma = _lognormal(float(mean), float(sd))
        out[code] = {"category": cat, "unit": unit, "normal_low": low, "normal_high": high,
                     "log_mu": mu, "log_sigma": sigma, "decimals": dec}
    return out


def default_marginals() -> dict:
    return {
        "format": FORMAT,
        "format_version": 1,
        "source": "hand-set",
        "note": ("Aggregates only, no row-level data. Hand-set plausible values for an adult phase III study "
                 "until learn-marginals is run on A_control (docs/25 §5.2). Weights are integers, parameters "
                 "decimal strings."),
        "provenance": {
            "dm": "hand-set", "attendance": "hand-set", "vitals": "hand-set", "labs_central": "hand-set",
            "labs_local": "hand-set", "ae": "hand-set", "cm": "hand-set", "partial_dates": "hand-set",
        },
        "dm": {
            "age_years": _age_weights(),
            "sex": {"M": 48, "F": 52},
            "race": {"WHITE": 780, "BLACK": 90, "ASIAN": 70, "AIAN": 20, "NHPI": 10, "NOTREP": 20, "UNK": 10},
            "ethnic": {"NOTHISP": 860, "HISP": 110, "NOTREP": 20, "UNK": 10},
            "arm": {"PBO": 1, "XANL": 1, "XANH": 1},
        },
        "attendance": {
            "note": "per-mille of subjects still attending each post-Baseline visit (survival), and the "
                    "per-mille rate of sporadic missed visits among attenders; SCR and BL always occur",
            "survival_per_mille": {"WK02": 980, "WK04": 968, "WK08": 952, "WK12": 938, "WK16": 925, "WK20": 912,
                                   "WK24": 900, "EOT": 890, "FU": 865},
            "missed_per_mille": 15,
        },
        "vitals": {
            "note": "mean and sd per sex, in the design units (mmHg, beats/min, C, kg, cm)",
            "M": {"SYSBP": ["128", "13"], "DIABP": ["79", "8"], "PULSE": ["71", "9"], "TEMP": ["36.7", "0.25"],
                  "WEIGHT": ["84", "12"], "HEIGHT": ["176", "7"]},
            "F": {"SYSBP": ["124", "14"], "DIABP": ["77", "8"], "PULSE": ["74", "9"], "TEMP": ["36.8", "0.25"],
                  "WEIGHT": ["70", "12"], "HEIGHT": ["163", "6.5"]},
        },
        "labs_central": _labs(D.CENTRAL_LAB_TESTS),
        "labs_local": _labs(LOCAL_LAB_TESTS),
        "ae": {
            "per_subject": {"0": 220, "1": 210, "2": 170, "3": 130, "4": 90, "5": 65, "6": 45, "7": 30, "8": 20,
                            "9": 12, "10": 8},
            "severity": {"MILD": 60, "MOD": 32, "SEV": 8},
            "serious": {"N": 95, "Y": 5},
            "relatedness": {"NONE": 40, "REM": 15, "POSS": 25, "PROB": 15, "DEF": 5},
            "action": {"DNC": 80, "RED": 5, "INT": 7, "WD": 4, "NA": 3, "UNK": 1},
            "outcome": {"REC": 72, "RECG": 12, "RECSEQ": 2, "UNK": 1},
            "ongoing_per_mille": 140,
        },
        "cm": {
            "per_subject": {"0": 140, "1": 160, "2": 150, "3": 140, "4": 115, "5": 90, "6": 70, "7": 50, "8": 35,
                            "9": 25, "10": 15, "11": 10},
            "route": {"ORAL": 75, "TOPICAL": 8, "INHAL": 5, "SC": 3, "OPHTHALMIC": 3, "NASAL": 3, "TD": 2, "IM": 1},
            "frequency": {"QD": 45, "BID": 20, "PRN": 15, "TID": 5, "EVERY MORNING": 5, "EVERY NIGHT": 5,
                          "QID": 2, "ONCE": 3},
            "ongoing_per_mille": 450,
            "prior_per_mille": 300,
        },
        "partial_dates": {
            "note": "which date item carries the unknown part (weights); the rate itself is docs/25 §5.3 (3 %)",
            "AE": {"AESTDAT": 60, "AEENDAT": 40},
            "CM": {"CMSTDAT": 80, "CMENDAT": 20},
            "unknown_parts": {"day": 85, "day_month": 15},
        },
    }


def load_marginals(path: Path | None = None) -> tuple[dict, bytes]:
    """(marginals, exact file bytes). Falls back to the hand-set defaults when the file is absent."""
    import json

    path = path or MARGINALS_PATH
    if path.exists():
        raw = path.read_bytes()
        m = json.loads(raw.decode("utf-8"))
        if m.get("format") != FORMAT:
            raise ValueError(f"{path}: not a {FORMAT} file")
        return m, raw
    m = default_marginals()
    return m, json_text(m).encode("utf-8")


# --------------------------------------------------------------------------------------------
# learn-marginals (docs/25 §7.4): aggregates from A_control's inspect.db
# --------------------------------------------------------------------------------------------
_PILOT_ARM = {"PBO": "PBO", "XAN_LO": "XANL", "XAN_HI": "XANH", "XANL": "XANL", "XANH": "XANH"}
_PILOT_REL = {"NONE": "NONE", "REMOTE": "REM", "POSSIBLE": "POSS", "PROBABLE": "PROB", "DEFINITE": "DEF"}
_VISIT_EVENT = {"SCREENING 1": "SCR", "BASELINE": "BL", "WEEK 2": "WK02", "WEEK 4": "WK04", "WEEK 8": "WK08",
                "WEEK 12": "WK12", "WEEK 16": "WK16", "WEEK 20": "WK20", "WEEK 24": "WK24", "WEEK 26": "EOT",
                "AE FOLLOW-UP": "FU"}


def _ct_to_code(codelist: str) -> dict:
    out = {}
    for name, _, _, entries in D.CODELISTS:
        if name == codelist:
            for code, label, sv in entries:
                out[code.upper()] = code
                out[label.upper()] = code
                if sv:
                    out[sv.upper()] = code
    return out


def _table_cols(con, table: str) -> list[str]:
    try:
        return [r[1] for r in con.execute(f'PRAGMA table_info("{table}")')]
    except sqlite3.Error:
        return []


def _column(con, table: str, *cols: str) -> list[tuple] | None:
    have = _table_cols(con, table)
    if not have or any(c not in have for c in cols):
        return None
    q = "SELECT " + ", ".join(f'"{c}"' for c in cols) + f' FROM "{table}"'
    return con.execute(q).fetchall()


def _weights(values, mapping: dict | None = None, keep: list | None = None) -> dict | None:
    c = Counter()
    for v in values:
        if v is None or str(v).strip() == "":
            continue
        k = str(v).strip().upper()
        if mapping is not None:
            k = mapping.get(k)
            if k is None:
                continue
        c[k] += 1
    if keep is not None:
        c = Counter({k: c[k] for k in keep if c[k] > 0})
    return dict(sorted(c.items())) if c else None


def _num(v):
    try:
        x = float(str(v).strip())
    except (TypeError, ValueError):
        return None
    return x if math.isfinite(x) else None


def _mean_sd(xs: list[float]) -> tuple[float, float] | None:
    if len(xs) < 10:
        return None
    m = sum(xs) / len(xs)
    sd = math.sqrt(sum((x - m) ** 2 for x in xs) / (len(xs) - 1))
    return m, sd


def learn(inspect_db: Path) -> dict:
    """Learn the aggregates from A_control's ``inspect.db`` (tables named after the export datasets,
    columns as in docs/25 §3.2). Anything missing keeps the hand-set value."""
    m = default_marginals()
    prov = m["provenance"]
    con = sqlite3.connect(f"file:{Path(inspect_db).as_posix()}?mode=ro", uri=True)
    try:
        # --- DM
        dm = _column(con, "DM", "SUBJID", "AGE", "SEX", "RACE", "ETHNIC", "ARMCD")
        sex_of = {}
        if dm:
            ages = Counter()
            for _, age, *_ in dm:
                a = _num(age)
                if a is not None and 18 <= a <= 99:
                    ages[str(int(a))] += 1
            sex = _weights((r[2] for r in dm), _ct_to_code("SEX"), ["M", "F"])
            race = _weights((r[3] for r in dm), _ct_to_code("RACE"))
            eth = _weights((r[4] for r in dm), _ct_to_code("ETHNIC"))
            arm = _weights((r[5] for r in dm), _PILOT_ARM, ["PBO", "XANL", "XANH"])
            if ages and sex and race and eth and arm:
                m["dm"] = {"age_years": dict(sorted(ages.items(), key=lambda kv: int(kv[0]))), "sex": sex,
                           "race": race, "ethnic": eth, "arm": arm}
                prov["dm"] = "learned:A_control"
            sex_of = {r[0]: (str(r[2]).strip().upper() if r[2] else None) for r in dm}
        # --- attendance (SV)
        sv = _column(con, "SV", "SUBJID", "VISIT")
        if sv and dm:
            attended = {}
            for subj, visit in sv:
                ev = _VISIT_EVENT.get(str(visit).strip().upper())
                if ev:
                    attended.setdefault(subj, set()).add(ev)
            randomised = [s for s, evs in attended.items() if "BL" in evs]
            if len(randomised) >= 20:
                surv = {}
                for i, ev in enumerate(POST_BL):
                    later = set(POST_BL[i:])
                    surv[ev] = round(1000 * sum(1 for s in randomised if attended[s] & later) / len(randomised))
                hits = sum(1 for s in randomised for ev in POST_BL if ev in attended[s])
                expected = sum(1 for s in randomised for i, ev in enumerate(POST_BL)
                               if attended[s] & set(POST_BL[i:]))
                missed = round(1000 * (1 - hits / expected)) if expected else 15
                m["attendance"]["survival_per_mille"] = surv
                m["attendance"]["missed_per_mille"] = missed
                prov["attendance"] = "learned:A_control"
        # --- vitals (VS pivoted export: value + unit columns)
        cols = _table_cols(con, "VS")
        if sex_of and {"SUBJID"} <= set(cols):
            got = {"M": {}, "F": {}}
            conv = {("WEIGHT", "LB"): 0.45359237, ("HEIGHT", "IN"): 2.54}
            for test in ("SYSBP", "DIABP", "PULSE", "TEMP", "WEIGHT", "HEIGHT"):
                if test not in cols:
                    continue
                ucol = test + "U" if test + "U" in cols else None
                rows = _column(con, "VS", "SUBJID", test, *( [ucol] if ucol else [] ))
                by_sex = {"M": [], "F": []}
                for r in rows or []:
                    x = _num(r[1])
                    s = sex_of.get(r[0])
                    if x is None or s not in by_sex:
                        continue
                    unit = str(r[2]).strip().upper() if ucol and r[2] else ""
                    if (test, unit) in conv:
                        x *= conv[(test, unit)]
                    if test == "TEMP" and unit in ("F", "°F"):
                        x = (x - 32) * 5 / 9
                    by_sex[s].append(x)
                for s in ("M", "F"):
                    ms = _mean_sd(by_sex[s])
                    if ms:
                        got[s][test] = [f"{ms[0]:.2f}", f"{ms[1]:.2f}"]
            if all(len(got[s]) == 6 for s in ("M", "F")):
                m["vitals"] = {"note": m["vitals"]["note"], "M": got["M"], "F": got["F"]}
                prov["vitals"] = "learned:A_control"
        # --- labs: the pilot reports SI units for several tests; only the spread (log sigma) is learned,
        #     the location stays in the design's units (hand-set reference means)
        lb = _column(con, "LB", "LBTESTCD", "LBORRES")
        if lb:
            vals: dict[str, list[float]] = {}
            for code, res in lb:
                x = _num(res)
                if x is not None and x > 0:
                    vals.setdefault(str(code).strip().upper(), []).append(math.log(x))
            learned = 0
            for key in ("labs_central", "labs_local"):
                for code, p in m[key].items():
                    xs = vals.get(code)
                    ms = _mean_sd(xs) if xs else None
                    if ms and ms[1] > 0:
                        sigma = ms[1]
                        mean = math.exp(float(p["log_mu"]) + float(p["log_sigma"]) ** 2 / 2)
                        p["log_sigma"] = f"{sigma:.5f}"
                        p["log_mu"] = f"{math.log(mean) - sigma ** 2 / 2:.5f}"
                        learned += 1
            if learned:
                prov["labs_central"] = prov["labs_local"] = "learned:A_control (log sigma only)"
        # --- AE
        ae = _column(con, "AE", "SUBJID", "AESEV", "AESER", "AEREL", "AEOUT")
        if ae and dm:
            per = Counter(r[0] for r in ae)
            hist = Counter(per.get(r[0], 0) for r in dm)
            sev = _weights((r[1] for r in ae), _ct_to_code("AESEV"))
            ser = _weights((r[2] for r in ae), _ct_to_code("NY"))
            rel = _weights((r[3] for r in ae), _PILOT_REL)
            out = _weights((r[4] for r in ae), _ct_to_code("OUT"))
            if sev and ser and rel and out:
                out.pop("FATAL", None)  # C_massive has no deaths (no DS data)
                m["ae"].update(per_subject={str(k): v for k, v in sorted(hist.items())}, severity=sev, serious=ser,
                               relatedness=rel, outcome=out)
                prov["ae"] = "learned:A_control"
        # --- CM
        cm = _column(con, "CM", "SUBJID", "CMROUTE", "CMDOSFRQ")
        if cm and dm:
            per = Counter(r[0] for r in cm)
            hist = Counter(per.get(r[0], 0) for r in dm)
            route = _weights((r[1] for r in cm), _ct_to_code("ROUTE"))
            freq_map = {e[0].upper(): e[0] for e in D.FREQ_PILOT_VALUES}
            freq = _weights((r[2] for r in cm), freq_map)
            if route and freq:
                freq = {freq_map[k]: v for k, v in freq.items()}
                m["cm"].update(per_subject={str(k): v for k, v in sorted(hist.items())}, route=route,
                               frequency=freq)
                prov["cm"] = "learned:A_control"
        # --- partial-date item weights
        pd_ = {}
        for table, items in (("AE", ("AESTDAT", "AEENDAT")), ("CM", ("CMSTDAT", "CMENDAT"))):
            w = {}
            for it in items:
                rows = _column(con, table, it)
                if rows:
                    w[it] = sum(1 for (v,) in rows if v and str(v).upper().startswith("UN"))
            if w and sum(w.values()) > 0:
                pd_[table] = w
        if len(pd_) == 2:
            m["partial_dates"]["AE"], m["partial_dates"]["CM"] = pd_["AE"], pd_["CM"]
            prov["partial_dates"] = "learned:A_control"
    finally:
        con.close()
    if any(v.startswith("learned") for v in prov.values()):
        m["source"] = "learned:A_control inspect.db (aggregates only)"
    return m


def learn_marginals(inspect_db: Path | None = None, out_path: Path | None = None) -> int:
    """CLI entry point (``python -m crucible_testdata learn-marginals``). Exit code 0 when written."""
    src = Path(inspect_db or A_CONTROL_INSPECT)
    out = Path(out_path or MARGINALS_PATH)
    if not src.exists():
        print(f"[learn-marginals] {src} not found: build A_control first. "
              f"{out} keeps its current (hand-set) content.")
        return 1
    m = learn(src)
    write_text(out, json_text(m))
    learned = sorted(k for k, v in m["provenance"].items() if v.startswith("learned"))
    print(f"[learn-marginals] wrote {out}; learned: {', '.join(learned) or 'nothing'} "
          f"(a reviewed change: regenerate C_massive and update its MANIFEST.json)")
    return 0
