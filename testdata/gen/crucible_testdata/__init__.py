"""crucible_testdata: deterministic generators for CRUCIBLE's test sets (docs/25).

Public building blocks (see testdata/gen/README.md for the API):

- ``seeds``        named sub-seed streams (docs/25 §7.2)
- ``determinism``  fixed time, canonical JSON/JCS, text writers, SQLite canonical dumps (§7.3)
- ``writers.xpt``  SAS XPORT v5 writer/reader (§6.2)
- ``writers.odm``  streaming CDISC ODM 1.3.2 writer with AuditRecords, Signatures, ``xcr`` extensions
- ``writers.csvs`` ``queries.csv`` / ``attributes.csv`` writers
- ``writers.inspect_db`` ``inspect.db`` builder (§6.3)
- ``manifest``     ``MANIFEST.json`` builder (§6.4)
- ``expected``     ``EXPECTED.json`` scaffolding (§8.2)
- ``design``       the XP-301 study design (V_vault, §2), shared by every set
- ``sets``         one module per test set, registered for the CLI
"""

__version__ = "1.0.0"
PACKAGE_NAME = "crucible_testdata"
