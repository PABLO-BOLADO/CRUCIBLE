"""B_poor base study (docs/25 §4, "Base study (before injection)").

Builds the clean study on the XP-301 design: 50 subjects at sites 001 (18, including the two
collision subjects), 002 (16) and 003 (16); 550 scheduled events (530 occurred, 20 did not occur,
declared by the plan); ``SV`` 530, ``VS`` 530, ``LB`` 9,540 (530 x 18), ``LBLOC`` 120 (sites 002
and 003), ``AE`` 150, ``CM`` 200, ``DM`` 50 (+ column ``ETHOTH``), ``SC`` 50.

Every source row carries two views of its data:

- ``cols``  — the legacy export **as entered** (text; dates ``DD MON YYYY``; units as typed), which
  the defect injector later corrupts;
- ``truth`` — what B must hold for the row after the scripted decisions, in the target wire format
  of docs/23 §4.1 (``{design item: (value, unit)}``). It is the generator's own oracle and feeds the
  "ideal package" loaded into vaultsim for the golden readback figures.
"""

from __future__ import annotations

import datetime as dt
from decimal import ROUND_HALF_EVEN, Decimal

from ... import design as D
from ...seeds import Seeds

STUDYID = "XP-301"
SITES = ("001", "002", "003")
COLLISION_SUBJECTS = ("XP301-001-9001", "XP301-001-9002")
CASCADE_SUBJECT = "XP301-003-8016"            # BP-11
REJECTED_VS_FORM = ("XP301-002-8004", "WK08")  # BP-32
SPECIAL_SUBJECTS = frozenset(COLLISION_SUBJECTS + (CASCADE_SUBJECT,))
MONTHS = ("JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC")
LB_PER_KG = Decimal("0.45359237")
CM_PER_IN = Decimal("2.54")
SAS_EPOCH = dt.datetime(1960, 1, 1)

# legacy visit text of the central-lab transfer (template map visit_to_event)
VISIT_TEXT = {"SCR": "SCREENING", "BL": "BASELINE", "WK02": "WEEK 2", "WK04": "WEEK 4", "WK06": "WEEK 6",
              "WK08": "WEEK 8", "WK12": "WEEK 12", "WK16": "WEEK 16", "WK20": "WEEK 20", "WK24": "WEEK 24",
              "EOT": "END OF TREATMENT", "FU": "FOLLOW-UP"}
# legacy unit text of VS (as entered) <-> design unit code
VS_UNIT_TEXT = {"MMHG": "mmHg", "BPM": "beats/min", "C": "C", "KG": "kg", "CM": "cm"}
VS_ITEMS = (("SYSBP", "VSORRES_SYSBP"), ("DIABP", "VSORRES_DIABP"), ("PULSE", "VSORRES_PULSE"),
            ("TEMP", "VSORRES_TEMP"), ("WEIGHT", "VSORRES_WEIGHT"), ("HEIGHT", "VSORRES_HEIGHT"))
LBUNIT_LABEL = dict(D.LBUNIT_ENTRIES)
NRIND_TEXT = {"N": "NORMAL", "L": "LOW", "H": "HIGH", "ABN": "ABNORMAL"}
# local-lab tests of the LBLOC CRF (none of them is a central test, so central and local rows of one
# visit never tie on (LBDAT, LBTESTCD); glucose appears only in the BP-22 rows, which are skipped)
LOCAL_TESTS = (
    # code, unit code, low, high, mean, sd, decimals
    ("HBA1C", "PCT", "4.0", "5.6", 5.3, 0.4, 1),
    ("TSH", "UIU_ML", "0.40", "4.00", 1.8, 0.7, 2),
    ("CK", "U_L", "30", "200", 110.0, 40.0, 0),
    ("VITB12", "PG_ML", "200", "900", 450.0, 120.0, 0),
)
DESIGN_TEST_ORDER = {c: i for i, (c, _) in enumerate(D.LBTESTCD_ENTRIES)}
EVENT_ORDER = {e: i for i, e in enumerate(["SCR", "BL", "WK02", "WK04", "WK06", "WK08", "WK12", "WK16", "WK20",
                                           "WK24", "EOT", "FU", "LOGS"], start=1)}

