"""Constants and the variable -> form table of R_ist (docs/25 §5D).

R_ist is the REAL participant data of the International Stroke Trial (IST-1, version 2 of the dataset, Edinburgh
DataShare doi:10.7488/ds/104, licence ODC-By) in the shape of a Medidata Rave ODM 1.3.2 snapshot export. The
table ``FORMS`` is the single source of truth for where every CSV column goes: the ODM metadata, the
conversion and ``MAPPING.md`` are all generated from it, so no variable is dropped silently.
"""

from __future__ import annotations

SET_NAME = "R_ist"
#: master seed of the synthetic shell (1991 = the year IST-1 started; not in ``seeds.MASTER_SEEDS``, as N_nhanes)
MASTER_SEED = 19911

STUDY_OID = "IST1"
MDV_OID = "MDV.1"
FILE_OID = "ODM.R_IST.IST1"
ODM_NS = "http://www.cdisc.org/ns/odm/v1.3"
MDSOL_NS = "http://www.mdsol.com/ns/odm/metadata"
SOURCE_SYSTEM = "CRUCIBLE-TESTDATA (R_ist, Medidata Rave export shape)"
SIGNATURE_DEF_OID = "SD.PI"
DM_USER = "DM.V2"          # the coordinating-centre data manager who applied the published v2 corrections
SYS_USER = "SYS.DERIVE"    # the derivation job that produced the analysis-only variables
V2_REASON_PREFIX = "IST v2 correction"

#: first-release / corrected CSV facts (checked by the generator on every run)
N_PATIENTS_FULL = 19435
N_HOSPITALS_FULL = 466
N_COLUMNS = 112

#: the committed subset: whole hospitals, one per country, 20..SIZE_MAX patients each, countries taken in seeded
#: order while the running total stays within MAX_PATIENTS
SIZE_MIN = 20
SIZE_MAX = 60
MAX_PATIENTS = 760

Y_N = "YN"
YNC = "YNC"

# (column, ODM DataType, label, conditional, codelist)
#   conditional = True: a missing value is simply not entered (no ItemData); False: the CRF asks for it, so a
#   missing value is ``IsNull="Yes"``.
C = lambda col, dt, label, cond=False, cl=None: (col, dt, label, cond, cl)  # noqa: E731

