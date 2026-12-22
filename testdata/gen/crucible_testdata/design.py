"""The XP-301 study design (V_vault, docs/25 §2) as data, and the ``cde.json`` builder.

Every set maps onto this design; it **never** gains an item, form, codelist value or unit to fit a
source (H-226). Other generators import the constants below (schedule, forms, items, codelists,
sites, lab tests) instead of re-typing them.

CT notes: codes are the design's own; CT gives labels and submission values (§2.4). CT codelist
codes and submission values are verified against the pinned release (``gen/ct.lock.json``) by
``ct.resolve``, which fills the NCI concept codes and fails on any value the release does not hold.
Where docs/25 §2.4 differs from the pinned release, the release wins here and the difference is listed
in ``gen/ct.lock.json`` → ``verification``.
"""

from __future__ import annotations

from dataclasses import dataclass

STUDY = "XP-301"
CASEBOOK_VERSION = "1"
STUDY_LABEL = "Synthetic phase III study (test data)"

# --------------------------------------------------------------------------------------------
# schedule (§2.2)
# --------------------------------------------------------------------------------------------
# (event group = event, label, repeating, has_date, window, forms)
# window = (anchor, target_day, minus, plus) or None; anchor "BL" = study day 1, "EOT" = EOT date.
SCHEDULE = [
    ("SCR", "Screening", False, True, ("BL", -1, 27, 0), ("DM", "VS", "LB")),
    ("BL", "Baseline", False, True, ("BL", 1, 0, 0), ("VS", "LB")),
    ("WK02", "Week 2", False, True, ("BL", 15, 3, 3), ("VS", "LB")),
    ("WK04", "Week 4", False, True, ("BL", 29, 3, 3), ("VS", "LB")),
    ("WK08", "Week 8", False, True, ("BL", 57, 5, 5), ("VS", "LB")),
    ("WK12", "Week 12", False, True, ("BL", 85, 5, 5), ("VS", "LB")),
    ("WK16", "Week 16", False, True, ("BL", 113, 7, 7), ("VS", "LB")),
    ("WK20", "Week 20", False, True, ("BL", 141, 7, 7), ("VS", "LB")),
    ("WK24", "Week 24", False, True, ("BL", 169, 7, 7), ("VS", "LB")),
    ("EOT", "End of Treatment", False, True, ("BL", 183, 182, 0), ("VS", "LB", "DS")),
    ("FU", "Follow-up", False, True, ("EOT", 28, 7, 7), ("VS", "LB")),
    ("LOGS", "Logs", False, False, None, ("AE", "CM", "EX", "MH")),
    ("UNS", "Unscheduled", True, True, None, ("VS", "LB")),
]
SCHEDULED_EVENTS = [s[0] for s in SCHEDULE[:11]]

# --------------------------------------------------------------------------------------------
# forms and items (§2.3)
# --------------------------------------------------------------------------------------------


@dataclass(frozen=True)
class ItemDef:
    name: str
    label: str
    type: str  # text integer float unit date time checkbox codelist
    length: int | None = None
    precision: int | None = None
    codelist: str | None = None
    unit_codelist: str | None = None
    allow_unknown: tuple = ()
    required: bool = False
    derived_by: str | None = None


def _t(n, l, length, req=False):
    return ItemDef(n, l, "text", length=length, required=req)


def _i(n, l, length, req=False):
    return ItemDef(n, l, "integer", length=length, required=req)


def _f(n, l, length, prec, req=False, derived=None):
    return ItemDef(n, l, "float", length=length, precision=prec, required=req, derived_by=derived)


def _u(n, l, length, prec, ucl, req=False):
    return ItemDef(n, l, "unit", length=length, precision=prec, unit_codelist=ucl, required=req)


def _d(n, l, req=False, unknown=False):
    return ItemDef(n, l, "date", allow_unknown=("day", "month") if unknown else (), required=req)


def _tm(n, l, req=False):
    return ItemDef(n, l, "time", required=req)


def _cb(n, l, req=False):
    return ItemDef(n, l, "checkbox", required=req)


def _c(n, l, cl, req=False):
    return ItemDef(n, l, "codelist", codelist=cl, required=req)


