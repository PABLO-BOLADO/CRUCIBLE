"""C_massive phase A: the study model (docs/25 §5).

``build_plan()`` constructs, deterministically from the seed and ``marginals.json``, every CRF row of the
source package (``DM``, ``SV``, ``VS``, ``LBLOC``, ``AE``, ``CM``: about 177,000 rows, held in memory),
the occurred/did-not-occur status of the 66,000 scheduled events, the selections of every injected
pattern, the queries, the attributes and the signed casebooks. The 1,101,816 central-lab rows (``LB``)
are **not** held: :func:`lb_pair_rows` generates the 18 rows of one occurred event on demand from its own
stream, so the writer streams them and a test can regenerate any subject's rows.

Every binding figure of docs/25 §5.1 is **constructed exactly** (the seed chooses *which* rows carry a
property, never *how many*) and asserted by :func:`check_plan`.
"""

from __future__ import annotations

import datetime as dt
import math
from dataclasses import dataclass, field
from pathlib import Path

from ... import design as D
from ...paths import TESTDATA_ROOT
from ...seeds import Seeds
from ...structkey import composite_key
from .marginals import POST_BL

SET_NAME = "C_massive"
STUDYID = D.STUDY

# --- binding figures (docs/25 §5.1) -----------------------------------------------------------
N_SITES = 48
N_SUBJECTS = 6000
MIN_PER_SITE = 40
N_SCHEDULED = 11
N_OCCURRED = 61_212
N_DNO = 4_788
ROWS = {"DM": 6000, "SV": 61_212, "VS": 61_212, "LB": 1_101_816, "LBLOC": 12_480, "AE": 14_950, "CM": 21_330}
TOTAL_ROWS = 1_279_000
N_ORPHANS = 37
ORPHANS_NOT_IN_SCHEDULE, ORPHANS_DNO_EVENT, ORPHANS_UNS = 22, 11, 4
ORPHAN_UNS, ORPHAN_CORRECT = 35, 2   # H-250: 35 assign_unscheduled (P-026) + 2 CORRECT; no SKIP
ORPHAN_SKIP = 0
UNS_EVENT = "UNS"                    # the design's repeating unscheduled event group (docs/25 §2.2)
ASSIGN_UNS = "ASSIGN_UNSCHEDULED"
P017_CELLS = 4_104
P024_SITES = 3
P025_CELLS = 9
QUERY_THREADS = 9_870
QUERY_FORM_LEVEL = 312
AUDIT_RECORDS = 2_904_118
REJECTED_POST_BL = (5, 4, 4, 4, 3, 3)  # post-Baseline occurred events of the 6 rejected subjects
HELD = 23
DEFECT_BAND = (0.01, 0.03)

# --- reference-case choices (docs/10 §0.3; not binding in docs/25, constructed exactly here) ---------
QUERY_ITEM_LEVEL, QUERY_EVENT_LEVEL = 9_301, 257
CARRIED_FINAL_STATUS = {"OPEN": 412, "ANSWERED": 236, "CLOSED": 8_910}
SIGNED_CASEBOOKS = 5_940
ETHOTH_VALUES = 214
AGE_DIFFER = 12        # legacy AGE (at Screening) != R01 AGE (at informed consent)
R03_ROWS, R05_ROWS = 9, 3

# --- background defects (docs/25 §5.3): rate -> exact count --------------------------------------
RATE_LB_UNIT_SYNONYM = 0.010
RATE_SENTINEL = 0.002
RATE_DM_LABEL_TARGET = 0.02
RATE_AESEV_LABEL = 0.02
RATE_PARTIAL_DATE = 0.03
RATE_UNICODE_HYPHEN = 0.005

# --- timeline (§5.2) -------------------------------------------------------------------------------
FIRST_SUBJECT_IN = dt.date(2024, 3, 1)
ENROLMENT_DAYS = 365
SOURCE_FREEZE = dt.date(2025, 11, 15)
AUDIT_END = dt.datetime(2025, 11, 7, 18, 0)

SCHEDULED = D.SCHEDULED_EVENTS
EVENT_LABEL = {s[0]: s[1] for s in D.SCHEDULE}
WINDOWS = {s[0]: s[4] for s in D.SCHEDULE}
LEGACY_CODES = {"W06": 43, "W10": 71, "W14": 99, "W18": 127, "W22": 155}  # not in the schedule (day)
EVENT_RANK = {ev: 10 * (i + 1) for i, ev in enumerate(SCHEDULED)}
EVENT_RANK.update({"W06": 45, "W10": 55, "W14": 65, "W18": 75, "W22": 85, "UNS": 130})
VISIT_TEXT = {"SCR": "SCREENING", "BL": "BASELINE", "WK02": "WEEK 2", "WK04": "WEEK 4", "WK08": "WEEK 8",
              "WK12": "WEEK 12", "WK16": "WEEK 16", "WK20": "WEEK 20", "WK24": "WEEK 24",
              "EOT": "END OF TREATMENT", "FU": "FOLLOW-UP"}
MON = ["", "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"]
UNICODE_HYPHENS = ["‐", "‑", "–", "−"]
SENTINELS = ["ND", "-99"]
ETHOTH_TEXTS = ["Mixed heritage", "Roma", "Middle Eastern", "North African", "Caribbean", "Kurdish",
                "Pacific Islander descent", "Sami", "Berber", "Prefers to self-describe", "Creole",
                "Central Asian"]

# legacy column layouts (docs/25 §6.2). (XPT name, label, type); items after the structural columns
STRUCT = [("STUDYID", "Study identifier", "char"), ("SITEID", "Site identifier", "char"),
          ("SUBJID", "Subject identifier", "char"), ("EVENTOID", "Legacy event OID", "char"),
          ("EVENTSEQ", "Legacy event repeat key", "num"), ("FORMOID", "Legacy form OID", "char"),
          ("FORMSEQ", "Legacy form repeat key", "num"), ("IGOID", "Legacy item group OID", "char"),
          ("IGSEQ", "Legacy item group repeat key", "num"), ("RECORDID", "Legacy record identifier", "char")]