# hand-written plain-language AE phrases (not MedDRA terms, docs/25 §9)
AE_TERMS = (
    "Headache", "Nausea", "Dizziness", "Tiredness", "Dry mouth", "Skin rash", "Itching", "Back pain",
    "Joint pain", "Cough", "Sore throat", "Runny nose", "Diarrhoea", "Constipation", "Stomach ache",
    "Trouble sleeping", "Muscle cramps", "Feeling anxious", "Blurred vision", "Hot flushes",
    "Swollen ankles", "Fast heartbeat", "Low mood", "Sweating at night", "Application site redness",
    "Application site itching", "Mild fever", "Ear ache", "Toothache", "Loss of appetite",
)
# WHO INNs (not WHODrug codes): (name, dose, unit, frequency, route, indication)
CM_DRUGS = (
    ("Paracetamol", "500", "MG", "QID", "ORAL", "Headache"),
    ("Ibuprofen", "400", "MG", "TID", "ORAL", "Back pain"),
    ("Metformin", "850", "MG", "BID", "ORAL", "Type 2 diabetes"),
    ("Atorvastatin", "20", "MG", "QD", "ORAL", "High cholesterol"),
    ("Lisinopril", "10", "MG", "QD", "ORAL", "High blood pressure"),
    ("Amlodipine", "5", "MG", "QD", "ORAL", "High blood pressure"),
    ("Omeprazole", "20", "MG", "QD", "ORAL", "Heartburn"),
    ("Levothyroxine", "75", "UG", "QD", "ORAL", "Underactive thyroid"),
    ("Sertraline", "50", "MG", "QD", "ORAL", "Low mood"),
    ("Salbutamol", "2", "PUFF", "PRN", "INHAL", "Asthma"),
    ("Cetirizine", "10", "MG", "QD", "ORAL", "Hay fever"),
    ("Loratadine", "10", "MG", "QD", "ORAL", "Hay fever"),
    ("Simvastatin", "40", "MG", "QPM", "ORAL", "High cholesterol"),
    ("Aspirin", "75", "MG", "QD", "ORAL", "Heart protection"),
    ("Furosemide", "40", "MG", "QAM", "ORAL", "Swollen ankles"),
    ("Hydrochlorothiazide", "12.5", "MG", "QD", "ORAL", "High blood pressure"),
    ("Docusate", "100", "MG", "BID", "ORAL", "Constipation"),
    ("Loperamide", "2", "MG", "PRN", "ORAL", "Diarrhoea"),
    ("Hydrocortisone", "1", "PCT", "BID", "TOPICAL", "Skin rash"),
    ("Zolpidem", "5", "MG", "QPM", "ORAL", "Trouble sleeping"),
    ("Timolol", "1", "GTT", "BID", "OPHTHALMIC", "Glaucoma"),
    ("Fluticasone", "1", "SPRAY", "QD", "NASAL", "Hay fever"),
    ("Vitamin D", "1000", "IU", "QD", "ORAL", "Supplement"),
    ("Calcium carbonate", "1250", "MG", "BID", "ORAL", "Supplement"),
    ("Tamsulosin", "0.4", "MG", "QD", "ORAL", "Urinary symptoms"),
)
ETHOTH_TEXTS = ("Mixed heritage", "Mediterranean", "Prefers to self-describe", "Mixed North African and European",
                "Middle Eastern", "Mixed Caribbean and European")
SC_EDUCATION = ("PRIMARY", "SECONDARY", "VOCATIONAL", "UNIVERSITY", "POSTGRADUATE")
SC_HANDEDNESS = ("RIGHT", "LEFT", "AMBIDEXTROUS")
NY_DECODE = {"Y": "Yes", "N": "No"}            # decode of the NY codelist (BP-39 AESERDEC)
UNS = "UNS"                                    # V_vault unscheduled event group (repeating, forms VS and LB)


# --------------------------------------------------------------------------------------------
# small helpers
# --------------------------------------------------------------------------------------------
def dmy(d: dt.date) -> str:
    """Legacy CRF date text ``DD MON YYYY``."""
    return f"{d.day:02d} {MONTHS[d.month - 1]} {d.year}"


def site_date(d: dt.date, site: str) -> str:
    """LBLOC dates as each site writes them: 002 ``dd/mm/yyyy``, 003 ``mm/dd/yyyy``."""
    if site == "002":
        return f"{d.day:02d}/{d.month:02d}/{d.year}"
    return f"{d.month:02d}/{d.day:02d}/{d.year}"


def sas_datetime(d: dt.date, hhmm: str) -> float:
    h, m = (int(x) for x in hhmm.split(":"))
    return float(int((dt.datetime.combine(d, dt.time(h, m)) - SAS_EPOCH).total_seconds()))