# (form, label, form repeating, item group repeating, items)
FORMS = [
    ("DM", "Demographics", False, False, [
        _d("RFICDAT", "Informed consent date", req=True),
        _d("BRTHDAT", "Birth date", unknown=True),
        _i("AGE", "Age", 3, req=True),
        _c("AGEU", "Age unit", "AGEU", req=True),
        _c("SEX", "Sex", "SEX", req=True),
        _c("RACE", "Race", "RACE", req=True),
        _c("ETHNIC", "Ethnicity", "ETHNIC"),
        _c("COUNTRY", "Country", "COUNTRY", req=True),
        _c("ARMCD", "Planned arm code", "ARMCD"),
    ]),
    ("VS", "Vital Signs", False, True, [
        _c("VSPERF", "Vital signs performed", "NY", req=True),
        _tm("VSTIM", "Time of measurements"),
        _c("VSPOS", "Position", "VSPOS"),
        _c("VSTPT", "Planned time point", "VSTPT"),
        _u("VSORRES_SYSBP", "Systolic blood pressure", 3, 0, "UNIT_BP"),
        _u("VSORRES_DIABP", "Diastolic blood pressure", 3, 0, "UNIT_BP"),
        _u("VSORRES_PULSE", "Pulse rate", 3, 0, "UNIT_PULSE"),
        _u("VSORRES_TEMP", "Temperature", 4, 1, "UNIT_TEMP"),
        _u("VSORRES_WEIGHT", "Weight", 4, 1, "UNIT_WEIGHT"),
        _u("VSORRES_HEIGHT", "Height", 4, 1, "UNIT_HEIGHT"),
        _f("VSORRES_BMI", "BMI", 4, 1, derived="R02"),
    ]),
    ("LB", "Laboratory", False, True, [
        _c("LBSRC", "Laboratory source", "LBSRC", req=True),
        _d("LBDAT", "Collection date", req=True),
        _tm("LBTIM", "Collection time"),
        _c("LBCAT", "Category", "LBCAT"),
        _c("LBTESTCD", "Test code", "LBTESTCD", req=True),
        _t("LBORRES", "Result", 20),
        _c("LBORRESU", "Unit", "LBUNIT"),
        _t("LBORNRLO", "Normal range lower limit", 20),
        _t("LBORNRHI", "Normal range upper limit", 20),
        _c("LBNRIND", "Reference range indicator", "NRIND"),
        _c("LBCLSIG", "Clinically significant", "NY"),
        _c("LBSTAT", "Completion status", "ND"),
        _t("LBREASND", "Reason not done", 200),
    ]),
    ("AE", "Adverse Events", True, False, [
        _t("AETERM", "Adverse event term", 200, req=True),
        _d("AESTDAT", "Start date", req=True, unknown=True),
        _d("AEENDAT", "End date", unknown=True),
        _cb("AEONGO", "Ongoing"),
        _c("AESEV", "Severity", "AESEV"),
        _c("AESER", "Serious", "NY", req=True),
        _cb("AESDTH", "Results in death"),
        _cb("AESHOSP", "Requires or prolongs hospitalization"),
        _cb("AESLIFE", "Life threatening"),
        _cb("AESDISAB", "Persistent or significant disability"),
        _cb("AESCONG", "Congenital anomaly or birth defect"),
        _cb("AESMIE", "Other medically important event"),
        _c("AEREL", "Relationship to study treatment", "AEREL"),
        _c("AEACN", "Action taken with study treatment", "ACN"),
        _c("AEOUT", "Outcome", "OUT"),
        _i("AESPID", "Sponsor-defined identifier", 4),
    ]),
    ("CM", "Concomitant Medications", True, False, [
        _t("CMTRT", "Medication name", 200, req=True),
        _t("CMINDC", "Indication", 200),
        _f("CMDOSE", "Dose", 8, 3),
        _c("CMDOSU", "Dose unit", "CMDOSU"),
        _c("CMDOSFRQ", "Frequency", "FREQ"),
        _c("CMROUTE", "Route", "ROUTE"),
        _d("CMSTDAT", "Start date", unknown=True),
        _d("CMENDAT", "End date", unknown=True),
        _cb("CMONGO", "Ongoing"),
        _cb("CMPRIOR", "Taken before the study"),
    ]),
    ("EX", "Exposure", True, False, [
        _c("EXTRT", "Study treatment", "EXTRT", req=True),
        _f("EXDOSE", "Dose", 6, 1),
        _c("EXDOSU", "Dose unit", "EXDOSU"),
        _c("EXDOSFRM", "Dose form", "FRM"),
        _c("EXDOSFRQ", "Frequency", "FREQ"),
        _c("EXROUTE", "Route", "ROUTE"),
        _d("EXSTDAT", "Start date", req=True),
        _d("EXENDAT", "End date"),
    ]),
    ("MH", "Medical History", True, False, [
        _t("MHTERM", "Medical history term", 200, req=True),
        _c("MHCAT", "Category", "MHCAT"),
        _d("MHSTDAT", "Start date", unknown=True),
        _cb("MHONGO", "Ongoing"),
    ]),
    ("DS", "Disposition", False, True, [
        _c("DSCAT", "Category", "DSCAT", req=True),
        _c("DSDECOD", "Disposition event", "DSDECOD", req=True),
        _t("DSTERM", "Reported term", 200),
        _d("DSSTDAT", "Disposition date", req=True),
    ]),
]
FORM_NAMES = [f[0] for f in FORMS]