ITEMS = {
    "DM": [("RFICDAT", "Informed consent date"), ("BRTHDAT", "Birth date"), ("AGE", "Age"),
           ("AGEU", "Age unit"), ("SEX", "Sex"), ("RACE", "Race"), ("ETHNIC", "Ethnicity"),
           ("ETHOTH", "ETHNIC_OTHER_TEXT"), ("COUNTRY", "Country"), ("ARMCD", "Planned arm code")],
    "SV": [("SVSTDAT", "Visit date")],
    "VS": [("VSPERF", "Vital signs performed"), ("SYSBP", "Systolic blood pressure"), ("SYSBPU", "Systolic BP unit"),
           ("DIABP", "Diastolic blood pressure"), ("DIABPU", "Diastolic BP unit"), ("PULSE", "Pulse rate"),
           ("PULSEU", "Pulse rate unit"), ("TEMP", "Temperature"), ("TEMPU", "Temperature unit"),
           ("WEIGHT", "Weight"), ("WEIGHTU", "Weight unit"), ("HEIGHT", "Height"), ("HEIGHTU", "Height unit")],
    "LBLOC": [("LBDAT", "Collection date"), ("LBTESTCD", "Test code"), ("LBORRES", "Result"),
              ("LBORRESU", "Unit"), ("LBORNRLO", "Normal range lower limit"),
              ("LBORNRHI", "Normal range upper limit"), ("LBNRIND", "Reference range indicator")],
    "AE": [("AESPID", "AE number"), ("AETERM", "Adverse event term"), ("AESTDAT", "Start date"),
           ("AEENDAT", "End date"), ("AEONGO", "Ongoing"), ("AESEV", "Severity"), ("AESER", "Serious"),
           ("AEREL", "Relationship to study treatment"), ("AEACN", "Action taken"), ("AEOUT", "Outcome")],
    "CM": [("CMTRT", "Medication name"), ("CMINDC", "Indication"), ("CMDOSE", "Dose"), ("CMDOSU", "Dose unit"),
           ("CMDOSFRQ", "Frequency"), ("CMROUTE", "Route"), ("CMSTDAT", "Start date"), ("CMENDAT", "End date"),
           ("CMONGO", "Ongoing")],
}
CRF_DATASETS = ["DM", "SV", "VS", "LBLOC", "AE", "CM"]
UNIT_COLUMNS = {"SYSBPU", "DIABPU", "PULSEU", "TEMPU", "WEIGHTU", "HEIGHTU", "LBORRESU"}
ODM_ITEM_OID = {"ETHOTH": "ETHNIC_OTHER_TEXT"}  # XPT short name -> legacy ItemOID (others: same)
LB_COLUMNS = [("STUDYID", "Study identifier", "char"), ("SITEID", "Site identifier", "char"),
              ("SUBJID", "Subject identifier", "char"), ("VISIT", "Visit name", "char"),
              ("LBDTM", "Collection date-time (SAS)", "num"), ("LBTESTCD", "Test code", "char"),
              ("LBORRES", "Result", "char"), ("LBORRESU", "Unit", "char"),
              ("LBORNRLO", "Normal range lower limit", "char"), ("LBORNRHI", "Normal range upper limit", "char"),
              ("LBNRIND", "Reference range indicator", "char"), ("ACCSNUM", "Accession number", "char")]
LB_UNIT_LABEL = {e[0]: e[1] for e in D.LBUNIT_ENTRIES}
LB_UNIT_SYNONYM = {"G_DL": "g/dl", "U_L": "IU/L", "MG_DL": "mg/dl", "MEQ_L": "meq/L", "E3_UL": "THOU/uL",
                   "E6_UL": "MILL/uL", "PG_ML": "pg/ml", "UIU_ML": "uIU/ml", "FL": "fl"}
VS_UNIT_AS_ENTERED = {"SYSBP": "mmHg", "DIABP": "mmHg", "PULSE": "beats/min", "HEIGHT": "cm"}
SAS_EPOCH = dt.datetime(1960, 1, 1)


# ------------------------------------------------------------------------------------------------
# small helpers
# ------------------------------------------------------------------------------------------------
def crf_date(d: dt.date) -> str:
    return f"{d.day:02d} {MON[d.month]} {d.year}"


def crf_partial(d: dt.date, day_month: bool) -> str:
    return f"UN UNK {d.year}" if day_month else f"UN {MON[d.month]} {d.year}"


def dmy(d: dt.date) -> str:
    return f"{d.day:02d}/{d.month:02d}/{d.year}"


def age_years(birth: dt.date, ref: dt.date) -> int:
    return ref.year - birth.year - ((ref.month, ref.day) < (birth.month, birth.day))


def fmt_dec(x: float, decimals: int) -> str:
    s = f"{x:.{decimals}f}"
    return "0" if s in ("-0", "-0.0") else s


def ambiguous_dmy(d: dt.date) -> bool:
    """dd/mm vs mm/dd ambiguous *with effect*: both parts <= 12 and day != month (P-017)."""
    return d.day <= 12 and d.day != d.month


def largest_remainder(total: int, weights: list[float]) -> list[int]:
    s = sum(weights)
    raw = [total * w / s for w in weights]
    out = [int(math.floor(x)) for x in raw]
    rest = total - sum(out)
    order = sorted(range(len(weights)), key=lambda i: (-(raw[i] - out[i]), i))
    for i in order[:rest]:
        out[i] += 1
    return out


def wchoice(st, weights: dict):
    keys = list(weights)
    return st.weighted_choice(keys, [weights[k] for k in keys])


def exact(rate: float, n: int) -> int:
    return int(math.floor(rate * n + 0.5))


# ------------------------------------------------------------------------------------------------
# data classes
# ------------------------------------------------------------------------------------------------
@dataclass
class Subject:
    idx: int
    site: str
    sid: str
    country: str
    tz: str
    sex: str = ""
    race: str = ""
    ethnic: str = ""
    arm: str = ""
    ethoth: str | None = None
    birth: dt.date | None = None
    rfic: dt.date | None = None
    age_legacy: int = 0
    age_r01: int = 0
    height: float = 0.0
    weight0: float = 0.0
    planned: dict = field(default_factory=dict)      # every scheduled event -> planned date
    occurred: dict = field(default_factory=dict)     # occurred scheduled event -> date
    dropout_from: int = 99                           # index in POST_BL of the first event after dropout
    rejected_k: int | None = None
    signed: bool = True
    rows: dict = field(default_factory=dict)         # dataset -> [row dict] (canonical order)

    @property
    def events_in_order(self):
        return [e for e in SCHEDULED if e in self.occurred]

    def last_date(self) -> dt.date:
        return max(self.occurred.values())


@dataclass
class Plan:
    marginals: dict
    sites: list              # [{site, country, tz, name, n}]
    subjects: list           # [Subject] in canonical order
    roles: dict              # site roles
    rows: dict               # dataset -> [row dict] canonical order (CRF datasets only)
    pairs: list              # occurred (subject idx, event, date) in canonical order (= LB row order / 18)
    lb_synonym: set          # LB row indices (0-based) with a unit synonym
    lb_sentinel: dict        # LB row index -> sentinel value
    orphans: list            # LBLOC row dicts of the 37 orphans
    rejected: list           # [(Subject, form key)] the 6 rejected VS forms
    held: list               # [(Subject, event, pair index, LB row index)] the 23 held item groups
    queries: list            # [thread dict]
    attributes: list         # [LegacyAttribute args dict]
    injections: list         # [(kind, dataset, xpt_row, column, detail)]
    stats: dict              # counters for EXPECTED.json


# ------------------------------------------------------------------------------------------------
# sites and subjects
# ------------------------------------------------------------------------------------------------
def _site_names() -> dict:
    p = TESTDATA_ROOT / "V_vault" / "sites.csv"
    out = {}
    if p.exists():
        import csv

        with open(p, encoding="utf-8", newline="") as fh:
            for r in csv.DictReader(fh):
                out[r["site"]] = r["name"]
    return out


def plan_sites(seeds: Seeds) -> list[dict]:
    st = seeds.stream("sites/sizes")
    plan = D.site_plan()
    weights = [0.25 + 1.75 * st.random() ** 1.5 for _ in plan]
    extra = largest_remainder(N_SUBJECTS - MIN_PER_SITE * N_SITES, weights)
    names = _site_names()
    return [{"site": s, "country": c, "tz": tz, "name": names.get(s, f"Site {s}"), "n": MIN_PER_SITE + e}
            for (s, c, tz), e in zip(plan, extra)]


def plan_roles(seeds: Seeds, sites: list[dict]) -> dict:
    st = seeds.stream("sites/roles")
    by = {s["site"]: s for s in sites}
    european = [s["site"] for s in sites if s["country"] in ("GBR", "DEU", "ESP", "POL")]
    order = list(european)
    st.shuffle(order)
    lbloc, n = [], 0
    for s in order:  # local-lab sites: European (dd/mm/yyyy writers) until ~1,450 subjects
        if n >= 1450:
            break
        lbloc.append(s)
        n += by[s]["n"]
    lbloc.sort()
    iso_site = st.choice(lbloc)
    rest = [s["site"] for s in sites if s["site"] not in lbloc]
    p024 = sorted(st.sample(rest, P024_SITES))
    rest = [s for s in rest if s not in p024]
    # labels instead of codes (SEX, RACE): the two sites whose subjects total closest to 2 % of DM
    target = exact(RATE_DM_LABEL_TARGET, N_SUBJECTS)
    best = None
    for i, a in enumerate(rest):
        for b in rest[i + 1:]:
            d = abs(by[a]["n"] + by[b]["n"] - target)
            if best is None or d < best[0]:
                best = (d, a, b)
    label_sites = sorted(best[1:])
    rest = [s for s in rest if s not in label_sites]
    return {"lbloc": lbloc, "iso": iso_site, "p024": p024, "labels": label_sites, "plain": rest}