def dec_text(x: float, decimals: int) -> str:
    q = Decimal(1).scaleb(-decimals) if decimals else Decimal(1)
    return str(Decimal(repr(x)).quantize(q, rounding=ROUND_HALF_EVEN))


def kg_to_lb_text(kg: str) -> str:
    return str((Decimal(kg) / LB_PER_KG).quantize(Decimal("0.1"), rounding=ROUND_HALF_EVEN))


def lb_to_kg_text(lb: str) -> str:
    return str((Decimal(lb) * LB_PER_KG).quantize(Decimal("0.1"), rounding=ROUND_HALF_EVEN))


def cm_to_in_text(cm: str) -> str:
    return str((Decimal(cm) / CM_PER_IN).quantize(Decimal("0.1"), rounding=ROUND_HALF_EVEN))


def in_to_cm_text(inch: str) -> str:
    return str((Decimal(inch) * CM_PER_IN).quantize(Decimal("0.1"), rounding=ROUND_HALF_EVEN))


def nrind(value: str, low: str, high: str) -> str:
    v = Decimal(value)
    return "L" if v < Decimal(low) else ("H" if v > Decimal(high) else "N")


def last_change(d: dt.date, hhmm: str) -> str:
    """BP-40: legacy last-change timestamp of a VS record (system metadata, two days after the visit)."""
    return f"{(d + dt.timedelta(days=2)).isoformat()}T{hhmm}:00"


def subject_number(subject: str) -> str:
    return subject.split("-")[2]


def record_id(form: str, subject: str, event: str, form_seq: int, ig_seq: int) -> str:
    _, site, num = subject.split("-")
    return f"{form}-{site}-{num}-{event}-{form_seq}-{ig_seq}"


# --------------------------------------------------------------------------------------------
# rows
# --------------------------------------------------------------------------------------------
class Row:
    """One source row. ``uid`` is the creation order (stable); ``xpt_row`` is set when written."""

    _next = 0

    def __init__(self, ds: str, site: str, subject: str, cols: dict, *, event: str | None = None,
                 form: str | None = None, truth: dict | None = None, record_id: str | None = None,
                 legacy_event: str | None = None, form_seq: int = 1, ig_seq: int = 1, date: dt.date | None = None):
        Row._next += 1
        self.uid = Row._next
        self.ds = ds
        self.site = site
        self.subject = subject
        self.cols = cols
        self.event = event                  # true design event (None if the row has none)
        self.egseq = 1                      # event group repeat key in the target (UNS placements: 1..n)
        self.target_subject: str | None = None  # BP-07: subject key after the signed CORRECT
        self.legacy_event = legacy_event    # EVENTOID the legacy system used (WK06 for BP-10)
        self.form = form                    # target form (None: SC, no target)
        self.truth = truth                  # {item: (value, unit)} in wire format, None if never sent
        self.record_id = record_id
        self.form_seq = form_seq            # legacy repeat keys (kept as data)
        self.ig_seq = ig_seq
        self.date = date                    # record date used for history times
        self.defects: list[str] = []        # BP ids on this row
        self.reserved = False               # rows that must stay clean (BP-32 form and its LB groups)
        self.xpt_row: int | None = None
        self.added = False                  # injected row (not part of the base counts)
        self.odm = ds not in ("LB",)        # CRF rows are in the ODM; the lab transfer is not
        self.duplicate_of: "Row | None" = None
        # outcome fields (filled by outcomes.classify)
        self.profile: str | None = None
        self.inherited: str | None = None
        self.parent: "Row | None" = None
        self.decision: str | None = None
        self.final: str | None = None
        self.hold: str | None = None
        self.target_key: tuple | None = None
        self.supp_key: tuple | None = None   # H-265/H-266: the key of the row in the dataset's supplemental form
        self.supplemental = False            # H-266: the row is loaded whole into the supplemental form
        self.outcome: str | None = None     # LOADED | NO_INFORMATION:DUPLICATE_ROW | SPONSOR_DECLINED
        self.loaded_by: str | None = None   # direct | CORRECT | assign_unscheduled | quarantine_released | ...
        self.after_run2: str | None = None  # final_row_status after the first two loads (before close)
        self.uns = False                    # placed by assign_unscheduled

    @property
    def tsubject(self) -> str:
        """Subject key in the target (BP-07 rows: the corrected one)."""
        return self.target_subject or self.subject

    def clean(self) -> bool:
        return not self.defects and not self.reserved and self.subject not in SPECIAL_SUBJECTS

    def __repr__(self) -> str:  # pragma: no cover - debugging aid
        return f"Row({self.ds}#{self.uid} {self.subject} {self.event} {self.defects})"


