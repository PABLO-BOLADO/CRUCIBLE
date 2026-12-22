# CRUCIBLE — delivery package

What was built, what was measured, what it does not do, and the evidence for each claim. Everything
here describes the **implemented** system; the design plan is in [`../docs/`](../docs/README.md).

| If you want to | Open |
| --- | --- |
| Read the five-minute summary | [`EXECUTIVE_SUMMARY.md`](EXECUTIVE_SUMMARY.md) |
| Walk the product on one page | [`guide/index.html`](guide/index.html) — interactive guide with a recorded walkthrough |
| Watch the presentation | [`presentations/CRUCIBLE_project_presentation.mp4`](presentations/CRUCIBLE_project_presentation.mp4) (deck `.pptx` beside it, speaker notes included) |
| See the measured runs and the final figures | [`RESULTS.md`](RESULTS.md) — §14 holds the final host runs, the GATE 3 memory, the signed release and the IQ/OQ/PQ records |
| Know what it does not do | [`statements/KNOWN_LIMITATIONS.md`](statements/KNOWN_LIMITATIONS.md) |
| Read what it was built from and what it never does | [`statements/TRANSPARENCY.md`](statements/TRANSPARENCY.md) |
| Install it (portable ZIP or per-user MSI) | [`release/QUICKSTART.md`](release/QUICKSTART.md), [`install/INSTALL.md`](install/INSTALL.md) |
| Rebuild and re-verify from source | [`REBUILD.md`](REBUILD.md) |
| See the validation package (IQ, OQ, PQ) | [`validation/VALIDATION_PACKAGE.md`](validation/VALIDATION_PACKAGE.md) |
| Know what stands between this delivery and a real study | [`ROADMAP_TO_PRODUCTION.md`](ROADMAP_TO_PRODUCTION.md) |
| Plan the work of bringing it into a Veeva Vault (or another EDC) environment | [`INTEGRATION_NOTE.md`](INTEGRATION_NOTE.md) |
| Operate, use or secure it | [`guides/OPERATOR_GUIDE.md`](guides/OPERATOR_GUIDE.md), [`guides/USER_GUIDE.md`](guides/USER_GUIDE.md), [`guides/SECURITY_GUIDE.md`](guides/SECURITY_GUIDE.md) |
| Read the release notes of the built package | [`release/RELEASE_NOTES.md`](release/RELEASE_NOTES.md) |

## Folder map

| Path | Contents |
| --- | --- |
| `EXECUTIVE_SUMMARY.md`, `RESULTS.md`, `ROADMAP_TO_PRODUCTION.md`, `INTEGRATION_NOTE.md`, `REBUILD.md` | The narrative documents: what it is, what was measured, what is missing, the work of integrating it in an EDC environment, and how to rebuild it |
| `statements/` | Known limitations and the transparency / non-interference statement |
| `guides/` | Operator, user and security guides |
| `validation/` | IQ, OQ and PQ protocols, their runners, the static test inventory and the traceability matrix |
| `install/` | Portable bundle layout, the WiX v5 source of the per-user MSI and the production-machine notes |
| `release/` | Release build and verification scripts, the release notes template and the quick start |
| `guide/` | The interactive product guide (open `index.html`) |
| `presentations/` | The project deck, its video and the user-guide deck |

The executed IQ, OQ and PQ records and the built artefacts (ZIP, MSI, `SHA256SUMS.txt`, IQ reports)
are kept **outside** the repository, on the machine that produced them (`RESULTS.md` §14.4, §14.5).

## The one thing to know first

The target exercised by this delivery is `vaultsim`, a local test double built from public
documentation. CRUCIBLE has never connected to a real Vault. Anything about the vendor that the
public documentation does not state is marked `⚠️ unverified` in `docs/` and listed in
`statements/KNOWN_LIMITATIONS.md`.
