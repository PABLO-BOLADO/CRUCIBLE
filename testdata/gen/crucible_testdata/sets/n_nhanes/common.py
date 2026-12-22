"""Constants and small helpers shared by the N_nhanes modules (docs/25 §5A)."""

from __future__ import annotations

import datetime as dt
from zoneinfo import ZoneInfo

SET_NAME = "N_nhanes"
#: master seed of the synthetic layer (visit dates, audit trail, queries, signatures, defects); not in
#: ``seeds.MASTER_SEEDS`` so that no shared file has to change
MASTER_SEED = 2518
STUDY = "NHANES_2017_2018"
SOURCE_SYSTEM = "CRUCIBLE-TESTDATA-LEGACY-EDC (N_nhanes)"
ODM_FILE_OID = "ODM.N_NHANES.2017_2018"
ODM_MDV_OID = "MDV.LEGACY.1"
LOG_EVENT_OID = "COMMON"            # ODM StudyEventOID of subject-level and log forms (XPT EVENTOID is empty)
SIGNATURE_DEF_OID = "SD.PI.CASEBOOK"

#: number of subjects: the first N ascending SEQN present in DEMO_J, BPX_J and CBC_J
N_SUBJECTS = 300

DM_REVIEWER = "dm.reviewer1"
CRA_MONITOR = "cra.monitor1"

#: CRF datasets of the package (in the ODM), in package order, and the lab transfer (not in the ODM)
CRF_DATASETS = ("DM", "SV", "VS", "CM", "MH")
EXPORT_DATASETS = ("DM", "SV", "VS", "LB", "CM", "MH")
LOG_FORMS = ("CM", "MH")

#: the two synthetic visits of the one NHANES examination: (event OID, VISITNUM)
VISIT_SCREENING = ("SCREENING", 1)
VISIT_EXAM = ("EXAM", 2)

_US_TZ = ("America/New_York", "America/Chicago", "America/Denver", "America/Los_Angeles")


def site_of(strata: float, psu: float) -> str:
    """Pseudo-site of a subject: masked variance stratum and PSU (NHANES hides the real geography)."""
    return f"{int(strata)}-{int(psu)}"


def site_tz(sites: list[str]) -> dict[str, str]:
    """A time zone per pseudo-site (synthetic, assigned in site order)."""
    return {s: _US_TZ[i % len(_US_TZ)] for i, s in enumerate(sorted(sites))}


def site_users(site: str) -> dict:
    return {"crc1": f"site{site}.crc1", "crc2": f"site{site}.crc2", "pi": f"site{site}.pi"}


def local_to_utc(tz: str, local: dt.datetime) -> str:
    """Local wall time at a site -> ISO UTC ``...Z`` (ODM ``DateTimeStamp``)."""
    aware = local.replace(tzinfo=ZoneInfo(tz))
    return aware.astimezone(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