def _birth_for(st, rfic: dt.date, age: int) -> dt.date:
    while True:
        b = dt.date(rfic.year - age - 1, 1, 1) + dt.timedelta(days=st.randint(0, 364))
        if b.month == 2 and b.day == 29:
            continue
        if age_years(b, rfic) == age:
            return b
        b2 = dt.date(b.year + 1, b.month, b.day)
        if age_years(b2, rfic) == age:
            return b2


def plan_subjects(seeds: Seeds, m: dict, sites: list[dict]) -> list[Subject]:
    subjects: list[Subject] = []
    dmm, vit = m["dm"], m["vitals"]
    ages = {int(k): v for k, v in dmm["age_years"].items()}
    for s in sites:
        for num in range(1, s["n"] + 1):
            sid = f"XP301-{s['site']}-{num:04d}"
            subj = Subject(len(subjects), s["site"], sid, s["country"], s["tz"])
            st = seeds.stream(f"subject/{sid}")
            subj.sex = wchoice(st, dmm["sex"])
            subj.race = wchoice(st, dmm["race"])
            subj.ethnic = wchoice(st, dmm["ethnic"])
            subj.arm = wchoice(st, dmm["arm"])
            scr = FIRST_SUBJECT_IN + dt.timedelta(days=st.randint(0, ENROLMENT_DAYS - 1))
            subj.rfic = scr - dt.timedelta(days=st.randint(0, 10))
            age = wchoice(st, {k: v for k, v in sorted(ages.items())})
            subj.birth = _birth_for(st, subj.rfic, int(age))
            v = vit[subj.sex]
            subj.height = min(200.0, max(145.0, st.gauss(float(v["HEIGHT"][0]), float(v["HEIGHT"][1]))))
            subj.weight0 = min(170.0, max(42.0, st.gauss(float(v["WEIGHT"][0]), float(v["WEIGHT"][1]))))
            # planned dates of the 11 scheduled events (windows of design §2.2)
            bl = scr + dt.timedelta(days=st.randint(3, 27))
            planned = {"SCR": scr, "BL": bl}
            for ev in POST_BL:
                anchor, target, minus, plus = WINDOWS[ev]
                if ev == "EOT":
                    planned[ev] = bl + dt.timedelta(days=182 - st.randint(0, 5))
                elif ev == "FU":
                    planned[ev] = planned["EOT"] + dt.timedelta(days=28 + st.randint(-minus, plus))
                else:
                    planned[ev] = bl + dt.timedelta(days=target - 1 + st.randint(-minus, plus))
            subj.planned = planned
            # attendance: survival curve (dropout) + sporadic missed visits
            surv = m["attendance"]["survival_per_mille"]
            u = st.random() * 1000
            drop = 99
            for i, ev in enumerate(POST_BL):
                if u >= surv[ev]:
                    drop = i
                    break
            subj.dropout_from = drop
            occ = {"SCR": scr, "BL": bl}
            missed = m["attendance"]["missed_per_mille"]
            for i, ev in enumerate(POST_BL):
                if i < drop and st.random() * 1000 >= missed:
                    occ[ev] = planned[ev]
            subj.occurred = occ
            subjects.append(subj)
    return subjects


def adjust_events(seeds: Seeds, subjects: list[Subject], roles: dict) -> list[Subject]:
    """Choose the 6 rejected subjects, force their attendance, then adjust the others so that exactly
    61,212 scheduled events occur (docs/25 §5.2: the curve is rescaled to the exact total)."""
    st = seeds.stream("events/rejected")
    plain = set(roles["plain"])
    pool = [s for s in subjects if s.site in plain]
    chosen = st.sample(pool, len(REJECTED_POST_BL))
    chosen.sort(key=lambda s: s.idx)
    for s, k in zip(chosen, REJECTED_POST_BL):
        s.rejected_k = k
        s.dropout_from = k
        s.occurred = {"SCR": s.planned["SCR"], "BL": s.planned["BL"]}
        for ev in POST_BL[:k]:
            s.occurred[ev] = s.planned[ev]
    total = sum(len(s.occurred) for s in subjects)
    st = seeds.stream("events/adjust")
    free = [s for s in subjects if s.rejected_k is None]
    if total > N_OCCURRED:
        cand = [(s.idx, ev) for s in free for ev in POST_BL if ev in s.occurred]
        for i, ev in st.sample(cand, total - N_OCCURRED):
            del subjects[i].occurred[ev]
    elif total < N_OCCURRED:
        cand = [(s.idx, ev) for s in free for ev in POST_BL if ev not in s.occurred]
        for i, ev in st.sample(cand, N_OCCURRED - total):
            subjects[i].occurred[ev] = subjects[i].planned[ev]
    for s in subjects:
        s.occurred = {ev: s.occurred[ev] for ev in SCHEDULED if ev in s.occurred}
    return chosen


def plan_ages(seeds: Seeds, subjects: list[Subject], rejected: list[Subject]) -> list[Subject]:
    """Legacy AGE is the age at the Screening visit; R01 computes it at informed consent. Exactly
    AGE_DIFFER subjects differ (birthday between consent and Screening); every other one agrees."""
    st = seeds.stream("dm/age_differ")
    rej = {s.idx for s in rejected}
    pool = [s for s in subjects if s.idx not in rej and (s.occurred["SCR"] - s.rfic).days >= 2]
    differ = {s.idx for s in st.sample(pool, AGE_DIFFER)}
    for s in subjects:
        scr = s.occurred["SCR"]
        if s.idx in differ:
            # birthday strictly after consent and on or before Screening
            day = s.rfic + dt.timedelta(days=1 + st.below((scr - s.rfic).days))
            if day.month == 2 and day.day == 29:
                day = day + dt.timedelta(days=1)
            age = age_years(s.birth, s.rfic)
            s.birth = dt.date(day.year - age - 1, day.month, day.day)
        else:
            while age_years(s.birth, s.rfic) != age_years(s.birth, scr):
                s.birth = s.birth - dt.timedelta(days=(scr - s.rfic).days + 1)
        s.age_r01 = age_years(s.birth, s.rfic)
        s.age_legacy = age_years(s.birth, scr)
    assert sum(1 for s in subjects if s.age_r01 != s.age_legacy) == AGE_DIFFER
    return [s for s in subjects if s.idx in differ]


# ------------------------------------------------------------------------------------------------
# rows
# ------------------------------------------------------------------------------------------------
def _row(ds: str, s: Subject, ev: str | None, evseq, formseq, igseq, rid: str, **items) -> dict:
    r = {"STUDYID": STUDYID, "SITEID": s.site, "SUBJID": s.sid, "EVENTOID": ev or "", "EVENTSEQ": evseq,
         "FORMOID": ds, "FORMSEQ": formseq, "IGOID": ds, "IGSEQ": igseq, "RECORDID": rid, "_ds": ds,
         "_s": s.idx}
    r.update(items)
    return r