def items_of(form: str) -> list[ItemDef]:
    for f in FORMS:
        if f[0] == form:
            return f[4]
    raise KeyError(form)


def item_def(form: str, item: str) -> ItemDef:
    for it in items_of(form):
        if it.name == item:
            return it
    raise KeyError(f"{form}.{item}")


# --------------------------------------------------------------------------------------------
# codelists (§2.4)
# --------------------------------------------------------------------------------------------
# entry = (code, label, ct_submission_value or None for sponsor entries)
CT = "cdisc_ct"
SPONSOR = "sponsor"
ISO = "iso_3166_1_alpha3"

LBTESTCD_ENTRIES = [
    ("ALB", "Albumin"), ("ALP", "Alkaline Phosphatase"), ("ALT", "Alanine Aminotransferase"),
    ("ANISO", "Anisocytes"), ("AST", "Aspartate Aminotransferase"), ("BASO", "Basophils"),
    ("BILI", "Bilirubin"), ("BUN", "Blood Urea Nitrogen"), ("CA", "Calcium"), ("CHOL", "Cholesterol"),
    ("CK", "Creatine Kinase"), ("CL", "Chloride"), ("COLOR", "Color"), ("CREAT", "Creatinine"),
    ("EOS", "Eosinophils"), ("GGT", "Gamma Glutamyl Transferase"), ("GLUC", "Glucose"),
    ("HBA1C", "Hemoglobin A1C"), ("HCT", "Hematocrit"), ("HGB", "Hemoglobin"), ("K", "Potassium"),
    ("KETONES", "Ketones"), ("LYM", "Lymphocytes"), ("MACROCY", "Macrocytes"),
    ("MCH", "Ery. Mean Corpuscular Hemoglobin"), ("MCHC", "Ery. Mean Corpuscular HGB Concentration"),
    ("MCV", "Ery. Mean Corpuscular Volume"), ("MICROCY", "Microcytes"), ("MONO", "Monocytes"),
    ("PH", "pH"), ("PHOS", "Phosphate"), ("PLAT", "Platelets"), ("POIKILO", "Poikilocytes"),
    ("POLYCHR", "Polychromasia"), ("PROT", "Protein"), ("RBC", "Erythrocytes"), ("SODIUM", "Sodium"),
    ("SPGRAV", "Specific Gravity"), ("TSH", "Thyrotropin"), ("URATE", "Urate"), ("UROBIL", "Urobilinogen"),
    ("VITB12", "Vitamin B12"), ("WBC", "Leukocytes"),
]

# FREQ: the 18 non-empty CMDOSFRQ values of the pilot, verified against the pilot data (A_control) and
# the pinned CT release: (pilot value = label, CT submission value or None for a sponsor entry).
FREQ_PILOT_VALUES = [
    ("BID", "BID"), ("EVERY MORNING", "QAM"), ("EVERY NIGHT", "QN"), ("ONCE", "ONCE"), ("OTHER", None),
    ("PRN", "PRN"), ("Q3H", "Q3H"), ("Q4H", "Q4H"), ("Q4S", None), ("Q6H", "Q6H"), ("QD", "QD"),
    ("QID", "QID"), ("QM", "QM"), ("QOD", "QOD"), ("QS", None), ("TID", "TID"), ("TIS", None),
    ("TWICE", "TWICE"),
]
_FREQ_SPECIAL = {"EVERY MORNING": "QAM", "EVERY NIGHT": "QPM", "OTHER": "OTH"}