class Study:
    def __init__(self):
        self.subjects: list[tuple[str, str]] = []            # (site, subject) in canonical order
        self.timeline: dict[str, dict[str, dt.date]] = {}    # subject -> event -> planned/actual date
        self.occurred: dict[str, list[str]] = {}             # subject -> occurred scheduled events
        self.dno: list[tuple[str, str, str]] = []            # (subject, event, reason) declared by the plan
        self.rows: dict[str, list[Row]] = {ds: [] for ds in ("DM", "SV", "VS", "LB", "LBLOC", "AE", "CM", "SC")}
        self.vs_time: dict[tuple[str, str], str] = {}
        self.site_of: dict[str, str] = {}
        self.tz: dict[str, str] = {}
        self.country: dict[str, str] = {}

    def by_subject(self, ds: str, subject: str) -> list[Row]:
        return [r for r in self.rows[ds] if r.subject == subject]

    def add(self, row: Row) -> Row:
        self.rows[row.ds].append(row)
        return row


# --------------------------------------------------------------------------------------------
# generation
# --------------------------------------------------------------------------------------------
def subject_list() -> list[tuple[str, str]]:
    out = [("001", f"XP301-001-{8000 + n:04d}") for n in range(1, 17)]
    out += [("001", s) for s in COLLISION_SUBJECTS]
    out += [("002", f"XP301-002-{8000 + n:04d}") for n in range(1, 17)]
    out += [("003", f"XP301-003-{8000 + n:04d}") for n in range(1, 17)]
    return out


def _clip(x: float, lo: float, hi: float) -> float:
    return max(lo, min(hi, x))


def plan_timeline(s, march: bool) -> dict[str, dt.date]:
    if march:
        rfic = dt.date(2025, 3, 1) + dt.timedelta(days=s.randint(0, 30))
    else:
        start = dt.date(2024, 9, 2)
        rfic = start + dt.timedelta(days=s.randint(0, (dt.date(2025, 2, 28) - start).days))
    scr = rfic + dt.timedelta(days=s.randint(0, 3))
    bl = scr + dt.timedelta(days=s.randint(7, 27))
    t = {"RFIC": rfic, "SCR": scr, "BL": bl}
    for name, _, _, _, window, _ in D.SCHEDULE[2:9]:
        _, target, minus, plus = window
        t[name] = bl + dt.timedelta(days=target - 1 + s.randint(-minus, plus))
    t["EOT"] = bl + dt.timedelta(days=182 - s.randint(0, 5))
    t["FU"] = t["EOT"] + dt.timedelta(days=28 + s.randint(-7, 7))
    return t