def build_dm(s: Subject, labels: bool) -> dict:
    sex = D.codelist_label("SEX", s.sex) if labels else s.sex
    race = D.codelist_label("RACE", s.race) if labels else s.race
    return _row("DM", s, "SCR", 1, 1, 1, "", RFICDAT=crf_date(s.rfic), BRTHDAT=crf_date(s.birth),
                AGE=str(s.age_legacy), AGEU="YEARS", SEX=sex, RACE=race, ETHNIC=s.ethnic, ETHOTH=s.ethoth or "",
                COUNTRY=s.country, ARMCD=s.arm, _rec=s.occurred["SCR"], _ev="SCR")


def build_vs(seeds: Seeds, m: dict, s: Subject, p024: bool) -> list[dict]:
    st = seeds.stream(f"vs/{s.sid}")
    v = m["vitals"][s.sex]
    g = lambda k: (float(v[k][0]), float(v[k][1]))  # noqa: E731
    f_temp = s.country == "USA"
    out = []
    w = s.weight0
    for ev in s.events_in_order:
        sys_ = round(min(185.0, max(95.0, st.gauss(*g("SYSBP")))))
        dia = round(min(105.0, max(55.0, st.gauss(*g("DIABP")))))
        if sys_ < dia + 15:
            dia = max(50, sys_ - 15 - st.randint(0, 10))
        pulse = round(min(110.0, max(48.0, st.gauss(*g("PULSE")))))
        t = min(37.8, max(35.8, st.gauss(*g("TEMP"))))
        temp, tempu = (fmt_dec(t * 9 / 5 + 32, 1), "F") if f_temp else (fmt_dec(t, 1), "C")
        w = min(175.0, max(40.0, w + st.gauss(0.0, 0.7)))
        weight, weightu = (fmt_dec(w / 0.45359237, 1), "LB") if p024 else (fmt_dec(w, 1), "kg")
        out.append(_row("VS", s, ev, 1, 1, 1, "", VSPERF="Y", SYSBP=str(sys_), SYSBPU="mmHg", DIABP=str(dia),
                        DIABPU="mmHg", PULSE=str(pulse), PULSEU="beats/min", TEMP=temp, TEMPU=tempu,
                        WEIGHT=weight, WEIGHTU=weightu, HEIGHT=fmt_dec(s.height, 1), HEIGHTU="cm",
                        _rec=s.occurred[ev], _ev=ev))
    return out


def lab_value(st, p: dict) -> tuple[str, str]:
    x = math.exp(st.gauss(float(p["log_mu"]), float(p["log_sigma"])))
    val = fmt_dec(x, p["decimals"])
    xv = float(val)
    nrind = "L" if xv < float(p["normal_low"]) else ("H" if xv > float(p["normal_high"]) else "N")
    return val, nrind


def _lbloc_row(s: Subject, ev: str, evseq: int, igseq: int, test: str, p: dict, d: dt.date, iso: bool, st) -> dict:
    val, nrind = lab_value(st, p)
    return _row("LBLOC", s, ev, evseq, 1, igseq, "", LBDAT=d.isoformat() if iso else dmy(d), LBTESTCD=test,
                LBORRES=val, LBORRESU=LB_UNIT_LABEL[p["unit"]], LBORNRLO=p["normal_low"],
                LBORNRHI=p["normal_high"], LBNRIND=nrind, _rec=d, _ev=ev, _date=d, _iso=iso)


def build_ae(seeds: Seeds, m: dict, s: Subject, n: int, terms: list[str]) -> list[dict]:
    st = seeds.stream(f"ae/{s.sid}")
    a = m["ae"]
    lo = s.occurred["BL"]
    hi = min(s.last_date() + dt.timedelta(days=14), SOURCE_FREEZE - dt.timedelta(days=40))
    out = []
    for k in range(1, n + 1):
        start = lo + dt.timedelta(days=st.randint(0, max(0, (hi - lo).days)))
        ongoing = st.random() * 1000 < a["ongoing_per_mille"]
        end = None if ongoing else start + dt.timedelta(days=st.randint(1, 45))
        if end is not None and end > SOURCE_FREEZE - dt.timedelta(days=20):
            end = SOURCE_FREEZE - dt.timedelta(days=20)
        out_code = st.choice(["NREC", "RECG"]) if ongoing else wchoice(st, {k2: v for k2, v in a["outcome"].items()
                                                                           if k2 not in ("NREC", "RECG")})
        out.append(_row("AE", s, None, None, k, 1, "", AESPID=str(k), AETERM=st.choice(terms),
                        AESTDAT=crf_date(start), AEENDAT=crf_date(end) if end else "",
                        AEONGO="Y" if ongoing else "N", AESEV=wchoice(st, a["severity"]),
                        AESER=wchoice(st, a["serious"]), AEREL=wchoice(st, a["relatedness"]),
                        AEACN=wchoice(st, a["action"]), AEOUT=out_code,
                        _rec=start + dt.timedelta(days=st.randint(0, 14)), _ev=None, _start=start, _end=end))
    return out


def build_cm(seeds: Seeds, m: dict, s: Subject, n: int, meds: list[tuple]) -> list[dict]:
    st = seeds.stream(f"cm/{s.sid}")
    c = m["cm"]
    route_w = c["route"]
    by_route: dict[str, list] = {}
    for med in meds:
        by_route.setdefault(med[4], []).append(med)
    routes = [r for r in route_w if r in by_route]
    lo = s.occurred["BL"]
    hi = min(s.last_date() + dt.timedelta(days=7), SOURCE_FREEZE - dt.timedelta(days=40))
    route_label = {e[0]: e[1] for e in D.ROUTE_ENTRIES}
    out = []
    for k in range(1, n + 1):
        route = st.weighted_choice(routes, [route_w[r] for r in routes])
        name, indc, dose, unit, _ = st.choice(by_route[route])
        prior = st.random() * 1000 < c["prior_per_mille"]
        if prior:
            start = s.rfic - dt.timedelta(days=st.randint(30, 2500))
        else:
            start = lo + dt.timedelta(days=st.randint(0, max(0, (hi - lo).days)))
        ongoing = st.random() * 1000 < c["ongoing_per_mille"]
        end = None
        if not ongoing:
            end = start + dt.timedelta(days=st.randint(3, 200))
            if end > SOURCE_FREEZE - dt.timedelta(days=20):
                end = SOURCE_FREEZE - dt.timedelta(days=20)
        rec = max(start, s.rfic) + dt.timedelta(days=st.randint(0, 14))
        out.append(_row("CM", s, None, None, k, 1, "", CMTRT=name, CMINDC=indc, CMDOSE=dose, CMDOSU=unit,
                        CMDOSFRQ=wchoice(st, c["frequency"]), CMROUTE=route_label[route],
                        CMSTDAT=crf_date(start), CMENDAT=crf_date(end) if end else "",
                        CMONGO="Y" if ongoing else "N", _rec=rec, _ev=None, _start=start, _end=end))
    return out


def _counts_from_hist(st, hist: dict, n_subjects: int, total: int, eligible: list[int]) -> list[int]:
    keys = [int(k) for k in hist]
    w = [hist[str(k)] for k in keys]
    counts = [st.weighted_choice(keys, w) for _ in range(n_subjects)]
    diff = total - sum(counts)
    cap = max(keys) + 2
    while diff != 0:
        i = st.choice(eligible)
        if diff > 0 and counts[i] < cap:
            counts[i] += 1
            diff -= 1
        elif diff < 0 and counts[i] > 0:
            counts[i] -= 1
            diff += 1
    return counts


def _read_terms(name: str) -> list[str]:
    p = Path(__file__).with_name(name)
    return [ln.strip() for ln in p.read_text(encoding="utf-8").splitlines() if ln.strip() and not ln.startswith("#")]