def freq_code(value: str) -> str:
    return _FREQ_SPECIAL.get(value, value.replace(" ", "")[:12])


# CMDOSU: (code, label = the pilot's value, CT submission value), verified against the pilot data and
# the pinned CT release (the pilot writes IN and "% (v/v)"; CT has "in" and "%(v/v)").
CMDOSU_ENTRIES = [
    ("MG", "mg", "mg"), ("TAB", "TABLET", "TABLET"), ("IU", "IU", "IU"), ("PCT", "%", "%"), ("GTT", "gtt", "gtt"),
    ("VIAL", "VIAL", "VIAL"), ("CAP", "CAPSULE", "CAPSULE"), ("TBSP", "Tbsp", "Tbsp"), ("TSP", "tsp", "tsp"),
    ("PUFF", "PUFF", "PUFF"), ("UG", "ug", "ug"), ("CM", "cm", "cm"), ("G", "g", "g"), ("IN", "IN", "in"),
    ("SPRAY", "SPRAY", "SPRAY"), ("ML", "mL", "mL"), ("MEQ", "mEq", "mEq"), ("PCTVV", "% (v/v)", "%(v/v)"),
    ("OZ", "oz", "oz"), ("NG", "ng", "ng"),
]

ROUTE_ENTRIES = [
    ("ORAL", "ORAL"), ("TOPICAL", "TOPICAL"), ("OPHTHALMIC", "OPHTHALMIC"), ("INHAL", "RESPIRATORY (INHALATION)"),
    ("IM", "INTRAMUSCULAR"), ("TD", "TRANSDERMAL"), ("SC", "SUBCUTANEOUS"), ("NASAL", "NASAL"),
    ("VAGINAL", "VAGINAL"), ("SL", "SUBLINGUAL"), ("IV", "INTRAVENOUS"), ("OTIC", "AURICULAR (OTIC)"),
    ("RECTAL", "RECTAL"),
]

LBUNIT_ENTRIES = [
    ("G_DL", "g/dL"), ("U_L", "U/L"), ("MG_DL", "mg/dL"), ("MEQ_L", "mEq/L"), ("PCT", "%"), ("E3_UL", "10^3/uL"),
    ("E6_UL", "10^6/uL"), ("PG", "pg"), ("FL", "fL"), ("PG_ML", "pg/mL"), ("UIU_ML", "uIU/mL"),
]
# labels that are CT synonyms, not submission values, in the pinned release: label -> submission value
LBUNIT_CT_SUBMISSION = {"10^3/uL": "10^9/L", "10^6/uL": "10^12/L", "pg/mL": "ng/L", "uIU/mL": "mIU/L"}
# LBTESTCD codes whose CT submission value differs in the pinned release (BUN is UREAN, "Urea Nitrogen")
LBTESTCD_CT_SUBMISSION = {"BUN": "UREAN"}

