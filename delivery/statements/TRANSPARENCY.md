# Transparency and non-interference statement

## 1. What CRUCIBLE is

CRUCIBLE is a **non-commercial, not-for-profit showcase** written by an independent candidate for a
Senior Migration Consultant position. It is offered to Veeva's engineers to read, rebuild and check. It
is **not a Veeva product**, is not endorsed by Veeva, and does not claim to replace any Veeva tool or
service.

## 2. What it was built from

| Source | Used for |
| --- | --- |
| Public Vault CDMS help, the public Clinical Data API reference and the public EDC Migrator help | The model of the target: casebooks, the design export, the package layout, value formats, limits. Each use cites its page in `docs/09` §0.1 and `docs/23` |
| CDISC ODM 1.3.2 and the SAS XPT transport format | The source side |
| Public EMA and FDA texts cited in `docs/23` §11 | Alignment notes only |

**No proprietary data, format, source code, internal document, customer data or credential of any vendor
was used**, and none is contained in this delivery. Whatever the public documentation does not state is
marked `⚠️ unverified` in `docs/` and listed in `statements/KNOWN_LIMITATIONS.md`; none of it is assumed
to be true.

## 3. What it never does

- It has never connected to a real Vault or to any other vendor system. Every load, rehearsal and
  readback in this delivery ran against `vaultsim`, a local test double written from public documentation
  (`testdata/vaultsim/`).
- It opens no network socket. The engine's dependency policy bans the HTTP and TLS crates (`deny.toml`),
  and the interface talks to the engine over a local named pipe.
- It does not scrape, probe or load-test any service.
- It changes nothing on the machine it runs on beyond its own data root and, when used, the
  per-user MSI (writes under `%LOCALAPPDATA%` and one HKCU key with its Add/Remove entry; no
  firewall rule, access control list, service or HKLM registry value).

Any use against a real environment would be decided and run by the vendor, under its own procedures.

## 4. The data in this delivery

All study data under `testdata/` is **synthetic** or derived from open sources, produced by the seeded
generators in `testdata/gen/`. It contains no personal data and no data of any real sponsor or site.
A_control is built locally from the public CDISC SDTM/ADaM pilot study files, used unmodified as input;
the generators download them and the CDISC controlled terminology release from their pinned public
addresses and verify their SHA-256. That download, on a development machine, is the only network use in
this delivery. Licences and attribution are in `testdata/README.txt`. User identifiers in the data are
role ids, never names of people.

## 5. What needs capabilities only the vendor has

These are declared, not worked around:

- CRUCIBLE writes a package in `vaultsim`'s own template format (`crucible-vaultsim-template/1`),
  built from public documentation and never validated against the real EDC Migrator; it does not run
  the vendor's load.
- CRUCIBLE reads only its own `crucible-cde-like` design format
  (`crates/crucible-load/src/cde.rs:44`); it does not ingest a real Vault Casebook Design Export.
- The public API exposes no original-user or original-date fields, no way to deactivate study rules during
  a load, and no endpoints to sign, freeze or lock. CRUCIBLE therefore archives the legacy audit trail,
  signatures and statuses with join keys instead of replaying them, and classifies rule effects after the
  load instead of preventing them.
- Building or changing the study design, medical coding, and running vendor jobs are out of scope. When
  source data has no item in the design, CRUCIBLE proposes a design change with its proof; a person with
  the designer role applies it.

## 6. How it was written

The code and the documents were written with AI coding assistants under the author's direction, design
and review. The product itself uses **no AI and no machine learning at run time**: every decision it
makes is a rule, a count or a hash, and is reproducible byte for byte from the same inputs.

## 7. How to check any claim

Every figure in `RESULTS.md` comes from a command listed there. Every limit in
`statements/KNOWN_LIMITATIONS.md` names the file that shows it. `INVENTORY.md` is generated from the
source at packaging time. If a statement in this delivery and the code disagree, the code is right and
the statement is a defect.
