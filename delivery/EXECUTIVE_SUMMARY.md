# CRUCIBLE — Executive summary

A five-minute read for the people who decide whether to open the rest of the package. Every figure
below comes from a file in the package, named in the notes at the end of each section. Where a
document and the code disagree, the code counts (`delivery/statements/TRANSPARENCY.md` §7).

## 1. What it is

CRUCIBLE is a deterministic, auditable engine that migrates one clinical study out of a legacy EDC
export into a target EDC study design, and proves, value by value, that nothing was lost, changed
without a signed rule, or invented on the way.

Every source cell ends in exactly one of three places: loaded and read back equal, changed by a rule
someone signed, or listed in the loss register with its reason. There is no fourth outcome.

The target in this package is a local simulator of a Vault EDC study built from public
documentation. CRUCIBLE has never connected to a real Vault (§6).

## 2. The problem it addresses

In a clinical data migration the unit that matters is the cell: one lost laboratory decimal can
change a finding. Legacy exports mix date formats, unit synonyms, codes outside the target code
list, sentinel values, duplicates and orphan records. The target study design is a contract: a load
adds no form, item or code list value; only an approved design change does. Legacy audit trails,
queries and signatures have to be carried or archived, not dropped.

A migration team needs, for every study, evidence that a reviewer can recompute without trusting
the tool: what was mapped, what was decided and by whom, what a rule changed, what was not loaded
and why.

*Source: `docs/00-vision.md` §1, §3.*

## 3. How it works

A study is set up in five acts (register it from the answers of the new-study wizard or a configuration
file, take a frozen copy of the legacy export, start a run, freeze the target's design for the run,
register its sites), then a run goes through twelve steps. Each step leaves a signed or hashed
artefact.

| # | Step | Who acts | What it proves |
| --- | --- | --- | --- |
| 1 | Read the legacy study | Operator or Supervisor | A frozen, hashed copy, indexed cell by cell |
| 2 | Propose the mapping | Operator or Supervisor | A hashed plan; the columns that need a person |
| 3 | Approve the mapping | Supervisor | A signature over the plan's hash |
| 4 | Transform and audit twice | Operator or Supervisor | Two auditors, in Rust and Python, agree digest by digest |
| 5 | Check against the target design | Operator or Supervisor | Every value fits the design; the test package is built |
| 6 | Rehearse in a test environment | Operator or Supervisor | What is read back equals what was sent |
| 7 | Approve the load | Release | A signature over the rehearsal evidence and the loss register |
| 8 | Record the go / no-go | Release | Who froze the source, the window, the rollback criteria |
| 9 | Write to the simulated vault (vaultsim) | Release | The same content that was rehearsed |
| 10 | Read the simulated vault (vaultsim) back | Any role | Every cell equal, changed by a signed rule, or in the loss register |
| 11 | Sign the final report | Any role | Figures and hashes a reviewer can recompute |
| 12 | Close the run | Supervisor and Release | A close act signed by two different roles |