# name -> (source kind, CT codelist code or None, entries)
CODELISTS: list[tuple[str, str, str | None, list[tuple[str, str, str | None]]]] = [
    ("AGEU", CT, "C66781", [("YEARS", "Years", "YEARS")]),
    ("SEX", CT, "C66731", [("M", "Male", "M"), ("F", "Female", "F"), ("U", "Unknown", "U")]),
    ("RACE", CT, "C128689", [
        ("AIAN", "American Indian or Alaska Native", "AMERICAN INDIAN OR ALASKA NATIVE"),
        ("ASIAN", "Asian", "ASIAN"),
        ("BLACK", "Black or African American", "BLACK OR AFRICAN AMERICAN"),
        ("NHPI", "Native Hawaiian or Other Pacific Islander", "NATIVE HAWAIIAN OR PACIFIC ISLANDER"),
        ("WHITE", "White", "WHITE"), ("NOTREP", "Not Reported", "NOT REPORTED"), ("UNK", "Unknown", "UNKNOWN"),
    ]),
    ("ETHNIC", CT, "C128690", [
        ("HISP", "Hispanic or Latino", "HISPANIC OR LATINO"),
        ("NOTHISP", "Not Hispanic or Latino", "NOT HISPANIC OR LATINO"),
        ("NOTREP", "Not Reported", "NOT REPORTED"), ("UNK", "Unknown", "UNKNOWN"),
    ]),
    ("COUNTRY", ISO, None, [
        ("USA", "United States of America", None), ("CAN", "Canada", None),
        ("GBR", "United Kingdom of Great Britain and Northern Ireland", None), ("DEU", "Germany", None),
        ("ESP", "Spain", None), ("POL", "Poland", None),
    ]),
    ("ARMCD", SPONSOR, None, [
        ("PBO", "Placebo", None), ("XANL", "Xanomeline Low Dose", None), ("XANH", "Xanomeline High Dose", None),
        ("SCRNFAIL", "Screen Failure", None),
    ]),
    ("NY", CT, "C66742", [("Y", "Yes", "Y"), ("N", "No", "N")]),
    ("VSPOS", CT, "C71148", [("SUP", "Supine", "SUPINE"), ("STD", "Standing", "STANDING"),
                             ("SIT", "Sitting", "SITTING")]),
    ("VSTPT", SPONSOR, None, [("SUP5", "After lying down for 5 minutes", None),
                              ("STD1", "After standing for 1 minute", None),
                              ("STD3", "After standing for 3 minutes", None)]),
    ("LBSRC", SPONSOR, None, [("CENTRAL", "Central laboratory", None), ("LOCAL", "Local laboratory", None)]),
    ("LBCAT", SPONSOR, None, [("CHEM", "Chemistry", None), ("HEMA", "Hematology", None),
                              ("URIN", "Urinalysis", None), ("OTHER", "Other", None)]),
    ("LBTESTCD", CT, "C65047", [(c, l, LBTESTCD_CT_SUBMISSION.get(c, c)) for c, l in LBTESTCD_ENTRIES]),
    ("LBUNIT", CT, "C71620", [(c, l, LBUNIT_CT_SUBMISSION.get(l, l)) for c, l in LBUNIT_ENTRIES]),
    ("NRIND", CT, "C78736", [("N", "Normal", "NORMAL"), ("L", "Low", "LOW"), ("H", "High", "HIGH"),
                             ("ABN", "Abnormal", "ABNORMAL")]),
    ("ND", CT, "C66789", [("ND", "Not done", "NOT DONE")]),
    ("AESEV", CT, "C66769", [("MILD", "Mild", "MILD"), ("MOD", "Moderate", "MODERATE"),
                             ("SEV", "Severe", "SEVERE")]),
    ("AEREL", SPONSOR, None, [("NONE", "Not related", None), ("REM", "Remote", None), ("POSS", "Possible", None),
                              ("PROB", "Probable", None), ("DEF", "Definite", None)]),
    ("ACN", CT, "C66767", [
        ("DNC", "Dose not changed", "DOSE NOT CHANGED"), ("RED", "Dose reduced", "DOSE REDUCED"),
        ("INT", "Drug interrupted", "DRUG INTERRUPTED"), ("WD", "Drug withdrawn", "DRUG WITHDRAWN"),
        ("NA", "Not applicable", "NOT APPLICABLE"), ("UNK", "Unknown", "UNKNOWN"),
    ]),
    ("OUT", CT, "C66768", [
        ("REC", "Recovered/resolved", "RECOVERED/RESOLVED"), ("RECG", "Recovering/resolving", "RECOVERING/RESOLVING"),
        ("NREC", "Not recovered/not resolved", "NOT RECOVERED/NOT RESOLVED"),
        ("RECSEQ", "Recovered/resolved with sequelae", "RECOVERED/RESOLVED WITH SEQUELAE"),
        ("FATAL", "Fatal", "FATAL"), ("UNK", "Unknown", "UNKNOWN"),
    ]),
    ("CMDOSU", CT, "C71620", [(c, l, sv) for c, l, sv in CMDOSU_ENTRIES]),
    ("FREQ", CT, "C71113", [(freq_code(v), v, sv) for v, sv in FREQ_PILOT_VALUES]),
    ("ROUTE", CT, "C66729", [(c, l, l) for c, l in ROUTE_ENTRIES]),
    ("EXTRT", SPONSOR, None, [("XAN", "Xanomeline", None), ("PBO", "Placebo", None)]),
    ("EXDOSU", CT, "C71620", [("MG", "mg", "mg")]),
    ("FRM", CT, "C66726", [("PATCH", "Patch", "PATCH"), ("TABLET", "Tablet", "TABLET"),
                           ("CAPSULE", "Capsule", "CAPSULE")]),
    ("MHCAT", SPONSOR, None, [("PRIM", "Primary diagnosis", None),
                              ("SIGPRE", "Significant pre-existing condition", None),
                              ("HIST", "Historical diagnosis", None)]),
    ("DSCAT", CT, "C74558", [("DISP", "Disposition event", "DISPOSITION EVENT"),
                             ("MILE", "Protocol milestone", "PROTOCOL MILESTONE"),
                             ("OTHER", "Other event", "OTHER EVENT")]),
    ("DSDECOD", CT, "C66727", [
        ("COMP", "Completed", "COMPLETED"), ("AE", "Adverse event", "ADVERSE EVENT"),
        ("SF", "Screen failure", "SCREEN FAILURE"), ("WBS", "Withdrawal by subject", "WITHDRAWAL BY SUBJECT"),
        ("STS", "Study terminated by sponsor", "STUDY TERMINATED BY SPONSOR"),
        ("PV", "Protocol violation", "PROTOCOL VIOLATION"), ("LOE", "Lack of efficacy", "LACK OF EFFICACY"),
        ("DEATH", "Death", "DEATH"), ("PD", "Physician decision", "PHYSICIAN DECISION"),
        ("LTFU", "Lost to follow-up", "LOST TO FOLLOW-UP"),
        ("FLV", "Final lab visit", None), ("FRV", "Final retrieval visit", None),
    ]),
    ("DNOREASON", SPONSOR, None, [("MISSED", "Subject missed the visit", None),
                                  ("DISC", "Subject discontinued", None), ("OTH", "Other", None)]),
]