#: (form OID, event OID, form name, who enters it, [items in CRF order])
FORMS = [
    ("DM", "RAND", "Demographics and site", "crc", [
        C("HOSPNUM", "integer", "Hospital number (IST site)"),
        C("COUNTRY", "text", "Country (abbreviated code)"),
        C("CNTRYNUM", "integer", "Country code"),
        C("SEX", "text", "Sex", cl="SEX"),
        C("AGE", "integer", "Age in years"),
    ]),
    ("RAND", "RAND", "Randomisation: clinical data", "crc", [
        C("RDELAY", "integer", "Delay between stroke and randomisation (hours)"),
        C("RCONSC", "text", "Conscious state (F fully alert, D drowsy, U unconscious)", cl="CONSC"),
        C("RSLEEP", "text", "Symptoms noted on waking", cl=Y_N),
        C("RATRIAL", "text", "Atrial fibrillation (not coded in the pilot phase)", cl=Y_N),
        C("RCT", "text", "CT before randomisation", cl=Y_N),
        C("RVISINF", "text", "Infarct visible on CT", cl=Y_N),
        C("RHEP24", "text", "Heparin within 24 hours before randomisation", cl=Y_N),
        C("RASP3", "text", "Aspirin within 3 days before randomisation", cl=Y_N),
        C("RSBP", "integer", "Systolic blood pressure (mmHg)"),
        C("RDEF1", "text", "Face deficit", cl=YNC),
        C("RDEF2", "text", "Arm/hand deficit", cl=YNC),
        C("RDEF3", "text", "Leg/foot deficit", cl=YNC),
        C("RDEF4", "text", "Dysphasia", cl=YNC),
        C("RDEF5", "text", "Hemianopia", cl=YNC),
        C("RDEF6", "text", "Visuospatial disorder", cl=YNC),
        C("RDEF7", "text", "Brainstem/cerebellar signs", cl=YNC),
        C("RDEF8", "text", "Other deficit", cl=YNC),
        C("STYPE", "text", "Stroke subtype", cl="STYPE"),
    ]),
    ("ALLOC", "RAND", "Randomisation: date and treatment allocation", "crc", [
        C("RDATE", "partialDate", "Date of randomisation (year-month)"),
        C("HOURLOCAL", "integer", "Local time of randomisation, hours (99 = unknown)"),
        C("MINLOCAL", "integer", "Local time of randomisation, minutes (99 = unknown)"),
        C("DAYLOCAL", "integer", "Estimated local day of the week"),
        C("RXASP", "text", "Trial aspirin allocated", cl=Y_N),
        C("RXHEP", "text", "Trial heparin allocated (N none, L low, M medium; H = M in the pilot)", cl="RXHEP"),
    ]),
    ("TRT14", "D14", "Day 14 / discharge: treatment in hospital", "crc", [
        C("DASP14", "text", "Aspirin given for 14 days or until death/discharge", cl=Y_N),
        C("DASPLT", "text", "Discharged on long-term aspirin", cl=Y_N),
        C("DLH14", "text", "Low-dose heparin given for 14 days or until death/discharge", cl=Y_N),
        C("DMH14", "text", "Medium-dose heparin given for 14 days or until death/discharge", cl=Y_N),
        C("DHH14", "text", "Medium-dose heparin (pilot coding; combine with DMH14)", cond=True, cl=Y_N),
        C("ONDRUG", "integer", "Estimated days on trial treatment"),
        C("DSCH", "text", "Non-trial subcutaneous heparin", cl=Y_N),
        C("DIVH", "text", "Non-trial intravenous heparin", cl=Y_N),
        C("DAP", "text", "Non-trial antiplatelet drug", cl=Y_N),
        C("DOAC", "text", "Other anticoagulants", cl=Y_N),
        C("DGORM", "text", "Glycerol or mannitol", cl=Y_N),
        C("DSTER", "text", "Steroids", cl=Y_N),
        C("DCAA", "text", "Calcium antagonists", cl=Y_N),
        C("DHAEMD", "text", "Haemodilution", cl=Y_N),
        C("DCAREND", "text", "Carotid surgery", cl=Y_N),
        C("DTHROMB", "text", "Thrombolysis", cl=Y_N),
    ]),
    ("EVT14", "D14", "Day 14 / discharge: events within 14 days", "crc", [
        C("DMAJNCH", "text", "Major non-cerebral haemorrhage", cl=Y_N),
        C("DMAJNCHD", "integer", "Date of the above (days elapsed from randomisation)", cond=True),
        C("DMAJNCHX", "text", "Comment on the above", cond=True),
        C("DSIDE", "text", "Other side effect", cl=Y_N),
        C("DSIDED", "integer", "Date of the above (days elapsed from randomisation)", cond=True),
        C("DSIDEX", "text", "Comment on the above", cond=True),
        C("DRSISC", "text", "Recurrent ischaemic stroke", cl=Y_N),
        C("DRSISCD", "integer", "Date of the above (days elapsed from randomisation)", cond=True),
        C("DRSH", "text", "Recurrent haemorrhagic stroke", cl=Y_N),
        C("DRSHD", "integer", "Date of the above (days elapsed from randomisation)", cond=True),
        C("DRSUNK", "text", "Recurrent stroke of unknown type", cl=Y_N),
        C("DRSUNKD", "integer", "Date of the above (days elapsed from randomisation)", cond=True),
        C("DPE", "text", "Pulmonary embolism", cl=Y_N),
        C("DPED", "integer", "Date of the above (days elapsed from randomisation)", cond=True),
    ]),
    ("DX14", "D14", "Day 14 / discharge: final diagnosis of the initial event", "crc", [
        C("DDIAGISC", "text", "Ischaemic stroke", cl=Y_N),
        C("DDIAGHA", "text", "Haemorrhagic stroke", cl=Y_N),
        C("DDIAGUN", "text", "Indeterminate stroke", cl=Y_N),
        C("DNOSTRK", "text", "Not a stroke", cl=Y_N),
        C("DNOSTRKX", "text", "Comment on the above", cond=True),
    ]),
    ("DISCH", "D14", "Day 14 / discharge: discharge status", "crc", [
        C("DALIVE", "text", "Discharged alive from hospital", cl=Y_N),
        C("DALIVED", "integer", "Date of the above (days elapsed from randomisation)", cond=True),
        C("DPLACE", "text", "Discharge destination", cond=True, cl="PLACE"),
        C("DDEAD", "text", "Dead on the discharge form (not necessarily within 14 days)", cl=Y_N),
        C("DDEADD", "integer", "Date of the above (days elapsed from randomisation)", cond=True),
        C("DDEADC", "text", "Cause of death", cond=True, cl="DCAUSE"),
        C("DDEADX", "text", "Comment on death", cond=True),
        C("FU1_RECD", "integer", "Date the discharge form was received (days elapsed from randomisation)"),
        C("FU1_COMP", "integer", "Date the discharge form was completed (days elapsed from randomisation)"),
    ]),
    ("FU6", "M6", "Six-month follow-up", "crc", [
        C("FDEAD", "text", "Dead at six-month follow-up", cl=Y_N),
        C("FLASTD", "integer", "Date of last contact (days elapsed from randomisation)", cond=True),
        C("FDEADD", "integer", "Date of death (days elapsed from randomisation)", cond=True),
        C("FDEADC", "text", "Cause of death", cond=True, cl="DCAUSE"),
        C("FDEADX", "text", "Comment on death", cond=True),
        C("FRECOVER", "text", "Fully recovered at six months", cond=True, cl=Y_N),
        C("FDENNIS", "text", "Dependent at six months", cond=True, cl=Y_N),
        C("FPLACE", "text", "Place of residence at six months", cond=True, cl="PLACE"),
        C("FAP", "text", "On antiplatelet drugs", cond=True, cl=Y_N),
        C("FOAC", "text", "On anticoagulants", cond=True, cl=Y_N),
        C("FU2_DONE", "integer", "Date the six-month follow-up was done (days elapsed from randomisation)"),
    ]),
    ("DERIV", "ANL", "Derived and analysis-only variables", "sys", [
        C("NCCODE", "integer", "Coding of compliance (derived)", cond=True),
        C("CMPLASP", "text", "Compliant for aspirin (derived)", cl=Y_N),
        C("CMPLHEP", "text", "Compliant for heparin (derived)", cl=Y_N),
        C("DIED", "integer", "Indicator of death (1 died, 0 did not); 'ID' in the IST dictionary"),
        C("TD", "integer", "Time of death or censoring in days"),
        C("EXPDD", "float", "Predicted probability of death/dependence at six months"),
        C("EXPD6", "float", "Predicted probability of death at six months"),
        C("EXPD14", "float", "Predicted probability of death at 14 days"),
        C("SET14D", "integer", "Known to be dead or alive at 14 days (1 yes, 0 no)"),
        C("ID14", "integer", "Indicator of death at 14 days"),
        C("OCCODE", "integer", "Six-month outcome (1 dead, 2 dependent, 3 not recovered, 4 recovered, 0/8/9 missing)"),
        C("DEAD1", "integer", "Death from initial stroke (indicator)"),
        C("DEAD2", "integer", "Death from recurrent ischaemic/unknown stroke (indicator)"),
        C("DEAD3", "integer", "Death from recurrent haemorrhagic stroke (indicator)"),
        C("DEAD4", "integer", "Death from pneumonia (indicator)"),
        C("DEAD5", "integer", "Death from coronary heart disease (indicator)"),
        C("DEAD6", "integer", "Death from pulmonary embolism (indicator)"),
        C("DEAD7", "integer", "Death from other vascular or unknown cause (indicator)"),
        C("DEAD8", "integer", "Death from non-vascular cause (indicator)"),
        C("H14", "integer", "Cerebral bleed / haemorrhagic stroke within 14 days (analysis definition)"),
        C("ISC14", "integer", "Ischaemic stroke within 14 days (indicator)"),
        C("NK14", "integer", "Indeterminate stroke within 14 days (indicator)"),
        C("STRK14", "integer", "Any stroke within 14 days (indicator); 'STR14' in the IST dictionary"),
        C("HTI14", "integer", "Haemorrhagic transformation within 14 days (indicator)"),
        C("PE14", "integer", "Pulmonary embolism within 14 days (indicator)"),
        C("DVT14", "integer", "Deep vein thrombosis on the discharge form (indicator)"),
        C("TRAN14", "integer", "Major non-cerebral bleed within 14 days (indicator)"),
        C("NCB14", "integer", "Any non-cerebral bleed within 14 days (indicator)"),
    ]),
]

