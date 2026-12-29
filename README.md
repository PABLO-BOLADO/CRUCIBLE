# CRUCIBLE

**Moves a clinical study from a legacy EDC system into a Vault EDC-style target, and proves what happened to every value.**

![CRUCIBLE after a finished migration: twelve steps signed, 1,079,604 cells read back equal, none different](delivery/guide/assets/guided.webp)

In a clinical data migration, "the load finished without errors" is not enough: one lost decimal in a laboratory result can change a finding. CRUCIBLE accounts for every source value. Each one ends in exactly one of three places:

- **Loaded**, and read back equal from the target.
- **Changed by a rule** that a person signed.
- **Listed in the loss register**, with its reason.

There is no fourth outcome.

> **Status.** Working end to end against `vaultsim`, a local simulator of the target built from public documentation. It has never been connected to a real Vault. It is an independent, non-commercial project, not a Veeva product, and it is not endorsed by Veeva.

## See it first

| | |
| --- | --- |
| **Project presentation** | [Slides](delivery/presentations/CRUCIBLE_project_presentation.pptx) · [Video](delivery/presentations/CRUCIBLE_project_presentation.mp4) |
| **User guide** | [Slides](delivery/presentations/CRUCIBLE_user_guide.pptx) · [Written guide](delivery/guides/USER_GUIDE.md) |
| **Five-minute summary** | [Executive summary](delivery/EXECUTIVE_SUMMARY.md) |
| **What it does not do** | [Known limitations](delivery/statements/KNOWN_LIMITATIONS.md) |

To browse a finished migration in the real interface, with nothing to build:

```
cd ui/crucible-ui/ui
python -m http.server --bind 127.0.0.1
```

Then open the address it prints. It shows a recorded run, read-only.

## How it works

1. **Read.** The legacy export is copied once, frozen and hashed. The source is never modified.
2. **Map.** CRUCIBLE proposes where each column goes. A supervisor reviews the plan and signs it.
3. **Transform twice.** The Rust engine transforms the data, and a separate Python program recomputes the result from the same source. If the two disagree, the run stops.
4. **Rehearse.** The load is tried in a test environment and read back. A release owner signs the evidence.
5. **Load and read back.** Every value in the target is compared with what was sent.
6. **Close.** Two people in different roles sign the final record.

Every action is written to an audit trail in which each entry carries the hash of the one before it. The product uses no AI or machine learning at run time: every decision is a rule, a count or a hash.

## Measured results

All runs are against the local simulator, with synthetic or public data.

| Test study | What it tests | Values read back equal | Read back different |
| --- | --- | ---: | ---: |
| A_control | A clean study, from the public CDISC pilot | 1,079,604 | 0 |
| B_poor | A study with defects planted on purpose | 99,335 | 0 |
| C_massive | Scale: 6,000 synthetic patients, 1,279,000 rows | 10,818,150 | 0 |

The test run of 22 December 2026 finished with 1,294 tests passed, 0 failed and 65 ignored. Commands and full figures are in [Results](delivery/RESULTS.md).

## Main limits

- It has only run against the simulator. The load package has never been checked against the real EDC Migrator.
- The Rave and InForm readers were written from public documentation and never tried with a customer export.
- At the largest scale it peaks at 11,243.1 MiB of memory, against a target of 6 GB.
- Validation was run by the author on one machine. There has been no independent review.

## What is in the repository

| Folder | Contents |
| --- | --- |
| [`crates/`](crates/) | The engine and command line, in Rust |
| [`verifier-py/`](verifier-py/) | The independent verifier, in Python |
| [`ui/`](ui/) | The desktop interface, in Tauri 2 |
| [`testdata/`](testdata/) | Test studies, their generators and the simulator |
| [`delivery/`](delivery/README.md) | Guides, presentations, results, installation and validation |
| [`docs/`](docs/README.md) | The full design. Where it differs from the code, the code is right |

## Go further

- **Install it:** [Quick start](delivery/release/QUICKSTART.md) · [Installation](delivery/install/INSTALL.md)
- **Rebuild and check it:** `cargo xtask ci`, then [Rebuild](delivery/REBUILD.md)
- **Connect it to a Vault environment:** [Integration note](delivery/INTEGRATION_NOTE.md)
- **Take it to production:** [Roadmap](delivery/ROADMAP_TO_PRODUCTION.md)
- **Sources and independence:** [Transparency statement](delivery/statements/TRANSPARENCY.md)

## Licence

Copyright © 2026 Pablo Bolado Santamaría. All rights reserved. Published for reading, evaluation and review; any other use needs written permission.

**+ NO CLAUDE.** No AI system is an author, co-author or contributor of this work. Full terms in [LICENSE](LICENSE).

---

Pablo Bolado Santamaría · [hecateforge.com](https://hecateforge.com) · [LinkedIn](https://www.linkedin.com/in/pablo-bolado-santamaria)