# §2.5 (name, [(code, label)], default)
UNIT_CODELISTS = [
    ("UNIT_BP", [("MMHG", "mmHg")], "MMHG"),
    ("UNIT_PULSE", [("BPM", "beats/min")], "BPM"),
    ("UNIT_TEMP", [("C", "°C"), ("F", "°F")], None),
    ("UNIT_WEIGHT", [("KG", "kg")], "KG"),
    ("UNIT_HEIGHT", [("CM", "cm")], "CM"),
]


def codelist_codes(name: str) -> list[str]:
    for n, _, _, entries in CODELISTS:
        if n == name:
            return [e[0] for e in entries]
    raise KeyError(name)


def codelist_label(name: str, code: str) -> str:
    for n, _, _, entries in CODELISTS:
        if n == name:
            for e in entries:
                if e[0] == code:
                    return e[1]
    raise KeyError(f"{name}.{code}")


# --------------------------------------------------------------------------------------------
# rules (§2.6)
# --------------------------------------------------------------------------------------------
RULES = [
    {"id": "R01", "kind": "derivation", "target": {"form": "DM", "item_group": "DM", "item": "AGE"},
     "function": "age_years", "params": {"from": "BRTHDAT", "to": "RFICDAT", "complete_dates_only": True},
     "message": None},
    {"id": "R02", "kind": "derivation", "target": {"form": "VS", "item_group": "VS", "item": "VSORRES_BMI"},
     "function": "bmi", "params": {"weight": "VSORRES_WEIGHT", "height": "VSORRES_HEIGHT", "scale": 1,
                                   "rounding": "HALF_UP"},
     "message": None},
    {"id": "R03", "kind": "edit_check", "target": {"form": "VS", "item_group": "VS", "item": "VSORRES_SYSBP"},
     "function": "gt", "params": {"left": "VSORRES_SYSBP", "right": "VSORRES_DIABP"},
     "message": "SYSBP must be greater than DIABP"},
    {"id": "R04", "kind": "edit_check", "target": {"form": "AE", "item_group": "AE", "item": "AEENDAT"},
     "function": "date_ge", "params": {"left": "AEENDAT", "right": "AESTDAT", "complete_dates_only": True},
     "message": "AE end date must be on or after the AE start date"},
    {"id": "R05", "kind": "edit_check", "target": {"form": "VS", "item_group": "VS", "item": "VSORRES_TEMP"},
     "function": "range_by_unit",
     "params": {"item": "VSORRES_TEMP", "ranges": {"C": ["35.0", "42.0"], "F": ["95.0", "107.6"]}},
     "message": "Temperature outside the plausible range for its unit"},
    {"id": "R06", "kind": "edit_check", "target": {"form": "DS", "item_group": "DS", "item": "DSSTDAT"},
     "function": "date_ge", "params": {"left": "DSSTDAT", "right": "DM.RFICDAT", "complete_dates_only": True},
     "message": "Disposition date must be on or after the informed consent date"},
]