EVENTS = [
    ("RAND", "Randomisation"),
    ("D14", "Day 14 / discharge"),
    ("M6", "Six-month follow-up"),
    ("ANL", "Analysis variables (derived)"),
]

CODELISTS = {
    "YN": ("Yes/No", [("Y", "Yes"), ("N", "No")]),
    "YNC": ("Yes/No/Cannot assess", [("Y", "Yes"), ("N", "No"), ("C", "Cannot assess")]),
    "SEX": ("Sex", [("M", "Male"), ("F", "Female")]),
    "CONSC": ("Conscious state", [("F", "Fully alert"), ("D", "Drowsy"), ("U", "Unconscious")]),
    "STYPE": ("Stroke subtype", [("TACS", "TACS"), ("PACS", "PACS"), ("POCS", "POCS"), ("LACS", "LACS"),
                                 ("OTH", "Other")]),
    "RXHEP": ("Heparin allocated", [("N", "None"), ("L", "Low dose"), ("M", "Medium dose"), ("H", "High dose (pilot)")]),
    "PLACE": ("Destination / residence", [("A", "Home"), ("B", "Relatives' home"), ("C", "Residential care"),
                                         ("D", "Nursing home"), ("E", "Other hospital department"),
                                         ("U", "Unknown")]),
    "DCAUSE": ("Cause of death", [("1", "Initial stroke"), ("2", "Recurrent stroke (ischaemic or unknown)"),
                                  ("3", "Recurrent stroke (haemorrhagic)"), ("4", "Pneumonia"),
                                  ("5", "Coronary heart disease"), ("6", "Pulmonary embolism"),
                                  ("7", "Other vascular or unknown"), ("8", "Non-vascular"), ("0", "Unknown")]),
}