def build_base(seeds: Seeds, sites: dict, roles: dict) -> Study:
    """The clean study. ``roles`` carries the subject choices that shape the base data (BP-16
    consent in March 2025, BP-34 R01 age mismatches, BP-26 ``ETHOTH`` texts)."""
    st = Study()
    st.subjects = subject_list()
    for site, subj in st.subjects:
        st.site_of[subj] = site
        st.tz[site] = sites[site]["tz"]
        st.country[site] = sites[site]["country"]

    # timelines
    for site, subj in st.subjects:
        st.timeline[subj] = plan_timeline(seeds.stream(f"timeline/{subj}"), subj in roles["march_consent"])

    # did-not-occur events: 20, declared by the plan (no SV row)
    dno_stream = seeds.stream("dno")
    eligible = [s for _, s in st.subjects if s not in SPECIAL_SUBJECTS and s != REJECTED_VS_FORM[0]]
    per_site = {"001": 5, "002": 5, "003": 4}
    chosen = []
    for site, k in per_site.items():
        pool = [s for s in eligible if st.site_of[s] == site]
        chosen += sorted(dno_stream.sample(pool, k))
    doubles = set(dno_stream.sample(chosen, 6))
    dno_events = ["WK04", "WK08", "WK12", "WK16", "WK20", "WK24", "FU"]
    for subj in chosen:
        evs = dno_stream.sample(dno_events, 2 if subj in doubles else 1)
        for ev in sorted(evs, key=EVENT_ORDER.get):
            st.dno.append((subj, ev, "MISSED"))
    assert len(st.dno) == 20
    dno_set = {(s, e) for s, e, _ in st.dno}
    for _, subj in st.subjects:
        st.occurred[subj] = [e for e in D.SCHEDULED_EVENTS if (subj, e) not in dno_set]

    # DM, SC
    for site, subj in st.subjects:
        s = seeds.stream(f"DM/{subj}")
        t = st.timeline[subj]
        rfic = t["RFIC"]
        age = s.randint(19, 79)
        birth = dt.date(rfic.year - age, 1, 1) + dt.timedelta(days=s.randint(0, 364))
        from vaultsim.rules import age_years

        computed = age_years(birth, rfic)
        age_src = computed + (s.choice([-1, 1]) if subj in roles["r01"] else 0)
        sex = s.choice(["M", "F"])
        race = s.weighted_choice(["WHITE", "BLACK", "ASIAN", "AIAN", "NHPI", "NOTREP"], [68, 12, 11, 3, 2, 4])
        ethnic = s.weighted_choice(["NOTHISP", "HISP", "NOTREP", "UNK"], [78, 14, 5, 3])
        arm = s.choice(["PBO", "XANL", "XANH"])
        ethoth = roles["ethoth"].get(subj)
        cols = {"RFICDAT": dmy(rfic), "BRTHDAT": dmy(birth), "AGE": str(age_src), "AGEU": "YEARS", "SEX": sex,
                "RACE": race, "ETHNIC": ethnic, "ETHOTH": ethoth, "COUNTRY": st.country[site], "ARMCD": arm}
        truth = {"RFICDAT": (rfic.isoformat(), None), "BRTHDAT": (birth.isoformat(), None),
                 "AGE": (str(age_src), None), "AGEU": ("YEARS", None), "SEX": (sex, None), "RACE": (race, None),
                 "ETHNIC": (ethnic, None), "COUNTRY": (st.country[site], None), "ARMCD": (arm, None)}
        st.add(Row("DM", site, subj, cols, event="SCR", form="DM", truth=truth,
                   record_id=record_id("DM", subj, "SCR", 1, 1), legacy_event="SCR", date=t["SCR"]))
        edu = s.choice(SC_EDUCATION)
        hand = seeds.stream(f"SC/hand/{subj}").weighted_choice(list(SC_HANDEDNESS), [85, 12, 3])
        # BP-27: no SC form in casebook version 1; carried by the new form SC of design change DC-B_poor-02
        st.add(Row("SC", site, subj, {"SCEDU": edu, "SCHAND": hand},
                   event="SCR", form="SC", truth={"SCEDU": (edu, None), "SCHAND": (hand, None)},
                   record_id=record_id("SC", subj, "SCR", 1, 1), legacy_event="SCR", date=t["SCR"]))

    # SV, VS, LB per occurred event
    for site, subj in st.subjects:
        s = seeds.stream(f"VS/{subj}")
        t = st.timeline[subj]
        weight0 = _clip(s.gauss(78.0, 14.0), 50.0, 130.0)
        height = dec_text(_clip(s.gauss(170.0, 9.0), 150.0, 195.0), 1)
        for ev in st.occurred[subj]:
            d = t[ev]
            sv = st.add(Row("SV", site, subj, {"SVSTDAT": dmy(d)}, event=ev, form=None,
                            truth={"event_date": (d.isoformat(), None)}, record_id=record_id("SV", subj, ev, 1, 1),
                            legacy_event=ev, date=d))
            sv.form = "(event)"
            if (subj, ev) == REJECTED_VS_FORM:
                sv.reserved = True
            vstim = f"{s.randint(8, 11):02d}:{s.randint(0, 59):02d}"
            st.vs_time[(subj, ev)] = vstim
            sys_ = round(_clip(s.gauss(126.0, 13.0), 100.0, 165.0))
            dia = round(_clip(s.gauss(78.0, 8.0), 60.0, sys_ - 15))
            pulse = round(_clip(s.gauss(72.0, 9.0), 55.0, 100.0))
            temp = dec_text(_clip(s.gauss(36.7, 0.3), 36.0, 37.5), 1)
            weight = dec_text(_clip(weight0 + s.uniform(-1.5, 1.5), 45.0, 140.0), 1)
            vals = {"VSORRES_SYSBP": (str(sys_), "MMHG"), "VSORRES_DIABP": (str(dia), "MMHG"),
                    "VSORRES_PULSE": (str(pulse), "BPM"), "VSORRES_TEMP": (temp, "C"),
                    "VSORRES_WEIGHT": (weight, "KG"), "VSORRES_HEIGHT": (height, "CM")}
            cols = {"VSPERF": "Y", "VSTIM": vstim, "VSPOS": "SIT", "VSTPT": None}
            for short, item in VS_ITEMS:
                v, u = vals[item]
                cols[short] = v
                cols[short + "U"] = VS_UNIT_TEXT[u]
            cols["LSTCHGDT"] = last_change(d, vstim)  # BP-40 (technical)
            truth = {"VSPERF": ("Y", None), "VSTIM": (vstim, None), "VSPOS": ("SIT", None), **vals}
            st.add(Row("VS", site, subj, cols, event=ev, form="VS", truth=truth,
                       record_id=record_id("VS", subj, ev, 1, 1), legacy_event=ev, date=d))
            # central lab: 18 tests
            lbtime = (dt.datetime.combine(d, dt.time(*map(int, vstim.split(":")))) + dt.timedelta(minutes=10))
            hhmm = lbtime.strftime("%H:%M")
            ls = seeds.stream(f"LB/{subj}/{ev}")
            for test in D.CENTRAL_LAB_TESTS:
                x = max(test.mean * 0.2, ls.gauss(test.mean, test.sd))
                val = dec_text(x, test.decimals)
                ind = nrind(val, test.low, test.high)
                cols = {"VISIT": VISIT_TEXT[ev], "LBDTM": sas_datetime(d, hhmm), "LBTESTCD": test.code,
                        "LBORRES": val, "LBORRESU": LBUNIT_LABEL[test.unit], "LBORNRLO": test.low,
                        "LBORNRHI": test.high, "LBNRIND": NRIND_TEXT[ind],
                        "ACCSNUM": f"A{site}{subject_number(subj)}{EVENT_ORDER[ev]:02d}"}
                truth = {"LBSRC": ("CENTRAL", None), "LBDAT": (d.isoformat(), None), "LBTIM": (hhmm, None),
                         "LBTESTCD": (test.code, None), "LBORRES": (val, None), "LBORRESU": (test.unit, None),
                         "LBORNRLO": (test.low, None), "LBORNRHI": (test.high, None), "LBNRIND": (ind, None)}
                r = st.add(Row("LB", site, subj, cols, event=ev, form="LB", truth=truth, legacy_event=ev, date=d))
                if (subj, ev) == REJECTED_VS_FORM:
                    r.reserved = True
        for r in st.rows["VS"]:
            if (r.subject, r.event) == REJECTED_VS_FORM:
                r.reserved = True
    return st