# --------------------------------------------------------------------------------------------
# sites (§2.7): 48 sites; USA 16, CAN 4, GBR 6, DEU 8, ESP 8, POL 6
# --------------------------------------------------------------------------------------------
_SITE_COUNTRIES = (["USA", "ESP", "USA", "DEU"] + ["USA"] * 14 + ["CAN"] * 4 + ["GBR"] * 6 + ["DEU"] * 7
                   + ["ESP"] * 7 + ["POL"] * 6)
_TZ = {
    "USA": ["America/New_York", "America/Chicago", "America/Denver", "America/Los_Angeles"],
    "CAN": ["America/Toronto", "America/Vancouver"],
    "GBR": ["Europe/London"], "DEU": ["Europe/Berlin"], "ESP": ["Europe/Madrid"], "POL": ["Europe/Warsaw"],
}
FAKER_LOCALE = {"USA": "en_US", "CAN": "en_CA", "GBR": "en_GB", "DEU": "de_DE", "ESP": "es_ES", "POL": "pl_PL"}


def site_plan() -> list[tuple[str, str, str]]:
    """[(site, country, tz)] for the 48 XP-301 sites, fixed by design (no randomness)."""
    out, seen = [], {}
    for i, c in enumerate(_SITE_COUNTRIES, start=1):
        k = seen.get(c, 0)
        seen[c] = k + 1
        out.append((f"{i:03d}", c, _TZ[c][k % len(_TZ[c])]))
    return out


# --------------------------------------------------------------------------------------------
# generation parameters shared by the generators (not part of the design contract)
# --------------------------------------------------------------------------------------------
@dataclass(frozen=True)
class LabTest:
    code: str
    category: str  # LBCAT code
    unit: str      # LBUNIT code
    low: str       # normal range, decimal text
    high: str
    mean: float
    sd: float
    decimals: int


# The 18 central-lab tests of XP-301 (docs/25 §5.1), in LBTESTCD design order.
CENTRAL_LAB_TESTS = [
    LabTest("ALB", "CHEM", "G_DL", "3.5", "5.5", 4.2, 0.35, 1),
    LabTest("ALP", "CHEM", "U_L", "40", "130", 75, 20, 0),
    LabTest("ALT", "CHEM", "U_L", "7", "56", 22, 9, 0),
    LabTest("AST", "CHEM", "U_L", "10", "40", 23, 7, 0),
    LabTest("BILI", "CHEM", "MG_DL", "0.1", "1.2", 0.6, 0.25, 1),
    LabTest("BUN", "CHEM", "MG_DL", "7", "20", 15, 4, 0),
    LabTest("CA", "CHEM", "MG_DL", "8.5", "10.5", 9.4, 0.4, 1),
    LabTest("CHOL", "CHEM", "MG_DL", "125", "200", 190, 35, 0),
    LabTest("CREAT", "CHEM", "MG_DL", "0.6", "1.3", 0.95, 0.2, 2),
    LabTest("GLUC", "CHEM", "MG_DL", "70", "99", 95, 15, 0),
    LabTest("HCT", "HEMA", "PCT", "36", "50", 41, 4, 1),
    LabTest("HGB", "HEMA", "G_DL", "12.0", "17.5", 13.8, 1.4, 1),
    LabTest("K", "CHEM", "MEQ_L", "3.5", "5.1", 4.3, 0.4, 1),
    LabTest("PLAT", "HEMA", "E3_UL", "150", "400", 250, 60, 0),
    LabTest("RBC", "HEMA", "E6_UL", "4.20", "5.90", 4.7, 0.45, 2),
    LabTest("SODIUM", "CHEM", "MEQ_L", "135", "145", 140, 2.5, 0),
    LabTest("URATE", "CHEM", "MG_DL", "3.5", "7.2", 5.2, 1.3, 1),
    LabTest("WBC", "HEMA", "E3_UL", "4.5", "11.0", 6.8, 1.8, 1),
]
CENTRAL_LAB_CODES = [t.code for t in CENTRAL_LAB_TESTS]

