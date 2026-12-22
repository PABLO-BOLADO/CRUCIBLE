# Status report

This file is a pointer; the status report of the delivered system is `README.md` together with the
documents under `delivery/`:

- `delivery/EXECUTIVE_SUMMARY.md` — five-minute read
- `delivery/ROADMAP_TO_PRODUCTION.md` — what stands between this delivery and a real study, including
  the own design format `crucible-cde-like` (`crates/crucible-load/src/cde.rs:44`) and the `vaultsim`
  package format `crucible-vaultsim-template/1`
- `delivery/RESULTS.md` — measured runs; §14 holds the final host runs, the GATE 3 memory of C_massive
  (11,243.1 MiB peak working set and 14,046.0 MB peak private commit, above the 6 GB target), the
  signed release and the IQ, OQ and PQ records of 2026-12-22
- `delivery/statements/KNOWN_LIMITATIONS.md`, `delivery/statements/TRANSPARENCY.md`
- `delivery/validation/VALIDATION_PACKAGE.md` — IQ, OQ and PQ protocols and the static inventory; the
  executed records are kept outside the repository (`RESULTS.md` §14.4, §14.5)
- `delivery/REBUILD.md`; `delivery/guides/` and `delivery/install/` (installation, bundle build, WiX
  MSI source)

Static test inventory (`delivery/validation/INVENTORY_SUMMARY.json`, status `to be executed`):
**1,160 cargo tests** and **199 pytest tests**; it is a static count, not an executed OQ run. The
executed OQ and PQ records of 2026-12-22 have 1,294 passed, 0 failed and 65 ignored.

The target exercised by this delivery is the local test double `vaultsim`; CRUCIBLE has never
connected to a real Vault. The complete development history, before the 2026-12-22 consolidation
into fifteen commits, is archived outside the repository.