#: forms the investigator signs, and the share of subjects whose form is signed
SIGNED_FORMS = {"RAND": 0.85, "DISCH": 0.70, "FU6": 0.60}

#: columns of the CSV in file order, and the column -> (form, item) map
CSV_COLUMNS = [item[0] for f in FORMS for item in f[4]]
COLUMN_FORM = {item[0]: f[0] for f in FORMS for item in f[4]}
COLUMN_DEF = {item[0]: item for f in FORMS for item in f[4]}
FORM_EVENT = {f[0]: f[1] for f in FORMS}
FORM_NAME = {f[0]: f[2] for f in FORMS}
FORM_ORDER = {f[0]: i for i, f in enumerate(FORMS)}

#: CSV columns that the published dictionary (IST_variables.csv) names differently
DICTIONARY_NAME = {"DIED": "ID", "STRK14": "STR14"}
#: variables of the dictionary that the published CSV does not carry
DICTIONARY_ONLY = ("RTIME", "FMETHOD", "FSOURCE", "SETASPLT", "TICH", "TMAJH")

#: the Polish-locale month abbreviations of the corrected file's RDATE (a spreadsheet locale artefact)
POLISH_MONTHS = {"sty": 1, "lut": 2, "mar": 3, "kwi": 4, "maj": 5, "cze": 6, "lip": 7, "sie": 8, "wrz": 9,
                 "paź": 10, "lis": 11, "gru": 12}


def item_oid(col: str) -> str:
    return f"{COLUMN_FORM[col]}.{col}"