def lbloc_row(st: Study, s, site: str, subj: str, ev: str, d: dt.date, test: tuple, igseq: int,
              legacy_event: str | None = None) -> Row:
    code, unit, low, high, mean, sd, dec = test
    val = dec_text(max(mean * 0.3, s.gauss(mean, sd)), dec)
    ind = nrind(val, low, high)
    cols = {"LBDAT": site_date(d, site), "LBTESTCD": code, "LBORRES": val, "LBORRESU": LBUNIT_LABEL[unit],
            "LBORNRLO": low, "LBORNRHI": high, "LBNRIND": NRIND_TEXT[ind]}
    truth = {"LBSRC": ("LOCAL", None), "LBDAT": (d.isoformat(), None), "LBTESTCD": (code, None),
             "LBORRES": (val, None), "LBORRESU": (unit, None), "LBORNRLO": (low, None), "LBORNRHI": (high, None),
             "LBNRIND": (ind, None)}
    lev = legacy_event or ev
    return Row("LBLOC", site, subj, cols, event=ev, form="LB", truth=truth,
               record_id=record_id("LBLOC", subj, lev, 1, igseq), legacy_event=lev, ig_seq=igseq, date=d)


def date_category(d: dt.date) -> str:
    if d.day <= 12 and d.month <= 12:
        return "same" if d.day == d.month else "ambiguous"
    return "clear"