# ------------------------------------------------------------------------------------------------
# central lab (streamed, never held)
# ------------------------------------------------------------------------------------------------
def lb_pair_rows(seeds: Seeds, plan: "Plan", pair_index: int) -> list[list]:
    """The 18 rows of ``LB`` for occurred event ``pair_index`` (canonical order), as XPT values."""
    sidx, ev, d = plan.pairs[pair_index]
    s = plan.subjects[sidx]
    st = seeds.stream(f"LB/{s.sid}/{ev}")
    t = dt.datetime.combine(d, dt.time(7, 30)) + dt.timedelta(minutes=st.randint(0, 240))
    sas = float((t - SAS_EPOCH).total_seconds())
    acc = f"ACC{pair_index + 1:08d}"
    labs = plan.marginals["labs_central"]
    rows = []
    base = pair_index * 18
    for k, code in enumerate(D.CENTRAL_LAB_CODES):
        p = labs[code]
        val, nrind = lab_value(st, p)
        i = base + k
        unit = LB_UNIT_SYNONYM[p["unit"]] if i in plan.lb_synonym else LB_UNIT_LABEL[p["unit"]]
        if i in plan.lb_sentinel:
            val, nrind = plan.lb_sentinel[i], ""
        rows.append([STUDYID, s.site, s.sid, VISIT_TEXT[ev], sas, code, val, unit, p["normal_low"],
                     p["normal_high"], nrind, acc])
    return rows