# vital signs: item -> (mean, sd, decimals, unit code)
VITALS = {
    "VSORRES_SYSBP": (126.0, 13.0, 0, "MMHG"),
    "VSORRES_DIABP": (78.0, 8.0, 0, "MMHG"),
    "VSORRES_PULSE": (72.0, 9.0, 0, "BPM"),
    "VSORRES_TEMP": (36.7, 0.3, 1, "C"),
    "VSORRES_WEIGHT": (78.0, 14.0, 1, "KG"),
    "VSORRES_HEIGHT": (170.0, 9.0, 1, "CM"),
}

# role-based user ids (docs/25 §3.4): no names
def site_users(site: str) -> dict:
    return {"crc1": f"site{site}.crc1", "crc2": f"site{site}.crc2", "pi": f"site{site}.pi"}


DM_REVIEWER = "dm.reviewer1"
CRA_MONITOR = "cra.monitor1"


# --------------------------------------------------------------------------------------------
# cde.json
# --------------------------------------------------------------------------------------------
def _item_json(it: ItemDef) -> dict:
    d: dict = {"name": it.name, "label": it.label, "type": it.type}
    if it.type in ("text", "integer"):
        d["length"] = it.length
    elif it.type == "float":
        d["length"], d["precision"] = it.length, it.precision
    elif it.type == "unit":
        d["length"], d["precision"], d["unit_codelist"] = it.length, it.precision, it.unit_codelist
    elif it.type == "date":
        d["allow_unknown"] = list(it.allow_unknown)
    elif it.type == "codelist":
        d["codelist"] = it.codelist
    d["required"] = it.required
    d["derived_by"] = it.derived_by
    return d


def cde(ct_release: str | None = None, nci_codes: dict | None = None) -> dict:
    """Build ``cde.json`` (CRUCIBLE's CDE-like format, docs/25 §2.8). ``nci_codes`` maps
    ``(codelist, ct_submission_value) -> C-code`` when a pinned CT release is available."""
    nci_codes = nci_codes or {}
    event_groups = []
    for order, (name, label, rep, has_date, window, forms) in enumerate(SCHEDULE, start=1):
        w = None
        if window is not None:
            w = {"anchor": window[0], "target_day": window[1], "minus": window[2], "plus": window[3]}
        event_groups.append({
            "name": name, "label": label, "order": order, "repeating": rep,
            "events": [{"name": name, "label": label, "order": 1, "has_date": has_date, "window": w,
                        "forms": list(forms)}],
        })
    forms = []
    for name, label, frep, igrep, items in FORMS:
        forms.append({"name": name, "label": label, "repeating": frep,
                      "item_groups": [{"name": name, "label": label, "repeating": igrep,
                                       "items": [_item_json(i) for i in items]}]})
    codelists = []
    for name, kind, cl_code, entries in CODELISTS:
        src: dict = {"kind": kind}
        if kind == CT:
            src["codelist_code"] = cl_code
            src["release"] = ct_release
        codelists.append({
            "name": name, "source": src,
            "entries": [{"code": c, "label": l, "ct_submission_value": sv,
                         "nci_code": nci_codes.get((name, sv)) if sv is not None else None, "order": i}
                        for i, (c, l, sv) in enumerate(entries, start=1)],
        })
    unit_codelists = [{"name": n, "units": [{"code": c, "label": l} for c, l in units], "default": d}
                      for n, units, d in UNIT_CODELISTS]
    return {
        "format": "crucible-cde-like",
        "format_version": 1,
        "study": {"name": STUDY, "casebook_version": CASEBOOK_VERSION, "label": STUDY_LABEL},
        "event_groups": event_groups,
        "forms": forms,
        "codelists": codelists,
        "unit_codelists": unit_codelists,
        "rules": [dict(r) for r in RULES],
    }