def build_lbloc(st: Study, seeds: Seeds) -> dict:
    """120 local-lab rows at sites 002 and 003 (docs/25 §4 base study), laid out so that exactly
    14 collection dates are ambiguous (both parts <= 12, day != month) and 3 have day = month
    (BP-17). Returns the visit plan (category -> [(subject, event, n_tests)])."""
    s = seeds.stream("LBLOC/plan")
    visits = {"ambiguous": [], "same": [], "clear": []}
    for site, subj in st.subjects:
        if site not in ("002", "003") or subj in COLLISION_SUBJECTS:
            continue
        for ev in st.occurred[subj]:
            if (subj, ev) == REJECTED_VS_FORM:
                continue
            visits[date_category(st.timeline[subj][ev])].append((subj, ev))
    plan = {"ambiguous": [4, 4, 3, 3], "same": [3], "clear": [4] * 25 + [3]}
    chosen: dict[str, list[tuple[str, str, int]]] = {}
    # the cascade subject (BP-11) gets two clear visits and no defect
    casc = [v for v in visits["clear"] if v[0] == CASCADE_SUBJECT]
    casc_pick = s.sample(casc, 2)
    for cat, ks in plan.items():
        pool = [v for v in visits[cat] if v[0] != CASCADE_SUBJECT]
        need = len(ks) - (2 if cat == "clear" else 0)
        if len(pool) < need:
            raise RuntimeError(f"LBLOC plan: only {len(pool)} {cat} visits")
        picked = s.sample(pool, need) + (casc_pick if cat == "clear" else [])
        picked = sorted(picked, key=lambda v: (v[0], EVENT_ORDER[v[1]]))
        chosen[cat] = [(subj, ev, k) for (subj, ev), k in zip(picked, ks if cat != "clear" else
                                                               _clear_ks(picked, ks))]
    for cat in ("ambiguous", "same", "clear"):
        for subj, ev, k in chosen[cat]:
            site = st.site_of[subj]
            d = st.timeline[subj][ev]
            vs = seeds.stream(f"LBLOC/{subj}/{ev}")
            tests = sorted(vs.sample(LOCAL_TESTS, k), key=lambda t: DESIGN_TEST_ORDER[t[0]])
            for i, test in enumerate(tests, start=1):
                r = st.add(lbloc_row(st, vs, site, subj, ev, d, test, i))
                r.date_category = cat
    assert len(st.rows["LBLOC"]) == 120, len(st.rows["LBLOC"])
    return chosen


def _clear_ks(picked, ks):
    # the cascade subject's two visits take the last two sizes (4 and 3); order follows ``picked``
    out = []
    casc_sizes = [4, 3]
    other = [4] * 24
    for subj, _ in picked:
        out.append(casc_sizes.pop(0) if subj == CASCADE_SUBJECT else other.pop(0))
    return out


def allocate(total: int, n: int, s, lo: int, hi: int) -> list[int]:
    """n counts in [lo, hi] that sum to ``total`` (deterministic)."""
    counts = [s.randint(lo, hi) for _ in range(n)]
    i = 0
    while sum(counts) != total:
        j = i % n
        if sum(counts) < total and counts[j] < hi:
            counts[j] += 1
        elif sum(counts) > total and counts[j] > lo:
            counts[j] -= 1
        i += 1
    return counts


