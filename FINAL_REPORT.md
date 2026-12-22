# Status report

This file is a pointer; the status report of the delivered system is `README.md` together with the
documents under `delivery/`:

- `delivery/EXECUTIVE_SUMMARY.md` — five-minute read; its §4 figures are the `EXPECTED.json` values a
  closing run must match, and the final measured runs are **to be measured in the final run**
- `delivery/ROADMAP_TO_PRODUCTION.md` — what stands between this delivery and a real study, including
  the own design format `crucible-cde-like` (`crates/crucible-load/src/cde.rs:44`) and the
  `vaultsim` package format `crucible-vaultsim-template/1`
- `delivery/RESULTS.md` — measured runs; §5 and §8 hold the 2026-12-14 evidence for N_nhanes and
  B_poor, the final runs of sections 1–4 and 6–7 are **to be measured in the final run**
- `delivery/statements/KNOWN_LIMITATIONS.md`, `TRANSPARENCY.md`
- `delivery/validation/VALIDATION_PACKAGE.md` — IQ/OQ/PQ protocols and the static inventory; all
  execution statuses are `to be executed`
- `delivery/REBUILD.md`; `delivery/guides/` and `delivery/install/` (installation, bundle build, WiX
  MSI source; no MSI has been built or installed)

Static test inventory (`delivery/validation/INVENTORY_SUMMARY.json`, status `to be executed`):
**1037 cargo tests** and **160 pytest tests**; it is a static count, not an executed OQ run.

The target exercised by this delivery is the local test double `vaultsim`; CRUCIBLE has never
connected to a real Vault. The previous version of this report is kept in the git history.