# ------------------------------------------------------------------------------------------------
# the plan
# ------------------------------------------------------------------------------------------------
def build_plan(seeds: Seeds, m: dict) -> Plan:
    inj: list = []          # (kind, dataset, row dict or None, column, detail)
    stats: dict = {}
    sites = plan_sites(seeds)
    roles = plan_roles(seeds, sites)
    subjects = plan_subjects(seeds, m, sites)
    rejected = adjust_events(seeds, subjects, roles)
    age_differ = plan_ages(seeds, subjects, rejected)
    site_of = {s["site"]: s for s in sites}

    # unsigned casebooks: the 6 rejected subjects + others (docs/10 §0.3.4: 5,940 signed)
    st = seeds.stream("signatures/unsigned")
    rej_idx = {s.idx for s in rejected}
    others = st.sample([s for s in subjects if s.idx not in rej_idx], N_SUBJECTS - SIGNED_CASEBOOKS - len(rejected))
    for s in list(rejected) + others:
        s.signed = False

    # --- DM, with ETHNIC_OTHER_TEXT on exactly ETHOTH_VALUES subjects
    st = seeds.stream("dm/ethoth")
    for s in st.sample(subjects, ETHOTH_VALUES):
        s.ethoth = st.choice(ETHOTH_TEXTS)
    label_sites = set(roles["labels"])
    for s in subjects:
        s.rows["DM"] = [build_dm(s, s.site in label_sites)]
        s.rows["SV"] = [_row("SV", s, ev, 1, 1, 1, "", SVSTDAT=crf_date(d), _rec=d, _ev=ev)
                        for ev, d in s.occurred.items()]
        s.rows["VS"] = build_vs(seeds, m, s, s.site in roles["p024"])

    # --- LBLOC (local-lab CRF) at the local-lab sites
    lbloc_sites, iso_site = set(roles["lbloc"]), roles["iso"]
    local = m["labs_local"]
    local_codes = list(local)
    lb_subjects = [s for s in subjects if s.site in lbloc_sites]
    st = seeds.stream("LBLOC/counts")
    slots = [(s.idx, ev) for s in lb_subjects for ev in s.events_in_order]
    counts = [st.weighted_choice([0, 1, 2, 3], [38, 36, 20, 6]) for _ in slots]
    target = ROWS["LBLOC"] - N_ORPHANS
    diff = target - sum(counts)
    while diff != 0:
        i = st.below(len(slots))
        if diff > 0 and counts[i] < 4:
            counts[i] += 1
            diff -= 1
        elif diff < 0 and counts[i] > 0:
            counts[i] -= 1
            diff += 1
    per_event: dict = {}
    for (si, ev), c in zip(slots, counts):
        if c:
            per_event[(si, ev)] = c
    for s in lb_subjects:
        st = seeds.stream(f"LBLOC/{s.sid}")
        rows = []
        for ev in s.events_in_order:
            c = per_event.get((s.idx, ev), 0)
            for igseq, test in enumerate(st.sample(local_codes, c), start=1):
                rows.append(_lbloc_row(s, ev, 1, igseq, test, local[test], s.occurred[ev], s.site == iso_site, st))
        s.rows["LBLOC"] = rows

    # orphans: 22 legacy codes not in the schedule, 11 on events with no SV row, 4 on UNS
    st = seeds.stream("LBLOC/orphans")
    orphans = []
    used = set()

    def add_orphan(s: Subject, ev: str, d: dt.date, category: str) -> dict:
        evseq = 1
        if d.day <= 12 and s.site != iso_site:  # orphans are never P-017 cells
            d = d.replace(day=13 + st.below(15))
        test = st.choice(local_codes)
        r = _lbloc_row(s, ev, evseq, 1, test, local[test], d, s.site == iso_site, st)
        r["_orphan"] = category
        s.rows["LBLOC"].append(r)
        used.add((s.idx, ev))
        orphans.append(r)
        return r

    cand_w14 = [s for s in lb_subjects if "WK12" in s.occurred and "WK16" in s.occurred]
    s = st.choice(cand_w14)
    r = add_orphan(s, "W14", s.occurred["WK12"] + dt.timedelta(days=14), "EVENT_NOT_IN_SCHEDULE")
    r["_decision"], r["_correct_event"] = "CORRECT", "WK12"
    cand_dno = [s for s in lb_subjects if "WK20" not in s.occurred and "WK16" in s.occurred]
    s = st.choice(cand_dno)
    r = add_orphan(s, "WK20", s.planned["WK20"], "EVENT_DID_NOT_OCCUR")
    r["_decision"], r["_correct_event"] = "CORRECT", "WK16"
    while sum(1 for o in orphans if o["_orphan"] == "EVENT_NOT_IN_SCHEDULE") < ORPHANS_NOT_IN_SCHEDULE:
        s = st.choice(lb_subjects)
        code = st.choice(sorted(LEGACY_CODES))
        if (s.idx, code) in used:
            continue
        add_orphan(s, code, s.planned["BL"] + dt.timedelta(days=LEGACY_CODES[code] - 1), "EVENT_NOT_IN_SCHEDULE")
    while sum(1 for o in orphans if o["_orphan"] == "EVENT_DID_NOT_OCCUR") < ORPHANS_DNO_EVENT:
        s = st.choice(lb_subjects)
        dno = [ev for ev in SCHEDULED if ev not in s.occurred]
        if not dno:
            continue
        ev = st.choice(dno)
        if (s.idx, ev) in used:
            continue
        add_orphan(s, ev, s.planned[ev], "EVENT_DID_NOT_OCCUR")
    while sum(1 for o in orphans if o["_orphan"] == "UNSCHEDULED_EVENT_NO_SV") < ORPHANS_UNS:
        s = st.choice(lb_subjects)
        if (s.idx, "UNS") in used:
            continue
        d = s.occurred["BL"] + dt.timedelta(days=st.randint(20, 60))
        add_orphan(s, "UNS", d, "UNSCHEDULED_EVENT_NO_SV")
    for o in orphans:
        o.setdefault("_decision", ASSIGN_UNS)
    for s in lb_subjects:
        s.rows["LBLOC"].sort(key=lambda r: (EVENT_RANK[r["EVENTOID"]], r["EVENTSEQ"], r["IGSEQ"]))

    # P-017: exactly 4,104 ambiguous dd/mm collection dates (adjust collection dates by one day)
    st = seeds.stream("LBLOC/p017")
    dmy_rows = [r for s in lb_subjects for r in s.rows["LBLOC"] if not r["_iso"] and "_orphan" not in r]
    n_amb = sum(1 for r in dmy_rows if ambiguous_dmy(r["_date"]))
    need = P017_CELLS - n_amb
    want_amb = need > 0
    cands = []
    for i, r in enumerate(dmy_rows):
        if ambiguous_dmy(r["_date"]) == want_amb:
            continue
        for shift in (1, -1):
            d2 = r["_date"] + dt.timedelta(days=shift)
            if ambiguous_dmy(d2) == want_amb:
                cands.append((i, shift))
                break
    stats["p017_natural"] = n_amb
    stats["p017_shifted"] = abs(need)
    for i, shift in st.sample(cands, abs(need)):
        r = dmy_rows[i]
        d2 = r["_date"] + dt.timedelta(days=shift)
        r["_date"], r["LBDAT"], r["_rec"] = d2, dmy(d2), d2
    for r in dmy_rows:
        if ambiguous_dmy(r["_date"]):
            r["_p017"] = True

    # --- AE / CM
    ae_terms = _read_terms("terms_ae.txt")
    meds = [tuple(x.split("|")) for x in _read_terms("terms_cm.txt")]
    st = seeds.stream("AE/counts")
    elig = [s.idx for s in subjects]
    ae_n = _counts_from_hist(st, m["ae"]["per_subject"], len(subjects), ROWS["AE"], elig)
    st = seeds.stream("CM/counts")
    cm_n = _counts_from_hist(st, m["cm"]["per_subject"], len(subjects), ROWS["CM"], elig)
    for s in subjects:
        s.rows["AE"] = build_ae(seeds, m, s, ae_n[s.idx], ae_terms)
        s.rows["CM"] = build_cm(seeds, m, s, cm_n[s.idx], meds)
        s.rows.setdefault("LBLOC", [])

    # --- global row lists in canonical order, RECORDIDs and 1-based xpt rows
    rows = {ds: [] for ds in CRF_DATASETS}
    for s in subjects:
        for ds in CRF_DATASETS:
            rows[ds].extend(s.rows[ds])
    prefix = {"DM": "DM-", "SV": "SV-", "VS": "VS-", "LBLOC": "LL-", "AE": "AE-", "CM": "CM-"}
    for ds, rs in rows.items():
        for n, r in enumerate(rs, start=1):
            r["_row"] = n
            r["RECORDID"] = f"{prefix[ds]}{100000 + n:06d}" if ds == "LBLOC" else f"{prefix[ds]}{n:07d}"

    # --- VS patterns: P-025 (9 weights outside [20, 300] kg), R03 (9), R05 (3)
    rej_bl = {(s.idx, "BL") for s in rejected}
    st = seeds.stream("VS/patterns")
    vs_pool = [r for r in rows["VS"] if (r["_s"], r["_ev"]) not in rej_bl]
    p025_pool = [r for r in vs_pool if r["SITEID"] not in roles["p024"]]
    p025 = st.sample(p025_pool, P025_CELLS)
    p025_values = ["18.4", "17.9", "19.6", "16.8", "305.2", "312.0", "301.5", "318.7", "309.9"]
    for r, v in zip(sorted(p025, key=lambda r: r["_row"]), p025_values):
        r["WEIGHT"] = v
        r["_p025"] = True
    rest = [r for r in vs_pool if not r.get("_p025")]
    picks = st.sample(rest, R03_ROWS + R05_ROWS)
    for r in picks[:R03_ROWS]:  # transposed systolic / diastolic -> R03 system query after the load
        r["SYSBP"], r["DIABP"] = r["DIABP"], r["SYSBP"]
        r["_r03"] = True
    for r in picks[R03_ROWS:]:
        r["TEMP"] = st.choice(["34.6", "34.8", "42.3"]) if r["TEMPU"] == "C" else st.choice(["94.3", "108.1"])
        r["_r05"] = True
    for r in rows["VS"]:
        if r["WEIGHTU"] == "LB":
            r["_p024"] = True

    # --- background defects (docs/25 §5.3)
    st = seeds.stream("AE/defects")
    n = exact(RATE_AESEV_LABEL, ROWS["AE"])
    for r in st.sample(rows["AE"], n):
        r["AESEV"] = D.codelist_label("AESEV", r["AESEV"])
        r["_aesev_label"] = True
    _partial_dates(st, rows["AE"], "AESTDAT", "AEENDAT", m["partial_dates"]["AE"], m["partial_dates"]["unknown_parts"])
    _hyphens(st, rows["AE"], "AETERM", exact(RATE_UNICODE_HYPHEN, ROWS["AE"]))
    st = seeds.stream("CM/defects")
    _partial_dates(st, rows["CM"], "CMSTDAT", "CMENDAT", m["partial_dates"]["CM"], m["partial_dates"]["unknown_parts"])
    _hyphens(st, rows["CM"], "CMTRT", exact(RATE_UNICODE_HYPHEN, ROWS["CM"]))
    st = seeds.stream("LBLOC/sentinels")
    for r in st.sample([r for r in rows["LBLOC"] if "_orphan" not in r], exact(RATE_SENTINEL, ROWS["LBLOC"])):
        r["LBORRES"], r["LBNRIND"] = st.choice(SENTINELS), ""
        r["_sentinel"] = True

    # --- central-lab pairs and LB defect selections (row indices)
    pairs = [(s.idx, ev, d) for s in subjects for ev, d in s.occurred.items()]
    n_lb = len(pairs) * 18
    synonym_ok = [k for k, c in enumerate(D.CENTRAL_LAB_CODES)
                  if m["labs_central"][c]["unit"] in LB_UNIT_SYNONYM]
    st = seeds.stream("LB/synonyms")
    eligible = [p * 18 + k for p in range(len(pairs)) for k in synonym_ok]
    lb_synonym = set(st.sample(eligible, exact(RATE_LB_UNIT_SYNONYM, ROWS["LB"])))
    del eligible
    st = seeds.stream("LB/sentinels")
    lb_sentinel = {}
    n_sent = exact(RATE_SENTINEL, ROWS["LB"])
    while len(lb_sentinel) < n_sent:
        i = st.below(n_lb)
        if i not in lb_synonym and i not in lb_sentinel:
            lb_sentinel[i] = st.choice(SENTINELS)

    # --- rejected VS forms and held LB item groups (declared dependency, docs/23 §2.3)
    rej_out, held = [], []
    pair_index = {(si, ev): i for i, (si, ev, _) in enumerate(pairs)}
    creat = D.CENTRAL_LAB_CODES.index("CREAT")
    for s in rejected:
        key = f"{s.site}|{s.sid}|BL|1|BL|VS|1"
        rej_out.append((s, key))
        for ev in POST_BL:
            if ev in s.occurred:
                pi = pair_index[(s.idx, ev)]
                held.append((s, ev, pi, pi * 18 + creat))
    lbloc_creat_post_bl = sum(1 for s in rejected for r in s.rows["LBLOC"]
                              if r["LBTESTCD"] == "CREAT" and r["EVENTOID"] in POST_BL)

    plan = Plan(marginals=m, sites=sites, subjects=subjects, roles=roles, rows=rows, pairs=pairs,
                lb_synonym=lb_synonym, lb_sentinel=lb_sentinel, orphans=sorted(orphans, key=lambda r: r["_row"]),
                rejected=rej_out, held=held, queries=[], attributes=[], injections=inj, stats=stats)
    stats["lbloc_creat_post_bl_of_rejected"] = lbloc_creat_post_bl
    stats["age_differ_subjects"] = [s.sid for s in age_differ]
    stats["site_of"] = site_of
    plan_queries(seeds, plan)
    plan_attributes(seeds, plan)
    return plan