def build_logs(st: Study, seeds: Seeds) -> None:
    """AE (150) and CM (200) log rows."""
    subs = [s for _, s in st.subjects]
    ae_n = allocate(150, len(subs), seeds.stream("AE/alloc"), 1, 6)
    cm_n = allocate(200, len(subs), seeds.stream("CM/alloc"), 1, 7)
    for subj, n_ae, n_cm in zip(subs, ae_n, cm_n):
        site = st.site_of[subj]
        t = st.timeline[subj]
        s = seeds.stream(f"AE/{subj}")
        span = (t["EOT"] - t["BL"]).days
        aes = []
        for _ in range(n_ae):
            start = t["BL"] + dt.timedelta(days=s.randint(0, span))
            ongoing = s.chance(0.25)
            end = None if ongoing else start + dt.timedelta(days=s.randint(1, 30))
            ser = "Y" if s.chance(0.06) else "N"
            aes.append({
                "AETERM": s.choice(AE_TERMS), "start": start, "end": end, "ongoing": ongoing,
                "AESEV": s.weighted_choice(["MILD", "MOD", "SEV"], [60, 30, 10]), "AESER": ser,
                "AEREL": s.weighted_choice(["NONE", "REM", "POSS", "PROB", "DEF"], [35, 25, 25, 10, 5]),
                "AEACN": s.weighted_choice(["DNC", "RED", "INT", "WD"], [80, 8, 8, 4]),
                "AEOUT": "NREC" if ongoing else s.weighted_choice(["REC", "RECSEQ"], [92, 8]),
            })
        aes.sort(key=lambda a: (a["start"], a["AETERM"]))
        cs = seeds.stream(f"AE/contrt/{subj}")
        contrt = ["Y" if cs.chance(0.35) else "N" for _ in aes]
        for seq, a in enumerate(aes, start=1):
            flags = {f: None for f in ("AESDTH", "AESHOSP", "AESLIFE", "AESDISAB", "AESCONG", "AESMIE")}
            if a["AESER"] == "Y":
                flags = {f: "N" for f in flags}
                flags["AESHOSP"] = "Y"
            cols = {"AETERM": a["AETERM"], "AETERM2": None, "AESTDAT": dmy(a["start"]),
                    "AEENDAT": dmy(a["end"]) if a["end"] else None, "AEONGO": "Y" if a["ongoing"] else "N",
                    "AESEV": a["AESEV"], "AESER": a["AESER"], **flags, "AEREL": a["AEREL"], "AEACN": a["AEACN"],
                    "AEOUT": a["AEOUT"], "AESPID": str(seq),
                    "AESERDEC": NY_DECODE[a["AESER"]],        # BP-39 (redundant: decode of AESER)
                    "AECONTRT": contrt[seq - 1]}              # BP-41 (clinical, new item approved)
            truth = {"AETERM": (a["AETERM"], None), "AESTDAT": (a["start"].isoformat(), None),
                     "AEENDAT": (a["end"].isoformat(), None) if a["end"] else None,
                     "AEONGO": ("true" if a["ongoing"] else "false", None), "AESEV": (a["AESEV"], None),
                     "AESER": (a["AESER"], None),
                     **{f: (("true" if v == "Y" else "false"), None) for f, v in flags.items() if v is not None},
                     "AEREL": (a["AEREL"], None), "AEACN": (a["AEACN"], None), "AEOUT": (a["AEOUT"], None),
                     "AESPID": (str(seq), None)}
            truth["AECONTRT"] = (contrt[seq - 1], None)  # BP-41: item AECONTRT added by DC-B_poor-01
            truth = {k: v for k, v in truth.items() if v is not None}
            st.add(Row("AE", site, subj, cols, event="LOGS", form="AE", truth=truth,
                       record_id=record_id("AE", subj, "LOGS", seq, 1), legacy_event=None, form_seq=seq,
                       date=a["start"]))

        s = seeds.stream(f"CM/{subj}")
        cms = []
        for _ in range(n_cm):
            drug = s.choice(CM_DRUGS)
            prior = s.chance(0.4)
            if prior:
                start = t["RFIC"] - dt.timedelta(days=s.randint(60, 3000))
                end, ongoing = None, True
            else:
                start = t["BL"] + dt.timedelta(days=s.randint(0, (t["EOT"] - t["BL"]).days))
                ongoing = s.chance(0.3)
                end = None if ongoing else start + dt.timedelta(days=s.randint(3, 60))
            cms.append({"drug": drug, "start": start, "end": end, "ongoing": ongoing, "prior": prior})
        cms.sort(key=lambda c: (c["start"], c["drug"][0]))
        for seq, c in enumerate(cms, start=1):
            name, dose, unit, freq, route, indc = c["drug"]
            cols = {"CMTRT": name, "CMINDC": indc, "CMDOSE": dose, "CMDOSU": unit, "CMDOSFRQ": freq,
                    "CMROUTE": route, "CMSTDAT": dmy(c["start"]), "CMENDAT": dmy(c["end"]) if c["end"] else None,
                    "CMONGO": "Y" if c["ongoing"] else "N", "CMPRIOR": "Y" if c["prior"] else "N",
                    "CMDOSTXT": None}                         # BP-38 (never used: empty on every row)
            truth = {"CMTRT": (name, None), "CMINDC": (indc, None), "CMDOSE": (dose, None), "CMDOSU": (unit, None),
                     "CMDOSFRQ": (freq, None), "CMROUTE": (route, None), "CMSTDAT": (c["start"].isoformat(), None),
                     "CMONGO": ("true" if c["ongoing"] else "false", None),
                     "CMPRIOR": ("true" if c["prior"] else "false", None)}
            if c["end"]:
                truth["CMENDAT"] = (c["end"].isoformat(), None)
            st.add(Row("CM", site, subj, cols, event="LOGS", form="CM", truth=truth,
                       record_id=record_id("CM", subj, "LOGS", seq, 1), legacy_event=None, form_seq=seq,
                       date=c["start"] if not c["prior"] else t["SCR"]))
    assert len(st.rows["AE"]) == 150 and len(st.rows["CM"]) == 200
