CRUCIBLE test data (testdata/)
===============================

Normative specification: docs/25-test-datasets.md. Everything here is SYNTHETIC test data, except N_nhanes
(real, de-identified public survey data with a synthetic visit and audit layer, see N_nhanes/README).
The generators and their seeds are the source of truth, not the files.

Contents
--------
  gen/                 generator package crucible_testdata (API: gen/README.md)
  vaultsim/            test double of the Vault EDC target (vaultsim/README.md)
  tests/               pytest suite for the generators and vaultsim
  requirements.lock    pinned dependencies with hashes (CPython 3.12, see .python-version)
  V_vault/             target study design XP-301 + simulated vault with 20 casebooks (committed)
  A_control/, B_poor/, C_massive/   added by their own generator modules (docs/25 sections 3-5)
  N_nhanes/            real CDC NHANES 2017-2018 data as a source package, plus a seeded-defect variant
                       (docs/25 section 5A; N_nhanes/README says what is real and what is synthetic)
  R_rave/              synthetic Rave-shaped ODM 1.3.2 source with the public mdsol: extensions
                       (docs/25 section 5B; every element marked "unverified against a real export")
  R_ist/               REAL International Stroke Trial (IST-1 v2, ODC-By) participant data as a Rave-shaped ODM 1.3.2
                       snapshot, 759 patients committed (docs/25 section 5D; R_ist/README has the attribution;
                       downloads 4 DataShare files once, `-m crucible_testdata.sets.r_ist --full` for all 19,435)
  I_inform/            synthetic InForm-style export: ODM 1.3.2 + CSV datasets + data dictionary
                       (docs/25 section 5C; every element marked "unverified against a real export")

How to regenerate
-----------------
From the repository root (Windows paths shown; use .venv/bin/python on POSIX):

  uv venv --python 3.12 testdata\.venv
  uv pip install --link-mode=copy --python testdata\.venv\Scripts\python.exe --require-hashes -r testdata\requirements.lock
  testdata\.venv\Scripts\python.exe testdata\gen\install_paths.py

  testdata\.venv\Scripts\python.exe -m crucible_testdata V_vault     one set
  testdata\.venv\Scripts\python.exe -m crucible_testdata R_rave      synthetic Rave-shaped source (docs/25 5B)
  testdata\.venv\Scripts\python.exe -m crucible_testdata I_inform    synthetic InForm-style export (docs/25 5C)
  testdata\.venv\Scripts\python.exe -m crucible_testdata N_nhanes     the real-data set (downloads 7 CDC files once)
  testdata\.venv\Scripts\python.exe -m crucible_testdata all         every set, then verify
  testdata\.venv\Scripts\python.exe -m crucible_testdata verify      regenerate in a temp folder and
                                                                     compare with each MANIFEST.json
  cd testdata && .venv\Scripts\python.exe -m pytest                  tests

--link-mode=copy is needed when the folder is synchronised by OneDrive (hard links fail there).
Same generator version + same seed -> byte-identical files; SQLite files are compared through
their canonical dump (MANIFEST.json field sha256_canonical_dump). All timestamps that the formats
require are 2026-01-01T00:00:00Z.

Generation runs on a development machine, never on the data machine. CDISC CT codes (NCI concept
codes) come from the pinned NCI EVS release file (URL and SHA-256 in gen/ct.lock.json), downloaded
to gen/ct/ (not committed) or supplied through CRUCIBLE_CT_FILE; a file whose hash differs is refused.
A_control downloads the pinned pilot files (A_control/UPSTREAM.lock.json) to A_control/upstream/
(not committed) and verifies their SHA-256 on every run. N_nhanes does the same with seven CDC NHANES
files (N_nhanes/UPSTREAM.lock.json, N_nhanes/upstream/).

Licences and attribution
------------------------
This test data is synthetic or derived from open sources and contains no real patient data.
(N_nhanes is the exception in kind, not in rule: it holds real but de-identified public survey data, see
below.) A_control is built locally from the CDISC SDTM/ADaM Pilot Project (study CDISCPILOT01) data,
(c) CDISC, as published in the PHUSE phuse-scripts repository; the pilot files are used unmodified
as input and no altered copy is redistributed. C_massive's distributions are aggregates learned
from the same data. Codelist labels are taken from CDISC Controlled Terminology, published by
NCI EVS, release 2026-09-25 (gen/ct.lock.json). No MedDRA or WHODrug content is included.

N_nhanes is built locally from the National Health and Nutrition Examination Survey (NHANES) 2017-2018
public-use data files, CDC National Center for Health Statistics (https://wwwn.cdc.gov/nchs/nhanes/): real,
de-identified survey data, a work of the US federal government in the public domain. The NCHS Data User
Agreement applies by use (https://www.cdc.gov/nchs/policy/data-user-agreement.html): statistical use only,
no attempt to identify any participant, no linkage. The measured values are the published ones, unchanged;
visit dates, the audit trail, signatures, attributes and queries are synthetic. The downloaded files and the
packages derived from them are not committed.

Item names follow CDASH naming conventions (CDISC standard, cited; no CDISC document is copied).
Country codes are ISO 3166-1 alpha-3. UCUM and LOINC are not used. Dependencies (pyreadstat
Apache-2.0, Faker MIT, numpy BSD-3-Clause, pandas BSD-3-Clause, pytest MIT, blake3 CC0-1.0
OR Apache-2.0) are pinned in
requirements.lock and are not redistributed in the repository. Site names in V_vault/sites.csv
are invented by Faker; user identifiers are role ids (site<id>.crc1, dm.reviewer1, ...), never
person names.

The "vault" in V_vault/vault.db and vaultsim is CRUCIBLE's own test double built from public
documentation only; it is not the vendor's product and does not model its storage.