def _partial_dates(st, rows: list[dict], start_col: str, end_col: str, weights: dict, parts: dict) -> None:
    n = exact(RATE_PARTIAL_DATE, len(rows))
    for r in st.sample(rows, n):
        col = start_col if r["_end"] is None else st.weighted_choice([start_col, end_col],
                                                                     [weights[start_col], weights[end_col]])
        d = r["_start"] if col == start_col else r["_end"]
        dm_ = st.weighted_choice([False, True], [parts["day"], parts["day_month"]])
        r[col] = crf_partial(d, dm_)
        r["_partial"] = col


def _hyphens(st, rows: list[dict], col: str, n: int) -> None:
    pool = [r for r in rows if "-" in r[col]]
    for r in st.sample(pool, n):
        r[col] = r[col].replace("-", st.choice(UNICODE_HYPHENS), 1)
        r["_hyphen"] = True


# ------------------------------------------------------------------------------------------------
# queries (docs/25 §5.2; docs/10 §0.3.4)
# ------------------------------------------------------------------------------------------------
QUERY_TEXTS = {
    "ITEM": ["Please confirm the value against the source document.", "Value outside the expected range: please verify.",
             "Please check the date entered.", "Please confirm the unit used.", "Missing information: please complete or explain."],
    "EVENT": ["Please confirm the visit date.", "Visit outside the protocol window: please explain."],
    "FORM": ["Please review the whole form against the source.", "Form incomplete: please complete or mark not done."],
}
ANSWERS = ["Value confirmed against the source.", "Corrected as per source document.", "Confirmed by the investigator.",
           "Transcription checked; no change needed."]
CLOSE_TEXTS = ["Answer accepted, query closed.", "Closed after correction.", "Closed: confirmed."]
REOPEN_TEXTS = ["Answer not sufficient: please provide the source reference."]


def _msg_pattern(st, final: str) -> list[str]:
    if final == "OPEN":
        return ["OPEN"] if st.random() < 0.8 else ["OPEN", "ANSWERED", "OPEN"]
    if final == "ANSWERED":
        return ["OPEN", "ANSWERED"] if st.random() < 0.85 else ["OPEN", "ANSWERED", "OPEN", "ANSWERED"]
    x = st.random()
    if x < 0.25:
        return ["OPEN", "CLOSED"]
    if x < 0.9:
        return ["OPEN", "ANSWERED", "CLOSED"]
    return ["OPEN", "ANSWERED", "OPEN", "CLOSED"]


def plan_queries(seeds: Seeds, plan: Plan) -> None:
    st = seeds.stream("queries")
    rej_bl = {(s.idx, "BL") for s, _ in plan.rejected}
    crf = [r for ds in CRF_DATASETS for r in plan.rows[ds]
           if "_orphan" not in r and not (r["_ds"] == "VS" and (r["_s"], r["_ev"]) in rej_bl)]
    item_rows = st.sample(crf, QUERY_ITEM_LEVEL)
    threads = []
    for r in item_rows:
        cols = [c for c, _ in ITEMS[r["_ds"]] if c not in UNIT_COLUMNS and r[c] not in ("", None)]
        threads.append({"level": "ITEM", "row": r, "item": st.choice(cols)})
    sv_rows = [r for r in plan.rows["SV"]]
    for r in st.sample(sv_rows, QUERY_EVENT_LEVEL):
        threads.append({"level": "EVENT", "row": r, "item": None})
    for r in st.sample(crf, QUERY_FORM_LEVEL):
        threads.append({"level": "FORM", "row": r, "item": None})
    finals = [k for k, v in CARRIED_FINAL_STATUS.items() for _ in range(v)]
    st.shuffle(finals)
    carried = [t for t in threads if t["level"] != "FORM"]
    for t, f in zip(carried, finals):
        t["final"] = f
    for t in threads:
        if t["level"] == "FORM":
            t["final"] = st.weighted_choice(["CLOSED", "OPEN", "ANSWERED"], [85, 10, 5])
    users = {"opener": [D.DM_REVIEWER, D.CRA_MONITOR]}
    for t in threads:
        r = t["row"]
        s = plan.subjects[r["_s"]]
        site = s.site
        base = r["_rec"] + dt.timedelta(days=st.randint(2, 30))
        pattern = _msg_pattern(st, t["final"])
        opener = st.choice(users["opener"])
        msgs = []
        when = dt.datetime.combine(base, dt.time(9, 0)) + dt.timedelta(minutes=st.randint(0, 480))
        for k, status in enumerate(pattern, start=1):
            if k > 1:
                when = when + dt.timedelta(days=st.randint(1, 12), minutes=st.randint(0, 300))
            limit = dt.datetime.combine(SOURCE_FREEZE - dt.timedelta(days=1), dt.time(17, 0))
            if when > limit:
                when = limit - dt.timedelta(minutes=10 * (len(pattern) - k))
            if status == "OPEN":
                text = st.choice(QUERY_TEXTS[t["level"]]) if k == 1 else st.choice(REOPEN_TEXTS)
                user = opener
            elif status == "ANSWERED":
                text, user = st.choice(ANSWERS), D.site_users(site)[st.choice(["crc1", "crc2"])]
            else:
                text, user = st.choice(CLOSE_TEXTS), opener
            msgs.append((k, status, text, user, when))
        t["msgs"] = msgs
        t["open_time"] = msgs[0][4]
    threads.sort(key=lambda t: (plan.subjects[t["row"]["_s"]].sid, t["open_time"], t["row"]["_ds"],
                                t["row"]["_row"], t["level"], t["item"] or ""))
    for n, t in enumerate(threads, start=1):
        t["id"] = f"Q{n:06d}"
    plan.queries = threads


# ------------------------------------------------------------------------------------------------
# attributes (SDV, FREEZE on forms; no LOCK) and signatures
# ------------------------------------------------------------------------------------------------
RATE_SDV = 0.60
RATE_FREEZE = 0.80


def plan_attributes(seeds: Seeds, plan: Plan) -> None:
    st = seeds.stream("attributes")
    rej = {s.idx for s, _ in plan.rejected}
    forms = [r for ds in ("DM", "VS", "AE", "CM") for r in plan.rows[ds] if r["_s"] not in rej]
    sdv = st.sample(forms, exact(RATE_SDV, len(forms)))
    signed_forms = [r for r in forms if plan.subjects[r["_s"]].signed]
    freeze = st.sample(signed_forms, exact(RATE_FREEZE, len(signed_forms)))
    out = []
    for attr, chosen in (("SDV", sdv), ("FREEZE", freeze)):
        for r in chosen:
            out.append({"attr": attr, "row": r, "days": st.randint(10, 60) if attr == "SDV" else st.randint(1, 5),
                        "minute": st.randint(0, 420)})
    plan.attributes = out
    plan.stats["attribute_eligible_forms"] = len(forms)
    plan.stats["attribute_eligible_signed_forms"] = len(signed_forms)