The person who acts is the Windows account calling the engine over a local named pipe; every method
checks the caller's role before it writes anything. Every act is an event chained to the previous
one by its hash; `audit verify` recomputes the chain. Decisions a person takes (a row, a column, a
policy, a visit that did not occur, the sponsor's word) are recorded the same way.

The interface has two modes over the same facts: Guided, in plain words with the next thing to do,
and Technical, with every identifier, hash and raw document open.

*Sources: `delivery/guides/USER_GUIDE.md` §3–§4, `OPERATOR_GUIDE.md` §4, `SECURITY_GUIDE.md` §1,
`delivery/validation/VALIDATION_PACKAGE.md` §2.*

## 4. Evidence

Three synthetic studies, each built to test one thing, with the figures each closing run must match
exactly in its `EXPECTED.json` (figures to match, not measurements of the final build):

| Study | What it tests | Subjects | Values read back equal | Values that differ | Changed by a signed rule | Held or rejected at close |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| A_control | A clean study in a legacy shape: nothing may be lost | 306 | 1,079,604 | 0 | 0 | 0 |
| B_poor | 35 defect entries in `EXPECTED.json` (42 catalogue rows in `docs/25` §4.1), each caught with its reason | 50 of 50 loaded | 99,335 | 0 | 515 | 0 |
| C_massive | Scale: 6,000 subjects, 48 sites | 6,000 | 10,818,150 | 0 | 67,212 | 0 |

In B_poor the loss register has 31 entries, each with its reason (intentional drops, duplicate
rows, queries that cannot be transferred, orphan references, and archival entries for attributes,
audit trail, query authorship and signatures), and five design changes extend the target design for
data that had no place in it. The first two loads leave 162 values held and 9 rejected after
`run_2`; the corrective child run `run_3` loads them (2 topped-up subject casebooks, 48 new, 50
written in total), and the readback after it gives the figures in the table (99,335 equal, 515 rule
effects, 0 held or rejected). In C_massive the readback of `run_2` gives
10,817,901 equal and 67,206 rule effects, with 23 rows held and 6 rejected by the target; the
corrective child run `run_3` loaded them (final row status 1,279,000 `LOADED_CREATED`, 0 held,
0 rejected) and the readback after it gives the figures in the table (10,818,150 equal, 67,212 rule
effects).

The measured runs were executed on 2026-12-18 and 2026-12-21 on the corrected tree: A_control
(623.89 s), B_poor (60.96 s), C_massive (10,571.53 s), N_nhanes real and seeded (200.53 s), the
four injected variants, R_ist (89.34 s) and the three-set resident run closed through the host.
`delivery/RESULTS.md` §14 records commit, duration and figures of each; §1–§4 and §7 summarise them,
and §5 and §8 keep the 2026-12-14 record for N_nhanes and B_poor. A whole migration of A_control has
also been walked through the real interface, from set-up to the closed project, by an automated
browser against the engine; the harness is described in
`delivery/validation/VALIDATION_PACKAGE.md` §8.

A fourth set, `N_nhanes`, is built from real public data (CDC NHANES 2017–2018: 300 participants;
69,969 input rows in seven source files, packaged as 16,577 rows in six datasets) with six realistic
defects seeded on top. Its state (prior evidence of 2026-12-14 and findings F-1…F-6) is in
`delivery/RESULTS.md` §5 and §8; the host run of 2026-12-18 closed both the real and the seeded set
(§14.1).

*Sources: `testdata/*/EXPECTED.json` (written by the test-set generators, not by the engine),
`testdata/N_nhanes/README`, `delivery/REBUILD.md` §4.*

## 5. How it relates to a migration team's daily work

- **Legacy sources.** The engine host reads CDISC ODM 1.3.2 metadata with SAS XPT datasets, the
  Medidata Rave shape of ODM, InForm-style exports and CSV. The Rave profile runs from the host to the
  close act on public trial data (R_ist); the InForm profile is tested up to the extract, on a
  synthetic set. Neither was checked against a customer export.
- **Validation scripts and listings.** `tools/listings` builds a SQLite review database from the
  source, the target and the close act and runs 60 SQL listings (source, reconciliation and
  verification) to CSV. Adding a check is one `SELECT` with a header.
- **CDISC.** A_control is derived from the CDISC SDTM/ADaM pilot study; B_poor maps to a CDASH-based
  template.
- **Volume.** C_massive carries 10,818,150 values through every gate on one workstation; the
  measured figures of its run are in `delivery/RESULTS.md`.
- **Reuse.** Mapping starts from a study template; design changes and decisions are documents that
  can be reviewed and reused. There is no template library or portfolio scheduler yet (§6).

*Sources: `delivery/statements/KNOWN_LIMITATIONS.md` §2, §4; `tools/listings/README.md`;
`TRANSPARENCY.md` §4.*

## 6. What it is not

- **Not connected to a real Vault.** Rehearsal, load and read-back run against a local simulator.
  No process of the package opens a network socket.
- **Not validated on real clinical data.** The three studies are synthetic; N_nhanes is public
  survey data, not trial data. On N_nhanes the engine reports the six seeded defects before any
  decision is signed and refuses sign-off 2 until each row is decided; what stays a limit of each one
  is in `KNOWN_LIMITATIONS.md` §2b. Validation was executed on this machine on 2026-12-22 and is not
  signed by an independent reviewer: the portable IQ (11 checks), the per-user MSI IQ (17 after
  install, 11 after uninstall), the OQ (13 suites, 1,294 passed, 0 failed, 65 ignored, 0 deviations)
  and the PQ (14 suites, the same counts) ran on a clean tree; the inventory/matrix keep status
  **to be executed** until the reviewer signs. The portable ZIP and the per-user MSI were built,
  signed with a self-signed test certificate and installed and uninstalled here; Windows Sandbox is
  not available on this machine, so the clean-room test is not run.
- **Sources.** The host reads `generic_odm` (ODM plus XPT), `rave`, `inform` and `generic_csv` from
  public documentation, never checked against a customer export; `sas7bdat` is not implemented and
  SQLite, Parquet and ODBC readers are library only.
- **Identity is the Windows account.** A person can enrol a personal ECDSA P-256 signing key in the
  Windows software key store (not the TPM) and the acts of the reauth list need a Windows
  re-authentication through SSPI; the executables and the MSI are signed with a self-signed test
  certificate only.
- **Memory at the largest scale.** On C_massive the GATE 3 peak memory misses the 6 GB target of the
  plan: measured in the resident run of 2026-12-21/22 on `de70354` at a peak working set of
  11,243.1 MiB and a peak private commit of 14,046.0 MB (`delivery/RESULTS.md` §7, §14.2).
- **No scheduler across studies.** The host keeps the portfolio (`portfolio.*` and CLI verbs), but
  `portfolio.run` is refused: no study starts on its own and nothing admits or estimates work.

*Source: `delivery/statements/KNOWN_LIMITATIONS.md` (every limit with the file that shows it).*

## 7. How to evaluate it in thirty minutes

1. Open `delivery/guide/index.html` in a browser. It works offline and walks one migration screen
   by screen, with a three-minute video.
2. Read `delivery/guides/USER_GUIDE.md`.
3. Install the portable bundle as `delivery/install/INSTALL.md` describes (no administrator rights,
   no service) and open a recorded run, or start a new study.
4. Read `delivery/validation/VALIDATION_PACKAGE.md` and `delivery/statements/KNOWN_LIMITATIONS.md`.
5. To reproduce everything from source, follow `delivery/REBUILD.md`.

## 8. Package contents

| Folder | Contents |
| --- | --- |
| `delivery/guide/` | The interactive guide, offline |
| `delivery/guides/` | User, operator and security guides |
| `delivery/install/` | Installation of the portable bundle, example configuration |
| `delivery/validation/` | What exists to qualify the system, and what does not |
| `delivery/statements/` | Known limitations; transparency and non-interference statement |
| `delivery/presentations/` | A project presentation and a user guide as slide decks |
| `delivery/RESULTS.md` | Measured runs; §14 holds the final runs, the signed release and the IQ/OQ/PQ records of 2026-12-22; §5 and §8 hold the 2026-12-14 evidence for N_nhanes/B_poor |
| `delivery/REBUILD.md` | Every command to rebuild and re-run the package |