# ------------------------------------------------------------------------------------------------
# checks (binding figures)
# ------------------------------------------------------------------------------------------------
def check_plan(plan: Plan) -> dict:
    """Assert every binding figure that the plan fixes; return them."""
    subs = plan.subjects
    sites = {s.site for s in subs}
    per_site = {}
    for s in subs:
        per_site[s.site] = per_site.get(s.site, 0) + 1
    occurred = sum(len(s.occurred) for s in subs)
    dno = N_SUBJECTS * N_SCHEDULED - occurred
    rows = {ds: len(plan.rows[ds]) for ds in CRF_DATASETS}
    rows["LB"] = len(plan.pairs) * 18
    orphans = plan.orphans
    p017 = sum(1 for r in plan.rows["LBLOC"] if r.get("_p017"))
    p024_sites = sorted({r["SITEID"] for r in plan.rows["VS"] if r["WEIGHTU"] == "LB"})
    p025 = sum(1 for r in plan.rows["VS"] if r.get("_p025"))
    q_form = sum(1 for t in plan.queries if t["level"] == "FORM")
    figures = {
        "sites": len(sites), "subjects": len(subs), "min_subjects_per_site": min(per_site.values()),
        "max_subject_number": max(int(s.sid[-4:]) for s in subs), "occurred": occurred, "dno": dno,
        "rows": rows, "total_rows": sum(rows.values()), "orphans": len(orphans),
        "orphans_by_category": {c: sum(1 for o in orphans if o["_orphan"] == c)
                                for c in ("EVENT_NOT_IN_SCHEDULE", "EVENT_DID_NOT_OCCUR", "UNSCHEDULED_EVENT_NO_SV")},
        "orphan_decisions": {d: sum(1 for o in orphans if o["_decision"] == d) for d in (ASSIGN_UNS, "CORRECT")},
        "p017": p017, "p024_sites": p024_sites, "p025": p025, "queries": len(plan.queries), "queries_form": q_form,
        "rejected": len(plan.rejected), "held": len(plan.held),
    }
    assert figures["sites"] == N_SITES and figures["subjects"] == N_SUBJECTS
    assert figures["min_subjects_per_site"] >= MIN_PER_SITE and figures["max_subject_number"] < 9000
    assert occurred == N_OCCURRED and dno == N_DNO, (occurred, dno)
    assert rows == ROWS, rows
    assert figures["total_rows"] == TOTAL_ROWS
    assert len(orphans) == N_ORPHANS
    assert figures["orphans_by_category"] == {"EVENT_NOT_IN_SCHEDULE": ORPHANS_NOT_IN_SCHEDULE,
                                              "EVENT_DID_NOT_OCCUR": ORPHANS_DNO_EVENT,
                                              "UNSCHEDULED_EVENT_NO_SV": ORPHANS_UNS}
    assert figures["orphan_decisions"] == {ASSIGN_UNS: ORPHAN_UNS, "CORRECT": ORPHAN_CORRECT}
    uns = uns_instances(plan)
    figures["uns_instances"] = len(uns)
    assert sum(len(u["rows"]) for u in uns) == ORPHAN_UNS
    for o in orphans:  # the visit of an orphan has no SV row for that subject
        assert o["EVENTOID"] not in subs[o["_s"]].occurred
        assert not o.get("_p017")
    assert p017 == P017_CELLS, p017
    assert len(p024_sites) == P024_SITES and p025 == P025_CELLS
    assert len(plan.queries) == QUERY_THREADS and q_form == QUERY_FORM_LEVEL
    assert len(plan.rejected) == 6 and len(plan.held) == HELD
    assert sorted(s.rejected_k for s, _ in plan.rejected) == sorted(REJECTED_POST_BL)
    assert plan.stats["lbloc_creat_post_bl_of_rejected"] == 0
    assert sum(1 for s in subs if s.signed) == SIGNED_CASEBOOKS
    return figures


# ------------------------------------------------------------------------------------------------
# assign_unscheduled (docs/21 §0.7, H-250): the 35 orphans of pattern P-026 placed in event group UNS
# ------------------------------------------------------------------------------------------------
def lbloc_date_iso(v: str) -> str:
    """LBLOC collection date as ISO (per-site policy of P-017: dd/mm/yyyy, one ISO site)."""
    if "-" in v:
        return v
    d, m, y = v.split("/")
    return f"{y}-{m}-{d}"


# ------------------------------------------------------------------------------------------------
# assign_sequence (docs/21 §0.6, H-225, H-257): the LB item-group order of XP-301
# ------------------------------------------------------------------------------------------------
LBTESTCD_POS = {c: i for i, c in enumerate(D.codelist_codes("LBTESTCD"))}


def central_natural_key(sid: str, ev: str, test: str) -> list[str]:
    """Natural key of a central-lab ``LB`` row (``LB.SUBJID``, ``LB.VISIT``, ``LB.LBTESTCD``; docs/20 §3)."""
    return [sid, VISIT_TEXT[ev], test]


def lb_order_key(date_iso: str | None, test: str, natural_key: list[str], union_tag: str) -> tuple:
    """Sort key of one row of the ``LB`` item-group partition, docs/21 §0.6 rule 3 with the template's
    ``order_by = [LBDAT]`` and ``design_order = LBTESTCD``: collection date (DATE, chronological; NULL last),
    then the position of the test code in the ``LBTESTCD`` codelist, then the natural key of A
    (``composite_key`` bytes), then ``union_tag``. Never the source row order or the legacy ``IGSEQ``."""
    return (date_iso is None, date_iso or "", LBTESTCD_POS[test], composite_key(natural_key), union_tag)


def lbloc_order_key(r: dict) -> tuple:
    return lb_order_key(lbloc_date_iso(r["LBDAT"]), r["LBTESTCD"], [r["RECORDID"]], "LBLOC")


def lb_item_group_seqs(sid: str, ev: str, central_date: str | None, local_rows: list[dict]) -> tuple[dict, dict]:
    """``item_group_seq`` of every LB item group of one (subject, event) partition (docs/21 §0.6 rules 3-4):
    the 18 central tests on ``central_date`` (``None``: no central rows) and the local rows placed in the
    event. Returns ``({LBTESTCD: seq}, {RECORDID: seq})``."""
    entries = []
    if central_date is not None:
        entries += [(lb_order_key(central_date, c, central_natural_key(sid, ev, c), "LB"), "LB", c)
                    for c in D.CENTRAL_LAB_CODES]
    entries += [(lbloc_order_key(r), "LBLOC", r["RECORDID"]) for r in local_rows]
    entries.sort(key=lambda e: e[0])
    central, local = {}, {}
    for n, (_, tag, k) in enumerate(entries, start=1):
        (central if tag == "LB" else local)[k] = n
    return central, local


def uns_instances(plan: "Plan") -> list[dict]:
    """One unscheduled instance per (subject, legacy visit code, collection date) (``group_by`` of
    docs/21 §0.7); ``event_group_seq`` per subject ordered by event date, then legacy visit code (no XP-301
    subject has an earlier UNS instance in either mode). Rows inside the instance are ordered by
    ``assign_sequence`` (docs/21 §0.6 rule 3, :func:`lbloc_order_key`) and take item-group sequences 1, 2, …
    (no central-lab item group precedes them in ``UNS``)."""
    groups: dict = {}
    for o in plan.orphans:
        if o["_decision"] != ASSIGN_UNS:
            continue
        s = plan.subjects[o["_s"]]
        date = lbloc_date_iso(o["LBDAT"])
        groups.setdefault((s.idx, o["EVENTOID"], date), []).append(o)
    per_subject: dict = {}
    for (si, ev, date), rows in groups.items():
        per_subject.setdefault(si, []).append((date, ev, rows))
    out = []
    for si in sorted(per_subject):
        s = plan.subjects[si]
        for k, (date, ev, rows) in enumerate(sorted(per_subject[si], key=lambda x: (x[0], x[1])), start=1):
            rows = sorted(rows, key=lbloc_order_key)
            out.append({"subject": s.sid, "site": s.site, "subject_idx": si, "legacy_event": ev, "event_date": date,
                        "event_group": UNS_EVENT, "event_group_seq": k, "event": UNS_EVENT, "form": "LB",
                        "form_seq": 1, "rows": rows})
    return out
